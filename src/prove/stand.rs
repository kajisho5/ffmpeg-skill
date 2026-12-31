//! For every file that goes into a command, the double that stands in for it: as large, as long, with its
//! pictures at the same moments, its key pictures at the same places and as many sounds.

use super::command::File;
use ffskill::runner::{ffmpeg_base, ffprobe_quiet, run_quiet};
use senses::double::{Colours, MOST_MAPS, Picture, Screen, Sound, Track, VOICES, Voice, write};
use serde_json::Value;
use std::collections::BTreeMap;

/// Pictures of one source on the reel all sources share.
pub struct Pictures {
    pub first: usize,
    /// Seconds into the file at which each is shown, and at which the last one ends.
    pub at: Vec<f64>,
    pub end: f64,
}

pub struct Sounding {
    pub voice: Voice,
    /// Where on the tape of its voice it starts.
    pub from: f64,
    pub long: f64,
    pub at: f64,
}

#[derive(Default)]
pub struct Stand {
    /// As it is called in the answer.
    pub name: String,
    pub file: String,
    pub pictures: Option<Pictures>,
    pub sounds: Vec<Sounding>,
    /// Samples a second of its first sound.
    pub rate: Option<u32>,
    /// Ticks a second of its pictures.
    pub clock: Option<u32>,
    /// A picture that does not move has one number of its own.
    pub still: Option<usize>,
    /// The number of a stream there, and its number in the double.
    pub streams: BTreeMap<usize, usize>,
    /// It goes in itself: nothing can stand in for it.
    pub itself: bool,
    /// As it is shown, turned the way it says.
    pub size: (u32, u32),
    /// Shape of a pixel, and quarter turns clockwise from how it is stored to how it is shown.
    pub sar: f64,
    pub turns: u8,
    /// A second double that says where on the picture a place is, and the number of its map.
    pub places: Option<(String, usize)>,
}

/// What is known about a file before its double is written.
struct Seen {
    doc: Value,
    frames: Vec<(i64, bool)>,
}

pub struct Stands {
    pub colours: Colours,
    /// Pictures that share one number, where there are more of them than numbers.
    pub per: usize,
    pub by_path: BTreeMap<String, usize>,
    pub all: Vec<Stand>,
    /// Seconds of all of them together.
    pub seconds: f64,
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str()?.parse().ok())
}

fn whole(v: &Value) -> u32 {
    number(v).unwrap_or(0.0).max(0.0) as u32
}

fn ratio(v: &Value, between: char) -> Option<(u32, u32)> {
    let (a, b) = v.as_str()?.split_once(between)?;
    let (a, b) = (a.parse().ok()?, b.parse().ok()?);
    (a > 0 && b > 0).then_some((a, b))
}

