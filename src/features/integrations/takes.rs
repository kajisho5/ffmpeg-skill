//! Speech-led edits. The EDL is data, never a shell command or filter graph.
//! Use the same local listener and cache as edit. See docs/takes.md for provenance.
use super::{Answer, decode, regular, tool};
use ffskill::{captions, heard, os, runner, sha256};
use os::path_join as join;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs};
mod render;
mod timeline;
mod transcript;
use transcript::Word;
type Paths = BTreeMap<String, String>;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Job {
    Prepare {
        sources: Paths,
        #[serde(default)]
        transcripts: Paths,
        #[serde(default)]
        listen: bool,
        #[serde(default)]
        suggest: bool,
        language: Option<String>,
        audio_track: Option<u32>,
        silence: Option<f64>,
        edit_dir: Option<String>,
    },
    Timeline {
        input: String,
        start: f64,
        end: f64,
        transcript: Option<String>,
        #[serde(default)]
        audio_track: u32,
        edit_dir: Option<String>,
    },
    Plan {
        edl: String,
    },
    Render {
        edl: String,
        approved: bool,
        quality: Option<String>,
        normalize: Option<bool>,
        note: Option<String>,
    },
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edl {
    sources: Paths,
    #[serde(default)]
    transcripts: Paths,
    #[serde(default)]
    fingerprints: Paths,
    #[serde(default)]
    audio_track: u32,
    ranges: Vec<Range>,
    grade: Option<String>,
    subtitles: Option<String>,
    #[serde(default)]
    overlays: Vec<Overlay>,
    padding: Option<f64>,
    fps: Option<Value>,
    #[serde(default)]
    captions: transcript::Style,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Range {
    source: String,
    start: f64,
    end: f64,
    grade: Option<String>,
    note: Option<String>,
    beat: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Overlay {
    file: String,
    start_in_output: f64,
    duration: f64,
}
struct Take {
    track: u32,
    path: String,
    meta: Meta,
    words: Vec<Word>,
}
struct Meta {
    duration: f64,
    audio: bool,
    tracks: usize,
    audio_duration: Option<f64>,
    wave_track: u32,
    aspect: f64,
    fps: String,
    width: u32,
    height: u32,
    hdr: bool,
    frames: Option<u64>,
}
fn probe(path: &str, count: bool) -> Result<Meta, String> {
    regular(path)?;
    let mut args = vec![
        "-v",
        "error",
        "-show_streams",
        "-show_format",
        "-of",
        "json",
    ];
    if count {
        args.push("-count_frames")
    }
    args.push(path);
    let out = runner::ffprobe_quiet(&args)
        .filter(|r| r.code == 0)
        .ok_or_else(|| format!("ffprobe failed for {path}"))?;
    let info: Value = serde_json::from_str(&out.stdout).map_err(|e| e.to_string())?;
    let streams = info["streams"].as_array().ok_or("no streams")?;
    let video = streams
        .iter()
        .find(|v| v["codec_type"] == "video" && v["disposition"]["attached_pic"] != 1)
        .ok_or_else(|| format!("missing video: {path}"))?;
    let seconds = |v: &Value| {
        v.as_str()?
            .parse::<f64>()
            .ok()
            .filter(|x| x.is_finite() && *x > 0.)
    };
    let duration = seconds(&video["duration"])
        .or_else(|| seconds(&info["format"]["duration"]))
        .ok_or("unknown video duration")?;
    let mut width = video["width"].as_u64().ok_or("unknown width")? as u32;
    let mut height = video["height"].as_u64().ok_or("unknown height")? as u32;
    if width == 0 || height == 0 {
        return Err("empty picture".into());
    }
    let sar = video["sample_aspect_ratio"]
        .as_str()
        .and_then(|v| v.split_once(':'))
        .and_then(|(a, b)| {
            Some(f64::from(a.parse::<u32>().ok()?) / f64::from(b.parse::<u32>().ok()?))
        })
        .filter(|s| s.is_finite() && *s > 0.)
        .unwrap_or(1.);
    let mut aspect = f64::from(width) * sar / f64::from(height);
    if video["side_data_list"].as_array().is_some_and(|a| {
        a.iter()
            .any(|s| s["rotation"].as_i64().unwrap_or(0) % 180 != 0)
    }) {
        std::mem::swap(&mut width, &mut height);
        aspect = aspect.recip();
    }
    let fps = ["avg_frame_rate", "r_frame_rate"]
        .into_iter()
        .filter_map(|k| video[k].as_str())
        .find(|s| rate(s).is_ok())
        .ok_or("unknown video frame rate")?
        .to_string();
    Ok(Meta {
        duration,
        audio_duration: streams
            .iter()
            .find(|v| v["codec_type"] == "audio")
            .and_then(|v| seconds(&v["duration"])),
        wave_track: 0,
        aspect,
        tracks: streams
            .iter()
            .filter(|v| v["codec_type"] == "audio")
            .count(),
        audio: streams.iter().any(|v| v["codec_type"] == "audio"),
        fps,
        width,
        height,
        hdr: matches!(
            video["color_transfer"].as_str(),
            Some("smpte2084" | "arib-std-b67")
        ),
        frames: video["nb_read_frames"]
            .as_str()
            .and_then(|s| s.parse().ok()),
    })
}
impl Meta {
    fn fit(&self, width: u32, height: u32) -> (u32, u32) {
        let even = |v: f64| ((v / 2.).round() as u32).max(1) * 2;
        let w = f64::from(width);
        let h = f64::from(height);
        (even(w.min(h * self.aspect)), even(h.min(w / self.aspect)))
    }
}
fn rate(s: &str) -> Result<f64, String> {
    let (a, b) = s.split_once('/').unwrap_or((s, "1"));
    let number = |v: &str| {
        v.parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && *n > 0.)
            .ok_or("invalid fps")
    };
    let f = number(a)? / number(b)?;
    if !(1.0..=240.).contains(&f) {
        return Err("fps must be 1 to 240".into());
    }
    Ok(f)
}
fn read(path: &str) -> Answer {
    regular(path)?;
    let bytes = fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))
}
fn write(dir: &str, name: &str, data: &str) -> Result<(), String> {
    os::write_private(&join(dir, name), data).map_err(|e| format!("{name}: {e}"))
}
fn source(base: &str, path: &str) -> String {
    os::abspath(&join(base, path))
}
fn load(
    dir: &str,
    id: &str,
    path: &str,
    transcripts: &Paths,
    hashes: &Paths,
    track: u32,
) -> Result<Take, String> {
    if id.trim().is_empty() || id.contains(['/', '\\', ':']) || id.chars().any(char::is_control) {
        return Err(format!("invalid take id {id:?}"));
    }
    let path = source(dir, path);
    let meta = probe(&path, false)?;
    if (meta.audio || track > 0) && track as usize >= meta.tracks {
        return Err(format!("missing audio track {track} in {id}"));
    }
    if let Some(hash) = hashes.get(id)
        && sha256::of_file(&path).map_err(|e| e.to_string())? != *hash
    {
        return Err(format!(
            "source changed: {id}. Prepare again before editing"
        ));
    }
    let suffix = if track == 0 {
        String::new()
    } else {
        format!(".track{track}")
    };
    let implicit = join(&join(dir, "transcripts"), &format!("{id}{suffix}.json"));
    let words = if let Some(file) = transcripts.get(id) {
        transcript::read_words(&source(dir, file), meta.duration)?
    } else if dir != "." && fs::symlink_metadata(&implicit).is_ok() {
        transcript::read_words(&implicit, meta.duration)?
    } else {
        vec![]
    };
    Ok(Take {
        path,
        meta,
        words,
        track,
    })
}
fn work(root: &str, prefix: &str, make: impl FnOnce(&str) -> Answer) -> Answer {
    let root = os::abspath(root);
    os::private_folders(&root).map_err(|e| e.to_string())?;
    let dir = os::mkdtemp(&root, prefix).map_err(|e| e.to_string())?;
    match make(&dir) {
        Ok(mut result) => {
            result["directory"] = json!(dir);
            Ok(result)
        }
        Err(e) => {
            let _ = fs::remove_dir_all(&dir);
            Err(e)
        }
    }
}
fn ff(dir: &str, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut argv = vec!["-nostdin", "-hide_banner", "-v", "error", "-n"];
    argv.extend_from_slice(args);
    let out = runner::ffmpeg_command(&argv)
        .current_dir(dir)
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "ffmpeg: {}",
            String::from_utf8_lossy(&out.stderr)
                .chars()
                .take(800)
                .collect::<String>()
        ));
    }
    Ok(out.stdout)
}
pub(super) fn run(v: &Value) -> Answer {
    match decode(v)? {
        Job::Prepare {
            sources,
            transcripts,
            listen,
            suggest,
            language,
            audio_track,
            silence,
            edit_dir,
        } => {
            let gap = silence.unwrap_or(0.5);
            if sources.is_empty()
                || !(0.05..=60.).contains(&gap)
                || transcripts.keys().any(|k| !sources.contains_key(k))
            {
                return Err("expected sources, matching transcripts and 0.05–60 s silence".into());
            }
            let root = edit_dir.as_deref().unwrap_or("edit");
            work(root, "takes-", |dir| {
                let mut packed = String::from("# Takes\n\n");
                let mut inventory = json!({});
                let mut edl = json!({"audio_track":audio_track.unwrap_or(0),"sources":{},"ranges":[],"transcripts":{},"fingerprints":{}});
                for (i, (id, path)) in sources.iter().enumerate() {
                    let original = source(".", path);
                    regular(&original)?;
                    let fingerprint = sha256::of_file(&original).map_err(|e| e.to_string())?;
                    let mut take = load(
                        ".",
                        id,
                        path,
                        &transcripts,
                        &Paths::new(),
                        audio_track.unwrap_or(0),
                    )?;
                    let m = &take.meta;
                    if listen && !transcripts.contains_key(id) && m.audio {
                        let ask = heard::Ask {
                            fillers: true,
                            language: language.as_deref(),
                            stream: audio_track.unwrap_or(0).into(),
                            ..Default::default()
                        };
                        let heard = heard::words(&take.path, &ask);
                        take.words = heard
                            .words
                            .into_iter()
                            .map(|w| Word {
                                text: w.text,
                                start: w.start,
                                end: w.end,
                                speaker_id: None,
                                kind: "word".into(),
                            })
                            .collect();
                        transcript::validate(&mut take.words, &take.path, m.duration)?;
                    }
                    if sha256::of_file(&take.path).map_err(|e| e.to_string())? != fingerprint {
                        return Err(format!("source changed during preparation: {id}"));
                    }
                    inventory[id] = json!({"duration":m.duration,"width":m.width,"height":m.height,"display_aspect":m.aspect,"fps":m.fps,"audio":m.audio,"hdr":m.hdr,"entries":take.words.len()});
                    edl["sources"][id] = json!(take.path);
                    edl["fingerprints"][id] = json!(fingerprint);
                    if !take.words.is_empty() {
                        let name = format!("words-{i}.json");
                        write(dir, &name, &json!({"words":take.words}).to_string())?;
                        edl["transcripts"][id] = json!(name);
                    }
                    if suggest && take.words.iter().any(|w| w.kind == "word") {
                        let ranges = transcript::suggestions(id, &take.words, m.duration, gap)?;
                        edl["ranges"].as_array_mut().unwrap().extend(ranges);
                    }
                    packed.push_str(&format!("## {id} ({:.3}s)\n", m.duration));
                    packed.push_str(&transcript::pack(&take.words, gap));
                }
                write(dir, "takes_packed.md", &packed)?;
                write(
                    dir,
                    "edl.json",
                    &serde_json::to_string_pretty(&edl).unwrap(),
                )?;
                Ok(
                    json!({"sources":inventory,"edl":join(dir,"edl.json"),"packed":join(dir,"takes_packed.md")}),
                )
            })
        }
        Job::Timeline {
            input,
            start,
            end,
            transcript,
            audio_track,
            edit_dir,
        } => {
            let input = os::abspath(&input);
            let mut m = probe(&input, false)?;
            if audio_track > 0 && audio_track as usize >= m.tracks {
                return Err("missing audio track".into());
            }
            m.wave_track = audio_track;
            let words = transcript
                .map(|p| transcript::read_words(&p, m.duration))
                .transpose()?
                .unwrap_or_default();
            work(edit_dir.as_deref().unwrap_or("edit"), "timeline-", |dir| {
                let file =
                    timeline::picture(dir, &input, &m, start, end, &words, None, "timeline")?;
                Ok(json!({"image":file}))
            })
        }
        Job::Plan { edl } => render::process(&edl, None),
        Job::Render {
            edl,
            approved: true,
            quality,
            normalize,
            note,
        } => render::process(
            &edl,
            Some(render::Options {
                quality: quality.unwrap_or_else(|| "preview".into()),
                normalize: normalize.unwrap_or(true),
                note: note.unwrap_or_default(),
            }),
        ),
        Job::Render { .. } => Err("confirm the editing strategy before rendering".into()),
    }
}
