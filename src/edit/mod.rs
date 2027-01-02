//! `edit`: say what should be different about a video. However many wishes there are, they are done in
//! one encode; what nothing is said about is taken over as it is; and the written file is checked
//! against every wish that can be measured. The answer is two or three lines.

mod about;
mod behind;
mod chain;
mod downwards;
mod fits;
mod letters;
pub mod out;
mod picture;
mod smaller;
mod sound;
mod speakers;
mod wish;
mod work;

use crate::make::cache::short as few;
use crate::make::checks::Condition;
use crate::make::level;
use crate::make::sound as track;
use crate::make::source::by_clock;
use ffskill::analysis::{guard_sidecar, write_sidecar};
use ffskill::probe::{Role, probe};
use ffskill::runner::{
    ffmpeg_base, make_temp_dir, refuse_output_is_input, remove_temp_dir, run_ffmpeg,
};
use ffskill::state::{die_hint, joined, note, st};
use out::{Kind, Quality};
use serde_json::{Map, Value, json};
use wish::{To, Wish};
use work::Work;

/// Bits for each pixel below which a picture loses its clearness.
const CLEAR: f64 = 0.045;

/// Verbs people use for one wish, and what they add to the call.
#[rustfmt::skip]
const VERBS: &[(&str, &[&str])] = &[
    ("trim", &[]), ("clip", &[]), ("resize", &[]), ("scale", &[]), ("rotate", &[]), ("flip", &[]),
    ("convert", &[]), ("transcode", &[]), ("concat", &[]), ("merge", &[]), ("speed", &[]), ("fade", &[]),
    ("subtitle", &[]), ("subtitles", &[]), ("watermark", &[]), ("volume", &[]),
    ("mute", &["--mute"]),
    ("grayscale", &["--grayscale"]),
    ("normalize", &["--normalize"]),
    ("vertical", &["--frame", "9:16"]),
    ("letterbox", &["--bars"]),
    ("compress", &["--smaller"]),
    ("gif", &["--as", "gif"]),
    ("thumbnail", &["--as", "jpg"]),
    ("screenshot", &["--as", "jpg"]),
    ("extract-audio", &["--as", "mp3"]),
];

/// The verbs that say too little alone, and what is still to be said.
#[rustfmt::skip]
const OPEN: &[(&[&str], &str)] = &[
    (&["trim", "clip"], "--from 0:05 --to 0:12"),
    (&["resize", "scale"], "--size 720p"),
    (&["rotate"], "--rotate 90"),
    (&["flip"], "--flip h"),
    (&["speed"], "--speed 2"),
    (&["fade"], "--fade 1"),
    (&["subtitle", "subtitles"], "--captions words.srt"),
    (&["watermark"], "--logo logo.png"),
    (&["volume"], "--volume 150%"),
    (&["letterbox"], "--frame 16:9"),
    (&["concat", "merge"], "B.mp4"),
];

/// What changes neither the picture nor the sound by itself, beside what every tool takes.
const HOW: [&str; 6] = ["output", "ext", "at", "crf", "preset", "bars"];

static VERB: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub fn verb(name: &str) -> Option<&'static [&'static str]> {
    let more = VERBS.iter().find(|v| v.0 == name).map(|v| v.1)?;
    let _ = VERB.set(name.into());
    Some(more)
}

pub fn main() {
    let words = ffskill::args::argv();
    if words.is_empty() || words.iter().any(|a| a == "-h" || a == "--help") {
        print!("{}", wish::help());
        std::process::exit(if words.is_empty() { 2 } else { 0 });
    }
    let w = wish::read();
    let mut inputs: Vec<String> = w.inputs.iter().map(|i| i.path.clone()).collect();
    let captions = w.captions.clone().filter(|c| c != "auto");
    inputs.extend(w.speaker_plan.iter().cloned());
    inputs.extend(w.more_captions.iter().chain(&w.chapters_file).cloned());
    inputs.extend(
        [&captions, &w.audio, &w.music, &w.logo, &w.behind]
            .into_iter()
            .flatten()
            .cloned(),
    );
    let mut work = work::plan(&w);
    refuse_output_is_input(
        &work.output,
        &inputs,
        "ffmpeg reads the input while it writes the output",
    );
    let read: Vec<&str> = inputs.iter().map(String::as_str).collect();
    if work.kind == Kind::Words {
        guard_sidecar(&work.output, &read, &[]);
    }
    for f in beside(&w) {
        guard_sidecar(f, &read, &[&work.output]);
    }
    fits::begin(&w, &mut work);
    let way = chain::begin(&words, &w, &work);
    let dir = make_temp_dir("edit-");
    if st().dry_run {
        let looked = work::look(&w, &work);
        work.settle(&w, looked);
        remove_temp_dir(&dir);
        return told(&w, &work, &[]);
    }
    st().duration_hint = Some(work.seconds());
    run(&w, &mut work, &dir);
    let checked = checked(&w, &work);
    remove_temp_dir(&dir);
    chain::keep(way, &w, &work);
    told(&w, &work, &checked);
}

