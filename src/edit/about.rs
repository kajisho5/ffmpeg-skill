//! What a file says about itself: title, artist and the like, and its chapters. An edit keeps them,
//! each chapter where its moment went, and adds what somebody wants said.

use super::out::Kind;
use super::wish::Wish;
use super::work::Work;
use crate::make::checks::Condition;
use editing::pace;
use ffskill::runner::ffprobe_quiet;
use ffskill::state::die;
use serde_json::{Value, json};

/// What the program that wrote a file said about its own work, or what a cut makes untrue.
const NOT_KEPT: [&str; 12] = [
    "major_brand",
    "minor_version",
    "compatible_brands",
    "encoder",
    "encoded_by",
    "duration",
    "tlen",
    "itunsmpb",
    "itunnorm",
    "timecode",
    "handler_name",
    "vendor_id",
];

/// Every tag of a file, its names in small.
fn tags(path: &str) -> Vec<(String, String)> {
    let asked = [
        "-v",
        "error",
        "-show_entries",
        "format_tags:stream_tags",
        "-of",
        "json",
        path,
    ];
    let Some(out) = ffprobe_quiet(&asked) else {
        return vec![];
    };
    let v: Value = serde_json::from_str(&out.stdout).unwrap_or_default();
    // Ogg keeps them with its sound
    let sound = v["streams"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|s| &s["tags"]);
    let ogg = path.to_lowercase().ends_with(".ogg") || path.to_lowercase().ends_with(".opus");
    let mut all: Vec<(String, String)> = vec![];
    for t in std::iter::once(&v["format"]["tags"]).chain(sound.take(if ogg { 1 } else { 0 })) {
        for (k, v) in t.as_object().into_iter().flatten() {
            all.push((k.to_lowercase(), v.as_str().unwrap_or("").to_string()));
        }
    }
    all
}

struct Chapter {
    from: f64,
    to: f64,
    name: String,
}

/// The chapters of what is made: those asked for, or the inputs' own.
fn chapters(w: &Wish, work: &Work) -> Vec<Chapter> {
    let end = work.seconds();
    if !w.chapters.is_empty() {
        let next = w.chapters.iter().skip(1).map(|c| c.0).chain([end]);
        let one = |(c, to): (&(f64, String), f64)| Chapter {
            from: c.0,
            to: to.min(end),
            name: c.1.clone(),
        };
        return w.chapters.iter().zip(next).map(one).collect();
    }
    if w.no_tags {
        return vec![];
    }
    let mut all = vec![];
    for (i, p) in work.parts.iter().enumerate() {
        let (kept, begins) = (p.stretches(), work.frame.seconds(work.begins(i)));
        for c in p.src.meta["chapters"].as_array().into_iter().flatten() {
            let time = |t: &Value| t.as_f64().unwrap_or(0.0);
            for (from, to) in pace::went(time(&c["start"]), time(&c["end"]), &kept) {
                let (from, to) = (begins + from / w.speed, begins + to / w.speed);
                // of a chapter that was cut out nothing is left to name
                if to - from >= 0.2 {
                    let name = c["title"].as_str().unwrap_or("").to_string();
                    all.push(Chapter { from, to, name });
                }
            }
        }
    }
    all.sort_by(|a, b| a.from.total_cmp(&b.from));
    all
}

/// The options that say it, `n` being the number of the file written here. None: FFmpeg's own way,
/// which is to take over the first input's, is right.
pub fn options(w: &Wish, work: &Work, dir: &str) -> Option<(Option<String>, Vec<String>)> {
    if matches!(work.kind, Kind::Still | Kind::Gif | Kind::Words) {
        return None;
    }
    let own = work.parts.iter().any(|p| {
        let has = |k: &str| match &p.src.meta[k] {
            Value::Array(a) => !a.is_empty(),
            Value::Object(o) => !o.is_empty(),
            _ => false,
        };
        // what is only copied keeps its chapters by itself, and a sound made here has no tags of its own
        has("chapters") && !work.whole(w) || has("tags") && work.kind == Kind::Sound
    });
    let named = work.sound_only() && w.title.is_some();
    if !(own || named || w.no_tags || !w.tags.is_empty() || !w.chapters.is_empty()) {
        return None;
    }
    let mut said = if w.no_tags {
        vec![]
    } else {
        tags(&work.parts[0].src.path)
    };
    said.retain(|t| !NOT_KEPT.contains(&t.0.as_str()) && !t.0.starts_with("replaygain"));
    // on a sound there is nothing to write a title on
    let title = w.title.clone().filter(|_| work.sound_only());
    let title = title.map(|t| ("title".to_string(), t));
    for (k, v) in title.iter().chain(&w.tags) {
        said.retain(|t| t.0 != *k);
        said.push((k.clone(), v.clone()));
    }
    let plain = |v: &str| {
        let mut out = String::new();
        for c in v.chars() {
            if "=;#\\\n".contains(c) {
                out.push('\\');
            }
            out.push(c);
        }
        out
    };
    let mut text = String::from(";FFMETADATA1\n");
    for (k, v) in said.iter().filter(|t| !t.1.is_empty()) {
        text.push_str(&format!("{}={}\n", plain(k), plain(v)));
    }
    let ms = |t: f64| (t * 1000.0).round() as u64;
    for c in chapters(w, work) {
        text.push_str(&format!(
            "[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle={}\n",
            ms(c.from),
            ms(c.to),
            plain(&c.name)
        ));
    }
    let mut more = vec![];
    if w.no_tags {
        // each stream has some as well: when it was filmed, and with what
        for s in ["s:v", "s:a"] {
            more.extend([format!("-map_metadata:{s}"), "-1".into()]);
        }
    }
    if text.lines().count() == 1 {
        more.extend(["-map_metadata", "-1", "-map_chapters", "-1"].map(String::from));
        return Some((None, more));
    }
    let file = format!("{dir}/about.txt");
    if let Err(e) = ffskill::files::own(&file, text) {
        die(format!(
            "could not write what the file says about itself: {e}"
        ));
    }
    Some((Some(file), more))
}

/// What was asked for, against what the written file says.
pub fn checked(w: &Wish, work: &Work, got: &Value, out: &mut Vec<Condition>) {
    if !w.chapters.is_empty() {
        let (want, got) = (
            w.chapters.len(),
            got["chapters"].as_array().map_or(0, Vec::len),
        );
        out.push(Condition {
            name: "chapters",
            want: json!(want),
            got: json!(got),
            ok: want == got,
        });
    }
    let title = w.title.clone().filter(|_| work.sound_only());
    let mut want: Vec<(String, String)> = title.map(|t| ("title".into(), t)).into_iter().collect();
    want.extend(w.tags.iter().cloned());
    if want.is_empty() && !w.no_tags {
        return;
    }
    let has = tags(&work.output);
    for (k, v) in &want {
        let there = has.iter().find(|t| t.0 == *k).map(|t| t.1.as_str());
        out.push(Condition {
            name: "tag",
            want: json!(format!("{k}={v}")),
            got: json!(there.map_or(format!("no {k}"), |t| format!("{k}={t}"))),
            ok: there.unwrap_or("") == v,
        });
    }
    if w.no_tags {
        let left: Vec<&str> = has
            .iter()
            .map(|t| t.0.as_str())
            .filter(|k| {
                !NOT_KEPT.contains(k) && *k != "language" && !want.iter().any(|t| t.0 == *k)
            })
            .collect();
        out.push(Condition {
            name: "no_tags",
            want: json!([]),
            got: json!(left),
            ok: left.is_empty(),
        });
    }
}