fn short(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

fn streams(doc: &Value) -> impl Iterator<Item = &Value> {
    doc["streams"].as_array().into_iter().flatten()
}

fn picture(doc: &Value) -> Option<&Value> {
    streams(doc).find(|s| {
        s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_i64() != Some(1)
    })
}

/// Something shines through its pictures.
fn see_through(s: &Value) -> bool {
    let f = s["pix_fmt"].as_str().unwrap_or("");
    [
        "yuva", "rgba", "bgra", "argb", "abgr", "gbrap", "ya8", "ya16",
    ]
    .iter()
    .any(|a| f.starts_with(a))
        || s["tags"]["alpha_mode"] == "1"
}

fn look(path: &str) -> Result<Seen, String> {
    let ask = [
        "-v",
        "error",
        "-show_streams",
        "-show_format",
        "-of",
        "json",
        path,
    ];
    let out = ffprobe_quiet(&ask).filter(|o| o.code == 0);
    let doc: Value = out
        .and_then(|o| serde_json::from_str(&o.stdout).ok())
        .ok_or_else(|| {
            format!(
                "{} cannot be read as a video, a sound or a picture",
                short(path)
            )
        })?;
    let mut frames = vec![];
    if let Some(v) = picture(&doc)
        && !ffskill::probe::is_still(&doc["format"])
    {
        let which = v["index"].to_string();
        let ask = [
            "-v",
            "error",
            "-select_streams",
            &which,
            "-show_entries",
            "packet=pts,flags",
            "-of",
            "csv=p=0",
            path,
        ];
        let said = ffprobe_quiet(&ask).map_or(String::new(), |o| o.stdout);
        for l in said.lines() {
            let mut parts = l.split(',');
            let (at, how) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            // what an edit list hides is not shown
            if let Ok(at) = at.parse()
                && !how.contains('D')
            {
                frames.push((at, how.contains('K')));
            }
        }
        frames.sort_by_key(|f| f.0);
        frames.dedup_by_key(|f| f.0);
    }
    Ok(Seen { doc, frames })
}

/// How long a sound is. Matroska does not say it: there the file or a tag says when it ends, and it may start late.
fn sounds_for(doc: &Value, a: &Value) -> f64 {
    if let Some(own) = number(&a["duration"]) {
        return own;
    }
    let file = &doc["format"];
    let ends = number(&file["duration"]).map(|d| d + number(&file["start_time"]).unwrap_or(0.0));
    let tag = a["tags"]["DURATION"].as_str().and_then(editing::edit::time);
    let end = match (tag, ends) {
        (Some(t), Some(e)) => t.min(e),
        (t, e) => t.or(e).unwrap_or(0.0),
    };
    (end - number(&a["start_time"]).unwrap_or(0.0)).max(0.0)
}

/// The clock of the pictures, when each is shown in its ticks, and when the last one ends.
fn times(s: &Seen, v: &Value) -> (u32, Vec<i64>, i64) {
    let (num, den) = ratio(&v["time_base"], '/').unwrap_or((1, 90_000));
    let rate = ratio(&v["r_frame_rate"], '/').unwrap_or((25, 1));
    let second = |t: i64| t as f64 * num as f64 / den as f64;
    let each = rate.1 as f64 / rate.0 as f64;
    let first = s.frames.first().map_or(0.0, |f| second(f.0));
    // as even as its clock allows: then it is written evenly
    let even = s
        .frames
        .iter()
        .enumerate()
        .all(|(i, f)| (second(f.0) - first - i as f64 * each).abs() <= 1.5 * second(1));
    if even {
        let count = match s.frames.len() {
            0 => {
                let long = number(&v["duration"]).or_else(|| number(&s.doc["format"]["duration"]));
                (long.unwrap_or(0.0) / each).round().max(1.0) as i64
            }
            n => n as i64,
        };
        // the clock of an MP4 stays what it is: clips with different ones do not go together with -c copy
        let mp4 = s.doc["format"]["format_name"].as_str();
        let mp4 = mp4.is_some_and(|n| n.contains("mp4"));
        if mp4 && num == 1 && (den as u64 * rate.1 as u64).is_multiple_of(rate.0 as u64) {
            let each = den as i64 * rate.1 as i64 / rate.0 as i64;
            let start = (first * den as f64).round() as i64;
            let at = (0..count).map(|i| start + i * each).collect();
            return (den, at, start + count * each);
        }
        let start = (first * rate.0 as f64).round() as i64;
        let at = (0..=count).map(|i| start + i * rate.1 as i64);
        let mut at: Vec<i64> = at.collect();
        let end = at.pop().unwrap_or(0);
        return (rate.0, at, end);
    }
    let at: Vec<i64> = s.frames.iter().map(|f| f.0 * num as i64).collect();
    let last = at[at.len() - 1];
    let end = number(&v["duration_ts"]).map_or(0, |d| at[0] + d as i64 * num as i64);
    let usual = (each * den as f64).round() as i64;
    (den, at, end.max(last + usual.max(1)))
}

/// A still picture in one flat colour, as see-through as it was.
fn still(path: &str, colour: [u8; 3], to: &str) -> Option<()> {
    let ask = |more: &[&str]| -> Vec<String> {
        let mut c = vec![ffskill::runner::require_tool("ffmpeg")];
        c.extend(["-nostdin", "-v", "error", "-y", "-i", path].map(String::from));
        c.extend(more.iter().map(|m| m.to_string()));
        c
    };
    let [y, u, v] = colour.map(|c| c as f64);
    let (y, u, v) = (
        (y - 16.0) * 255.0 / 219.0,
        (u - 128.0) * 255.0 / 224.0,
        (v - 128.0) * 255.0 / 224.0,
    );
    let rgb = [
        y + 1.402 * v,
        y - 0.344_136 * u - 0.714_136 * v,
        y + 1.772 * u,
    ];
    let [r, g, b] = rgb.map(|c| c.round().clamp(0.0, 255.0) as u8);
    // what shines through a little counts as there, or its colour would be mixed with what is below
    let paint = format!("format=rgba,lutrgb=r={r}:g={g}:b={b}:a='if(gt(val,40),255,0)'");
    let ran = run_quiet(ask(&["-frames:v", "1", "-vf", &paint, "-c:v", "png", to]));
    (ran.code == 0).then_some(())
}

impl Stands {
    /// Picture and sound of its double side by side in the file, as they are in a real one: FFmpeg leaves a part of
    /// a list at the first packet behind its end, and with one after the other that is before its sound is read.
    pub fn weave(&mut self, path: &str) {
        let Some(i) = self.by_path.get(path) else {
            return;
        };
        let s = &mut self.all[*i];
        if s.itself || s.sounds.is_empty() || s.pictures.is_none() || s.file.ends_with(".woven.mov")
        {
            return;
        }
        let to = format!("{}.woven.mov", s.file);
        let mut cmd = ffmpeg_base();
        let words = ["-i", &s.file, "-map", "0", "-c", "copy", &to];
        cmd.extend(words.map(String::from));
        if run_quiet(cmd).code == 0 {
            s.file = to;
        }
    }

    /// Doubles for all these files; what `-f lavfi` and the like make up stays what it is. `tagged`: they say
    /// which colours they are in, as nearly every film does.
    pub fn new(files: &[&File], dir: &str, tagged: bool) -> Result<Stands, String> {
        let mut seen: Vec<Option<Seen>> = vec![];
        let mut by_path = BTreeMap::new();
        for f in files {
            if by_path.contains_key(&f.path) {
                continue;
            }
            let made_up = matches!(f.get("f"), Some("lavfi" | "rawvideo" | "s16le" | "f32le"));
            let row = f.path.contains('%') || f.path.contains('*');
            seen.push(match made_up || row {
                true => None,
                false => Some(look(&f.path)?),
            });
            by_path.insert(f.path.clone(), seen.len() - 1);
        }
        let paths: BTreeMap<usize, &String> = by_path.iter().map(|(p, i)| (*i, p)).collect();
        let all_times: Vec<_> = seen
            .iter()
            .map(|s| {
                let s = s.as_ref()?;
                let v = picture(&s.doc)?;
                (!ffskill::probe::is_still(&s.doc["format"]) && !see_through(v))
                    .then(|| times(s, v))
            })
            .collect();
        let colours = Colours::default();
        let stills = seen.iter().flatten();
        let stills = stills
            .filter(|s| ffskill::probe::is_still(&s.doc["format"]))
            .count();
        let total: usize = all_times.iter().flatten().map(|t| t.1.len()).sum();
        let room = colours.count() - stills;
        let per = total.div_ceil(room).max(1);
        // the tapes: as long as all that is sung with one voice
        let long = |s: &Seen, a: &Value| sounds_for(&s.doc, a);
        let mut tapes = [0.0f64; VOICES];
        let mut nth = 0;
        for s in seen.iter().flatten() {
            for a in streams(&s.doc).filter(|a| a["codec_type"] == "audio") {
                tapes[nth % VOICES] += long(s, a) + 1.0;
                nth += 1;
            }
        }
        let heavy: f64 = tapes.iter().sum::<f64>();
        let mut out = Stands {
            per,
            by_path: by_path.clone(),
            all: vec![],
            seconds: 0.0,
            colours,
        };
        let (mut first, mut sung, mut nth, mut maps) = (0, [0.0f64; VOICES], 0, 0);
        let mut stood = 0;
        for (i, s) in seen.iter().enumerate() {
            let path = paths[&i];
            let mut stand = Stand {
                name: short(path),
                file: path.clone(),
                itself: true,
                ..Stand::default()
            };
            let Some(s) = s else {
                out.all.push(stand);
                continue;
            };
            let v = picture(&s.doc);
            if let Some(v) = v {
                stand.size = (whole(&v["width"]), whole(&v["height"]));
            }
            if ffskill::probe::is_still(&s.doc["format"]) {
                let number = out.colours.count() - 1 - stood.min(stills);
                stood += 1;
                let to = format!("{dir}/double{i}.png");
                if still(path, out.colours.of(number), &to).is_some() {
                    (stand.file, stand.still, stand.itself) = (to, Some(number), false);
                }
                out.all.push(stand);
                continue;
            }
            if v.is_some() && all_times[i].is_none() {
                out.all.push(stand);
                continue;
            }
            let zero = number(&s.doc["format"]["start_time"]).unwrap_or(0.0);
            let mut tracks = vec![];
            for a in streams(&s.doc) {
                let own = v.is_some_and(|v| v["index"] == a["index"]);
                let there = whole(&a["index"]) as usize;
                if own && let Some((clock, at, end)) = &all_times[i] {
                    let start = |t: i64| t as f64 / *clock as f64 - zero;
                    stand.clock = Some(*clock);
                    stand.pictures = Some(Pictures {
                        first,
                        at: at.iter().map(|t| start(*t)).collect(),
                        end: start(*end),
                    });
                    let keys: Vec<bool> = s.frames.iter().map(|f| f.1).collect();
                    let paint = |(k, t): (usize, &i64)| Picture {
                        at: *t,
                        key: keys.get(k).copied().unwrap_or(k % 250 == 0),
                        colour: out.colours.of((first + k) / per),
                    };
                    let turned = a["side_data_list"].as_array().into_iter().flatten();
                    let turned = turned.filter_map(|d| number(&d["rotation"])).next();
                    let turned = -turned.unwrap_or(0.0).round() as i64;
                    let sar = ratio(&a["sample_aspect_ratio"], ':').unwrap_or((1, 1));
                    tracks.push(Track::Pictures {
                        screen: Screen {
                            width: stand.size.0,
                            height: stand.size.1,
                            sar,
                            turned,
                            // nothing said: then ffmpeg takes all of them the same way
                            tags: [if tagged { 1 } else { 2 }; 3],
                        },
                        clock: *clock,
                        pictures: at.iter().enumerate().map(paint).collect(),
                        end: *end,
                        map: None,
                    });
                    first += at.len();
                    stand.turns = (turned.rem_euclid(360) / 90) as u8;
                    stand.sar = sar.0 as f64 / sar.1 as f64;
                } else if a["codec_type"] == "audio" {
                    let (voice, long) = (nth % VOICES, long(s, a));
                    let rate = match heavy > 3600.0 {
                        true => 16_000,
                        false => whole(&a["sample_rate"]).max(8000),
                    };
                    let one = Sounding {
                        voice: Voice {
                            voice,
                            tape: tapes[voice],
                        },
                        from: sung[voice],
                        long,
                        at: number(&a["start_time"]).unwrap_or(0.0) - zero,
                    };
                    stand.rate = stand.rate.or(Some(whole(&a["sample_rate"])));
                    tracks.push(Track::Sound {
                        at: number(&a["start_time"]).unwrap_or(0.0),
                        sound: Sound {
                            rate,
                            channels: match heavy > 1800.0 {
                                true => 1,
                                false => whole(&a["channels"]).clamp(1, 8) as u16,
                            },
                            samples: (long * rate as f64) as u64,
                            voice: one.voice,
                            from: one.from,
                        },
                    });
                    sung[voice] += long + 1.0;
                    nth += 1;
                    stand.sounds.push(one);
                } else {
                    continue;
                }
                stand.streams.insert(there, tracks.len() - 1);
            }
            out.seconds += number(&s.doc["format"]["duration"]).unwrap_or(0.0);
            let to = format!("{dir}/double{i}.mov");
            let file = ffskill::files::own_file(&to).map_err(|e| format!("{to}: {e}"))?;
            write(&mut std::io::BufWriter::new(file), &tracks).map_err(|e| format!("{to}: {e}"))?;
            (stand.file, stand.itself) = (to, false);
            if maps < MOST_MAPS
                && let Some(Track::Pictures { map, .. }) = tracks
                    .iter_mut()
                    .find(|t| matches!(t, Track::Pictures { .. }))
            {
                *map = Some(maps);
                // its sound says nothing about places, but a command may ask for it
                for t in &mut tracks {
                    if let Track::Sound { sound, .. } = t {
                        let long = sound.samples as f64 / sound.rate as f64;
                        (sound.rate, sound.channels) = (8000, 1);
                        sound.samples = (long * 8000.0) as u64;
                    }
                }
                let to = format!("{dir}/place{i}.mov");
                let file = ffskill::files::own_file(&to).map_err(|e| format!("{to}: {e}"))?;
                write(&mut std::io::BufWriter::new(file), &tracks)
                    .map_err(|e| format!("{to}: {e}"))?;
                stand.places = Some((to, maps));
                maps += 1;
            }
            if stand.turns % 2 == 1 {
                stand.size = (stand.size.1, stand.size.0);
            }
            out.all.push(stand);
        }
        Ok(out)
    }

    /// Whose number that is, and which of its pictures: the first of those that share it.
    pub fn whose(&self, number: usize) -> Option<(usize, usize)> {
        let still = self.all.iter().position(|s| s.still == Some(number));
        if let Some(s) = still {
            return Some((s, 0));
        }
        let at = number * self.per;
        self.all.iter().enumerate().find_map(|(i, s)| {
            let p = s.pictures.as_ref()?;
            // a number shared by the end of one and the start of the next is taken for the first
            (p.first < at + self.per && at < p.first + p.at.len())
                .then(|| (i, at.saturating_sub(p.first)))
        })
    }
}