fn say(cmd: &mut Vec<String>, list: &[&str]) {
    cmd.extend(list.iter().map(|s| s.to_string()));
}

/// The files of their own that the captions go to.
fn beside(w: &Wish) -> impl Iterator<Item = &String> {
    w.captions_to.iter().filter_map(|t| match t {
        To::File(f) => Some(f),
        _ => None,
    })
}

fn run(w: &Wish, work: &mut Work, dir: &str) {
    let path = &work.parts[0].src.path.clone();
    let (picture, sound) = (work.keep_picture, work.keep_sound);
    let quiet = w.mute
        || !(work.parts.iter().any(|p| p.src.sound) || w.audio.is_some() || w.music.is_some());
    work.about = about::options(w, work, dir);
    let copied = picture && (sound || quiet) || work.kind == Kind::Sound && sound;
    // looking for faces, listening to what is said and making the sound ready, at the same time
    let (made, looked, mut said) = std::thread::scope(|s| {
        let now: &Work = work;
        let none = copied || matches!(now.kind, Kind::Sound | Kind::Words);
        let eyes = s.spawn(move || {
            if none {
                work::Looked::default()
            } else {
                work::look(w, now)
            }
        });
        let ears = s.spawn(move || letters::said(w, now));
        let made = if quiet || sound {
            None
        } else {
            ready(w, now, dir)
        };
        (made, joined(eyes), joined(ears))
    });
    crate::make::sound::forget();
    work.settle(w, looked);
    if let Some(m) = &made {
        work.did.extend(m.did.iter().cloned());
    }
    if let Some(s) = &said {
        work.cues = Some(s.pages.len());
        work.caption_clock_mismatch = s.clock_mismatch.clone();
        if work.kind == Kind::Words {
            work.caption_reports.extend(s.report.clone());
            write_sidecar(&work.output, &letters::file(s, &out::ext(&work.output)));
            work.did.push(s.did.clone());
            return;
        }
        if w.tracked() {
            let more = w.more_captions.iter().map(|c| letters::of(w, work, c));
            let more: Vec<letters::Said> = more.collect();
            let late: Vec<String> = std::iter::once(s)
                .chain(&more)
                .filter_map(|s| s.clock_mismatch.clone())
                .collect();
            work.caption_clock_mismatch = (!late.is_empty()).then(|| late.join("; "));
            work.caption_reports
                .extend(more.iter().filter_map(|s| s.report.clone()));
            for s in std::iter::once(s)
                .chain(&more)
                .filter(|s| !s.pages.is_empty())
            {
                let file = format!("{dir}/captions{}.srt", work.tracks.len());
                write_sidecar(&file, &letters::file(s, "srt"));
                work.tracks.push((file, s.language.clone()));
                let which = if more.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", s.language)
                };
                work.did.push(format!("{} as a track{which}", s.did));
            }
        }
    }
    make(w, work, dir, path, made, said.as_mut());
    if let Some(s) = &said {
        if let Some(report) = &s.report {
            work.caption_reports.insert(0, report.clone());
        }
        for f in beside(w) {
            write_sidecar(f, &letters::file(s, &out::ext(f)));
            work.did.push(format!("{} in {f}", s.did));
        }
    }
}

/// The sound of what is made, as a file.
struct Made {
    file: String,
    /// It is the very track to deliver.
    ready: bool,
    did: Vec<String>,
}

fn make(
    w: &Wish,
    work: &mut Work,
    dir: &str,
    path: &str,
    made: Option<Made>,
    said: Option<&mut letters::Said>,
) {
    let (picture, sound) = (work.keep_picture, work.keep_sound);
    let made = made.map(|m| (m.file, m.ready));
    let mut cmd = ffmpeg_base();
    // nothing to encode: the file's own streams in a new file
    if picture && made.is_none() {
        say(&mut cmd, &["-i", path, "-map", "0:V:0"]);
        if sound {
            say(&mut cmd, &["-map", "0:a?"]);
        }
        say(&mut cmd, &["-c", "copy"]);
        finish(cmd, work);
        work.did.push(if sound {
            "nothing encoded again".into()
        } else {
            "the picture as it was".into()
        });
        return;
    }
    if work.kind == Kind::Sound && sound {
        say(
            &mut cmd,
            &["-i", path, "-map", "0:a:0", "-c", "copy", "-vn"],
        );
        finish(cmd, work);
        work.did.push("the sound as it was".into());
        return;
    }
    if work.kind == Kind::Sound {
        let Some((file, ready)) = made else {
            die_hint(
                format!("{path} has no sound"),
                "ffmpeg-skill probe FILE shows what is in it",
            );
        };
        say(&mut cmd, &["-i", &file]);
        if ready {
            say(&mut cmd, &["-c", "copy"]);
        } else {
            cmd.extend(out::sound(&work.output, None));
        }
        return finish(cmd, work);
    }
    if picture {
        // such a file is given its start anew from the streams that are taken: without its sound, a picture that
        // comes after it would begin with it
        let late = ffskill::decision::late_picture(&work.parts[0].src.meta);
        if made.is_some() && late > 0.0 && by_clock(&work.parts[0].src.meta) {
            say(&mut cmd, &["-itsoffset", &format!("{late:.6}")]);
        }
        say(&mut cmd, &["-i", path]);
        if let Some((file, ready)) = &made {
            say(
                &mut cmd,
                &["-i", file, "-map", "0:V:0", "-map", "1:a:0", "-c:v", "copy"],
            );
            if *ready {
                say(&mut cmd, &["-c:a", "copy"]);
            } else {
                cmd.extend(out::sound(&work.output, None));
            }
        }
        finish(cmd, work);
        work.did.push("the picture as it was".into());
        return;
    }
    let mut g = picture::graph(w, work, dir, said);
    work.did.append(&mut g.did);
    let mut whole = cmd.clone();
    whole.extend(g.inputs.iter().cloned());
    let mut track: Vec<String> = vec![];
    if let Some((file, ready)) = &made {
        say(&mut whole, &["-i", file]);
        say(&mut track, &["-map", &format!("{}:a:0", g.count)]);
        if *ready {
            say(&mut track, &["-c:a", "copy"]);
        } else {
            track.extend(out::sound(&work.output, None));
        }
    } else if sound {
        // read by the clock written in the file, the sound begins where the picture does
        let zero = work.parts[0].src.meta["start_time"].as_f64().unwrap_or(0.0);
        if zero != 0.0 && whole.iter().any(|a| a == "-copyts") {
            say(&mut whole, &["-itsoffset", &format!("{:.6}", -zero)]);
        }
        say(&mut whole, &["-i", path]);
        say(
            &mut track,
            &["-map", &format!("{}:a:0", g.count), "-c:a", "copy"],
        );
    }
    say(
        &mut whole,
        &["-filter_complex", &g.text, "-map", &format!("[{}]", g.last)],
    );
    let rate = format!("{}/{}", work.frame.rate.0, work.frame.rate.1);
    let frames = work.frame.frames.to_string();
    match work.kind {
        Kind::Still => {
            whole.extend(out::still(&work.output));
            say(&mut whole, &["-frames:v", "1", "-update", "1"]);
            return finish(whole, work);
        }
        Kind::Gif => {
            say(&mut whole, &["-loop", "0"]);
            return finish(whole, work);
        }
        _ => {}
    }
    let usual = if w.smaller { "medium" } else { "veryfast" };
    let preset = w.preset.clone().unwrap_or_else(|| usual.into());
    let output = work.output.clone();
    let encode = |quality: &Quality, preset: &str, track: &[String]| {
        let mut c = whole.clone();
        c.extend(track.iter().cloned());
        c.extend(out::picture(&output, quality, preset));
        say(&mut c, &["-r", &rate]);
        // -frames:v can stop the entire muxer at the last video PTS (4.96 s
        // for five seconds at 25 fps), discarding the final copied AAC packet.
        // A whole input already ends at trim=end_frame in picture::part.
        // Let the independent audio input run to EOF.
        if !sound {
            say(&mut c, &["-frames:v", &frames]);
        }
        c
    };
    let mut crf = w.crf.unwrap_or(if w.smaller { 26 } else { 18 });
    if w.smaller && w.crf.is_none() && w.most_bytes.is_none() && !st().dry_run {
        ffskill::state::going_on("trying how small it can get before it shows ...");
        if let Some(found) = smaller::strength(work, &preset, dir) {
            crf = found.strength;
            let broke = found.tried.keys().find(|q| **q > crf);
            work.did.push(match broke {
                Some(q) => format!(
                    "as small as it gets before it shows (strength {crf}, {q} was too much)"
                ),
                None => format!("as small as it gets (strength {crf}), and nothing shows"),
            });
        }
    }
    let crf = Quality::Crf(crf);
    let Some(most) = w.most_bytes else {
        finish(encode(&crf, &preset, &track), work);
        smaller::compare(w.smaller && w.crf.is_none(), work);
        return;
    };
    small(
        w,
        work,
        most,
        |quality, track| {
            encode(
                quality,
                if w.preset.is_some() {
                    &preset
                } else {
                    "medium"
                },
                track,
            )
        },
        &track,
    );
}

fn ready(w: &Wish, work: &Work, dir: &str) -> Option<Made> {
    if !matches!(work.kind, Kind::Video | Kind::Sound) {
        return None;
    }
    let plan = sound::prepare(w, work, dir)?;
    let mut did = plan.did().to_vec();
    let levelled = |lufs: f64| format!("loudness set to {} LUFS", ffskill::py::g(lufs));
    let quiet = "the sound is too quiet to measure: its loudness was left alone";
    let aac = ["mp4", "m4v", "mov", "mkv", "m4a", "aac"].contains(&out::ext(&work.output).as_str());
    let wanted = w.lufs.or(w.place.map(|_| -14.0));
    if aac && w.most_bytes.is_none() {
        let file = format!("{dir}/sound.m4a");
        if let Some(lufs) = wanted {
            // the delivered track itself is measured, and corrected where it has to be
            if track::deliver_stream(|emit| plan.stream(emit), lufs, -1.0, &file, work.mono)
                .is_none()
            {
                note(quiet);
            } else {
                did.push(levelled(lufs));
            }
        } else {
            // as `out::sound` encodes a track whose loudness is left alone
            track::encode_aac_stream(&file, work.mono, "192k", |emit| plan.stream(emit));
        }
        return Some(Made {
            file,
            ready: true,
            did,
        });
    }
    let file = format!("{dir}/sound.wav");
    let gain = wanted.and_then(|t| {
        let mut meter = level::Loudness::new();
        plan.stream(&mut |block| meter.push(block));
        let before = meter.finish()? - if work.mono { 3.0103 } else { 0.0 };
        Some(t - before)
    });
    match (wanted, gain) {
        (Some(lufs), Some(_)) => did.push(levelled(lufs)),
        (Some(_), None) => note(quiet),
        _ => {}
    }
    if let Some(gain) = gain {
        track::wav_stream(&file, work.mono, |emit| {
            let mut lim = level::Limiter::new(gain, -2.0);
            let mut batch: Vec<[f32; 2]> = Vec::with_capacity(4800);
            plan.stream(&mut |block| {
                lim.push(block, |f| {
                    batch.push(f);
                    if batch.len() >= 4800 {
                        emit(&batch);
                        batch.clear();
                    }
                });
            });
            lim.finish(|f| {
                batch.push(f);
                if batch.len() >= 4800 {
                    emit(&batch);
                    batch.clear();
                }
            });
            if !batch.is_empty() {
                emit(&batch);
            }
        });
    } else {
        track::wav_stream(&file, work.mono, |emit| plan.stream(emit));
    }
    Some(Made {
        file,
        ready: false,
        did,
    })
}

/// One more file for ffmpeg to read; its number.
fn also(cmd: &mut Vec<String>, file: &str) -> usize {
    let n = cmd.iter().filter(|a| *a == "-i").count();
    let last = cmd.iter().rposition(|a| a == "-i");
    let at = last.map_or(cmd.len(), |i| i + 2);
    cmd.splice(at..at, ["-i".to_string(), file.to_string()]);
    n
}

/// Write it: the last word of a command is the file.
fn finish(mut cmd: Vec<String>, work: &Work) {
    if work.kind == Kind::Video
        && ["mp4", "m4v", "mov"].contains(&out::ext(&work.output).as_str())
        && !cmd.iter().any(|a| a == "+faststart")
    {
        say(&mut cmd, &["-movflags", "+faststart"]);
        if work.keep_picture && work.parts[0].src.meta["video"]["codec"] == "hevc" {
            // Apple's players want to be told
            say(&mut cmd, &["-tag:v", "hvc1"]);
        }
    }
    if let Some(language) = &work.language {
        say(
            &mut cmd,
            &["-metadata:s:a:0", &format!("language={language}")],
        );
    }
    for (i, (file, language)) in work.tracks.iter().enumerate() {
        let n = also(&mut cmd, file);
        let codec = fits::track_codec(&out::ext(&work.output)).unwrap_or("mov_text");
        let language = format!("language={}", ffskill::tools::caption::iso639_2(language));
        say(&mut cmd, &["-map", &format!("{n}:0"), "-c:s", codec]);
        say(&mut cmd, &[&format!("-metadata:s:s:{i}"), &language]);
    }
    if !work.own_tracks.is_empty() {
        let n = also(&mut cmd, &work.parts[0].src.path);
        for (i, (at, how, language)) in work.own_tracks.iter().enumerate() {
            say(&mut cmd, &["-map", &format!("{n}:s:{at}")]);
            say(&mut cmd, &[&format!("-c:s:{i}"), how]);
            let language = format!("language={language}");
            say(&mut cmd, &[&format!("-metadata:s:s:{i}"), &language]);
        }
    }
    if let Some((file, more)) = &work.about {
        if let Some(f) = file {
            let n = also(&mut cmd, f).to_string();
            say(&mut cmd, &["-map_metadata", &n, "-map_chapters", &n]);
        }
        cmd.extend(more.iter().cloned());
    }
    if out::ext(&work.output) == "mp3" {
        // the version of the tags that everything reads
        say(&mut cmd, &["-id3v2_version", "3"]);
    }
    cmd.push(work.output.clone());
    run_ffmpeg(cmd, true);
}

fn bytes(path: &str) -> f64 {
    std::fs::metadata(path).map_or(0.0, |m| m.len() as f64)
}

/// No bigger than `most`: at the usual quality where that is small enough already, and otherwise with
/// the bits that fit, in a frame those bits can fill.
/// What it would take for the picture to stay as large as it was: so much more room, or so much less time.
fn whole_again(f: &editing::captions::Frame, sound: f64, most: f64, seconds: f64) -> String {
    let fps = f.rate.0 as f64 / f.rate.1 as f64;
    let needs = CLEAR * f.width as f64 * f.height as f64 * fps.min(30.0) + sound;
    let (room, long) = (needs * seconds / (8.0 * 0.96), most * 8.0 * 0.96 / needs);
    // rounded to the side that is enough
    let size = (room / 1e5).ceil() / 10.0;
    format!(
        "{}x{} needs {size:.1} MB, or no more than {:.0} s",
        f.width,
        f.height,
        long.floor().max(1.0)
    )
}

fn small(
    w: &Wish,
    work: &mut Work,
    most: f64,
    encode: impl Fn(&Quality, &[String]) -> Vec<String>,
    track: &[String],
) {
    let seconds = work.seconds();
    let has_sound = !track.is_empty();
    let all = most * 8.0 * 0.96 / seconds;
    let sound = if has_sound {
        (all * 0.12).clamp(32e3, 128e3)
    } else {
        0.0
    };
    let mut left = all - sound;
    if left < 20e3 {
        die_hint(
            format!(
                "{:.1} MB is too little for {seconds:.0} s: even a very small picture needs {:.1} MB",
                most / 1e6,
                seconds * 60e3 / 8e6
            ),
            "take a part of it with --from and --to",
        );
    }
    let track: Vec<String> = if has_sound {
        let mut t = track[..2].to_vec();
        t.extend(out::sound(&work.output, Some(sound as u64)));
        t
    } else {
        vec![]
    };
    // enough bits for each pixel, or fewer pixels
    let f = work.frame;
    let fps = f.rate.0 as f64 / f.rate.1 as f64;
    let each = |k: f64| left / (f.width as f64 * f.height as f64 * k * k * fps.min(30.0));
    let mut k = 1.0;
    if w.size.is_none() {
        while each(k) < CLEAR && f.width.min(f.height) as f64 * k > 240.0 {
            k *= 0.8;
        }
    }
    let with_size = |mut c: Vec<String>, k: f64| {
        if k < 1.0
            && let Some(i) = c.iter().position(|a| a == "-filter_complex")
        {
            let (gw, gh) = (
                crate::make::graph::even(f.width as f64 * k),
                crate::make::graph::even(f.height as f64 * k),
            );
            let last = c[i + 3].clone();
            c[i + 1] = format!(
                "{};{last}scale={gw}:{gh}:flags=lanczos,setsar=1[small]",
                c[i + 1]
            );
            c[i + 3] = "[small]".into();
        }
        c
    };
    // first at the quality nothing is lost at: often that fits
    let easy = Quality::Crf(w.crf.unwrap_or(20));
    if each(1.0) > 0.06 {
        finish(encode(&easy, &track), work);
        if bytes(&work.output) <= most {
            return;
        }
        k = 1.0;
    }
    st().overwrite = true;
    for _ in 0..4 {
        finish(
            with_size(encode(&Quality::Bits(left as u64), &track), k),
            work,
        );
        let got = bytes(&work.output);
        if got <= most {
            break;
        }
        left *= most / got * 0.97;
    }
    if k < 1.0 {
        work.frame.width = crate::make::graph::even(f.width as f64 * k) as u32;
        work.frame.height = crate::make::graph::even(f.height as f64 * k) as u32;
        work.did.push(format!(
            "made smaller, to {}x{}, so the picture stays clear in {:.1} MB; {}",
            work.frame.width,
            work.frame.height,
            most / 1e6,
            whole_again(&f, sound, most, seconds)
        ));
    }
}

/// The written file against the wishes, as far as they can be measured.
fn checked(w: &Wish, work: &Work) -> Vec<Condition> {
    let mut words = beside(w)
        .chain((work.kind == Kind::Words).then_some(&work.output))
        .filter(|f| out::ext(f) != "txt")
        .map(|f| written(f, work))
        .collect::<Vec<_>>();
    if let Some(msg) = &work.caption_clock_mismatch {
        words.push(Condition {
            name: "captions_timing",
            want: json!("cues aligned to the edited timeline"),
            got: json!(msg),
            ok: false,
        });
    }
    if work.kind == Kind::Words {
        return words;
    }
    let got = probe(&work.output, Role::Output);
    let (v, a) = (&got["video"], &got["audio"]);
    if got["audio_streams"].as_array().map_or(0, Vec::len) == 1 && w.audio.is_none() {
        work.parts.iter().for_each(|p| p.src.first_track_only());
    }
    if work.kind == Kind::Video && !ffskill::alpha::in_file(&got, &work.output) {
        let mut said = std::collections::HashSet::new();
        let videos = work.parts.iter().map(|p| &p.src).filter(|s| !s.still);
        for s in videos.filter(|s| said.insert(&s.path)) {
            s.had_alpha();
        }
    }
    let mut out = vec![];
    let mut say = |name, want: Value, got: Value, ok: bool| {
        out.push(Condition {
            name,
            want,
            got,
            ok,
        })
    };
    let f = &work.frame;
    if work.kind != Kind::Sound {
        // as it is shown: a phone's clip that is taken over as it is may be stored lying down
        let (gw, gh) = ffskill::analysis::display_size(v);
        let (x, y) = (f.width as i64, f.height as i64);
        say(
            "size",
            json!(format!("{x}x{y}")),
            json!(format!("{gw}x{gh}")),
            (gw, gh) == (x, y),
        );
    }
    if matches!(work.kind, Kind::Video | Kind::Sound | Kind::Gif) {
        let long = got["duration"].as_f64();
        // a picture taken over alone is as long as it was, whatever its sound was
        let own = work.parts[0].src.meta["video"]["duration"].as_f64();
        let want = match own {
            Some(d) if work.keep_picture && a.is_null() => d,
            _ => work.seconds(),
        };
        // an encoder rounds the sound up to its own blocks, and an mp3 adds one
        let slack = 0.06 + f.seconds(1);
        // the file is as long as its longest track: a picture that stops before the sound is said by its own length
        let picture = v["duration"]
            .as_f64()
            .filter(|_| work.kind == Kind::Video && !work.keep_picture);
        let long = match picture {
            Some(p) if (p - want).abs() > slack => Some(p),
            _ => long,
        };
        say(
            "seconds",
            few(want),
            long.map_or(Value::Null, few),
            long.is_some_and(|l| (l - want).abs() <= slack),
        );
    }
    if work.kind == Kind::Video {
        let want = f.rate.0 as f64 / f.rate.1 as f64;
        if w.fps.is_some() || !work.keep_picture {
            let fps = v["fps"].as_f64();
            say(
                "fps",
                few(want),
                fps.map_or(Value::Null, few),
                fps.is_some_and(|g| (g - want).abs() < 0.02),
            );
        }
        let quiet = w.mute
            || !(work.parts.iter().any(|p| p.src.sound) || w.audio.is_some() || w.music.is_some());
        say(
            "sound",
            json!(!quiet),
            json!(!a.is_null()),
            a.is_null() == quiet,
        );
    }
    if let Some(want) = w.lufs.or(w.place.filter(|_| !w.mute).map(|_| -14.0))
        && !a.is_null()
        && matches!(work.kind, Kind::Video | Kind::Sound)
    {
        let one = a["channels"] == 1;
        let (l, p) = track::measure_file(&work.output, one);
        say(
            "loudness",
            json!(want),
            l.map_or(Value::Null, few),
            l.is_some_and(|l| (l - want).abs() <= 1.0),
        );
        say("true_peak", json!(-1.0), few(p), p <= -0.9);
    }
    if let Some(p) = w.place {
        say(
            "longest",
            json!(p.most),
            few(work.seconds()),
            work.seconds() <= p.most + 0.05,
        );
    }
    if !work.tracks.is_empty() {
        let (n, wanted) = (ffskill::probe::subtitles(&got).len(), work.tracks.len());
        say("captions_track", json!(wanted), json!(n), n == wanted);
    } else if !work.own_tracks.is_empty() {
        let (n, wanted) = (ffskill::probe::subtitles(&got).len(), work.own_tracks.len());
        say("subtitle_tracks", json!(wanted), json!(n), n == wanted);
    }
    if let Some(most) = w.most_bytes {
        let got = bytes(&work.output);
        say(
            "bytes",
            json!(most as u64),
            json!(got as u64),
            got <= most && got > 0.0,
        );
    }
    if matches!(work.kind, Kind::Video | Kind::Gif) && ffskill::dark::all_black(&work.output, &got)
    {
        out.push(Condition {
            name: "picture",
            want: json!("something to see"),
            got: json!("black all the way"),
            ok: false,
        });
    } else if work.kind == Kind::Video
        && !work.parts.is_empty()
        && (w.captions.is_some() || w.title.is_some() || w.logo.is_some() || !w.letters.is_empty())
        && (work.parts.iter())
            .all(|p| ffskill::dark::black_in(&p.src.path, &p.src.meta, &p.stretches()))
    {
        // letters on black can be what is wanted
        note(
            "the picture under the words is black all the way: nothing else can be seen in this video",
        );
    }
    about::checked(w, work, &got, &mut out);
    out.append(&mut words);
    out
}

/// A file of captions, read again: every one is there, and none after the end.
fn written(file: &str, work: &Work) -> Condition {
    let cues = ffskill::captions::parse_srt(file);
    let want = work.cues.unwrap_or(0);
    let late = cues.iter().filter(|c| c.1 > work.seconds() + 0.05).count();
    let got = if late > 0 {
        json!(format!(
            "{} captions, {late} of them after the end",
            cues.len()
        ))
    } else {
        json!(format!("{} captions", cues.len()))
    };
    Condition {
        name: "captions",
        want: json!(format!("{want} captions")),
        got,
        ok: cues.len() == want && late == 0,
    }
}

fn told(w: &Wish, work: &Work, checks: &[Condition]) {
    let dry = st().dry_run;
    let f = &work.frame;
    let odd: Vec<&Condition> = checks.iter().filter(|c| c.result() != "pass").collect();
    let notes = st().notes.clone();
    let size = bytes(&work.output);
    let big = if size >= 1e6 {
        format!("{:.1} MB", size / 1e6)
    } else {
        format!("{:.0} KB", size / 1e3)
    };
    if st().json {
        let mut doc = Map::new();
        doc.insert("status".into(), json!("completed"));
        doc.insert("output".into(), json!(work.output));
        if !matches!(work.kind, Kind::Sound | Kind::Words) {
            doc.insert("size".into(), json!(format!("{}x{}", f.width, f.height)));
        }
        if work.kind != Kind::Still {
            doc.insert("seconds".into(), few(work.seconds()));
        }
        if dry {
            doc.insert("dry_run".into(), json!(true));
        } else {
            doc.insert("bytes".into(), json!(size as u64));
            doc.insert("passed".into(), json!(odd.is_empty()));
        }
        if !work.switches.report.is_empty() {
            doc.insert("speaker_plan".into(), json!(work.switches.report));
        }
        let mut framing = vec![];
        for (i, part) in work.parts.iter().enumerate() {
            for view in &part.views {
                let work::Shown::Window(Some(win)) = &view.shown else {
                    continue;
                };
                if win.part >= 0.9999 {
                    continue;
                }
                let path = &win.path;
                let n = path.moves.last().map_or(0, |m| m.to);
                let frame = |t: u64| {
                    work.begins(i)
                        + view.from
                        + (t as f64 * (view.to - view.from) as f64 / n.max(1) as f64).round() as u64
                };
                let intervals: Vec<_> = path
                    .coverage
                    .iter()
                    .filter_map(|&(a, b, state)| {
                        let (from, to) = (frame(a), frame(b));
                        (to > from).then(|| json!({"from":from, "to":to, "state":state}))
                    })
                    .collect();
                framing.push(
                    json!({"part":i+1, "samples":path.looked, "selected":path.with_face,
                    "planned_in_frame":path.in_frame, "output_face_check":null,
                    "fallback": "hold_or_center_when_untracked",
                    "output_frames":intervals}),
                );
            }
        }
        if !framing.is_empty() {
            doc.insert("framing_plan".into(), json!(framing));
        }
        if !work.caption_reports.is_empty() {
            doc.insert("caption_reports".into(), json!(work.caption_reports));
        }
        doc.insert("did".into(), json!(work.did));
        if !odd.is_empty() {
            doc.insert(
                "not_passed".into(),
                odd.iter().map(|c| c.to_json()).collect(),
            );
        }
        if !notes.is_empty() {
            doc.insert("notes".into(), json!(notes));
        }
        return crate::again::told(&Value::Object(doc).to_string(), "", &made(w, work));
    }
    let mut facts = vec![];
    if !matches!(work.kind, Kind::Sound | Kind::Words) {
        facts.push(format!("{}x{}", f.width, f.height));
    }
    if work.kind != Kind::Still {
        facts.push(format!("{:.1} s", work.seconds()));
    }
    if dry {
        facts.push("nothing written (dry run)".into());
    } else {
        facts.push(big);
        facts.push(crate::make::verdict(checks.len(), odd.len()));
    }
    let mut said = vec![facts.join(", ")];
    said.extend(work.did.iter().cloned());
    for c in odd {
        said.push(format!("! {}: {} (wanted {})", c.name, c.got, c.want));
    }
    crate::again::told(&work.output, &said.join("\n"), &made(w, work));
}

/// The files a call writes.
fn made(w: &Wish, work: &Work) -> Vec<String> {
    let mut all = vec![work.output.clone()];
    all.extend(beside(w).cloned());
    all
}
