//! render --compare-project OLD.json: where the new render may differ from the previous one, read
//! from the two projects and written as check's --expect-changed / --expect-audio-changed /
//! --expect-removed; an edit no span states is refused before the first stage. Ported from
//! render.py's derive_scope() and compare_plan().

use crate::clock::read_time;
use crate::cuetimes::{cue_time, cue_times_match};
use crate::decision::truthy;
use crate::probe::{Role, probe};
use crate::project::{
    brand_asset_files, float_of, is_platform_preset, rebase, settled, under, validate,
};
use crate::pyjson::read_json;
use crate::round_to;
use crate::runner::{absent_word, abspath, dirname, realpath};
use crate::stage::py_text;
use crate::stagecache::file_key;
use crate::state::{die, refuse};
use serde_json::{Map, Value, json};
use std::path::Path;

const TIMELINE: [&str; 7] = [
    "clips",
    "transition",
    "silence",
    "fit",
    "frame",
    "audiogram",
    "snap",
];

/// _fp(value): each file it names (absolute after the rebase) as that file's fingerprint.
fn fp(v: &Value) -> Value {
    match v {
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), fp(v))).collect()),
        Value::Array(a) => Value::Array(a.iter().map(fp).collect()),
        Value::String(s) if crate::os::isabs(s) && Path::new(s).is_file() => {
            json!(file_key(s).unwrap_or_else(|_| s.clone()))
        }
        // 1 == 1.0 == True, as Python compares them
        Value::Bool(b) => json!(f64::from(u8::from(*b))),
        Value::Number(n) => json!(n.as_f64()),
        v => v.clone(),
    }
}

fn differs(a: &Value, b: &Value) -> bool {
    fp(a) != fp(b)
}

/// A project's time in seconds.
fn secs(v: &Value) -> Option<f64> {
    read_time(&py_text(v), None).ok()
}

fn r6(x: f64) -> f64 {
    round_to(x, 6)
}

type Cue = (f64, f64, String);

/// The cues a captions block burns, or None when only caption's own run could time them.
fn cues(cap: &Value) -> Option<Vec<Cue>> {
    if !cap.is_object() {
        return Some(vec![]);
    }
    let raw: Vec<Cue> = if truthy(&cap["srt"]) {
        crate::captions::parse_srt(cap["srt"].as_str()?)
    } else {
        let path = cap["text"].as_str().filter(|t| Path::new(t).is_file())?;
        let text = String::from_utf8(std::fs::read(path).ok()?).ok()?;
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut raw = vec![];
        let mut cursor = 0.0;
        for line in text.split('\n').filter(|l| !l.trim().is_empty()) {
            let cue = match cue_times_match(line) {
                Some((a, _, b, text)) => (
                    cue_time(&a, None).ok()?,
                    cue_time(&b, None).ok()?,
                    text.trim().to_string(),
                ),
                None => (cursor, cursor + 3.0, line.trim().to_string()),
            };
            cursor = cue.1;
            raw.push(cue);
        }
        raw
    };
    let off = if truthy(&cap["offset"]) {
        float_of(&cap["offset"])?
    } else {
        0.0
    };
    let least = match cap.get("min_duration") {
        Some(v) => float_of(v)?,
        None => 1.0,
    };
    Some(
        raw.into_iter()
            .map(|(s, e, t)| (r6(s + off), r6(e.max(s + least) + off), t))
            .collect(),
    )
}

type Spans = Vec<(f64, f64)>;

fn list(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

/// _trim(old, new, end): the spans a trim at either end cut out and how far the start moved, or
/// why the timeline change is not one.
fn trim(old: &Value, new: &Value, end: f64) -> Result<(Spans, f64), String> {
    let (oc, nc) = (list(&old["clips"]), list(&new["clips"]));
    let others: Vec<&str> = TIMELINE[1..]
        .iter()
        .copied()
        .filter(|k| differs(&old[*k], &new[*k]))
        .collect();
    if !others.is_empty() || oc.len() != nc.len() {
        let what = if others.is_empty() {
            "clips: a clip added or removed".to_string()
        } else {
            others.join(", ")
        };
        return Err(format!("{what} moves frames by more than a declared cut"));
    }
    if ["silence", "audiogram", "snap"]
        .iter()
        .any(|k| truthy(&new[*k]))
        || !new["fit"]["duration"].is_null()
    {
        return Err("clips: a trim under a silence cut, an audiogram, a beat snap or a fit duration moves frames by what that stage measures".into());
    }
    let last = oc.len().wrapping_sub(1);
    for (i, (a, b)) in oc.iter().zip(&nc).enumerate() {
        let keys = |v: &Value| -> Vec<String> {
            v.as_object()
                .map(|o| o.keys().cloned().collect())
                .unwrap_or_default()
        };
        let mut moved: Vec<String> = keys(a);
        moved.extend(keys(b).into_iter().filter(|k| a.get(k).is_none()));
        moved.retain(|k| {
            differs(&a[k.as_str()], &b[k.as_str()])
                && !(k == "in" && i == 0 || k == "out" && i == last)
        });
        moved.sort();
        if !moved.is_empty() {
            return Err(format!(
                "clips[{i}]: {} changed; only a later in on the first clip and an earlier out on the last map to a cut",
                moved.join(", ")
            ));
        }
    }
    let bad = || "clips: an in or out that is not in seconds or H:MM:SS".to_string();
    let time = |v: &Value, default: Option<f64>| match v {
        Value::Null => Ok(default),
        v => secs(v).map(Some).ok_or_else(bad),
    };
    let (i0, i1) = (
        time(&oc[0]["in"], Some(0.0))?.unwrap(),
        time(&nc[0]["in"], Some(0.0))?.unwrap(),
    );
    let (mut o0, o1) = (time(&oc[last]["out"], None)?, time(&nc[last]["out"], None)?);
    if o0.is_none() && o1.is_some() {
        o0 = probe(&py_text(&oc[last]["src"]), Role::Input)["duration"].as_f64();
    }
    if i1 < i0 || o1.is_none() != o0.is_none() || o1.is_some_and(|o| o > o0.unwrap()) {
        return Err("clips: the new cut has frames the previous render does not have, so nothing to compare them with".into());
    }
    let speed = |c: &Value| {
        let s = if truthy(&c["speed"]) {
            float_of(&c["speed"]).unwrap_or(1.0)
        } else {
            1.0
        };
        if s == 0.0 { 1.0 } else { s }
    };
    let (first_speed, last_speed) = (speed(&oc[0]), speed(&oc[last]));
    let head = (i1 - i0) / first_speed;
    let mut removed = vec![];
    if head > 0.0 {
        removed.push((0.0, r6(head)));
    }
    if let (Some(o1), Some(o0)) = (o1, o0)
        && o1 < o0
    {
        let from = if oc.len() == 1 {
            (o1 - i0) / first_speed
        } else {
            end - (o0 - o1) / last_speed
        };
        removed.push((r6(from), end));
    }
    Ok((removed, head))
}

struct Scope {
    differences: Vec<Value>,
    not_derivable: Vec<String>,
    removed: Spans,
    picture: Spans,
    sound: Spans,
}

/// sorted(set(spans))
fn unique(mut spans: Spans) -> Spans {
    spans.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    spans.dedup();
    spans
}

fn pairs(spans: &Spans) -> Value {
    json!(spans.iter().map(|(s, e)| json!([s, e])).collect::<Vec<_>>())
}

impl Scope {
    fn whole(&mut self, key: &str, sides: &[&str], end: f64) {
        let mut entry = json!({"key": key});
        for side in sides {
            entry[*side] = json!("whole");
            match *side {
                "picture" => self.picture.push((0.0, end)),
                _ => self.sound.push((0.0, end)),
            }
        }
        self.differences.push(entry);
    }

    /// A cue or a layer drawn in these windows ((start, end or None for the end)).
    fn changed(&mut self, key: &str, windows: &[(f64, Option<f64>)], end: f64) {
        let got = unique(
            windows
                .iter()
                .filter(|w| w.1.is_none_or(|e| e >= 0.0))
                .map(|w| (w.0.max(0.0), w.1.unwrap_or(end)))
                .collect(),
        );
        self.picture.extend(got.iter().copied());
        if !got.is_empty() {
            self.differences
                .push(json!({"key": key, "picture": pairs(&got)}));
        }
    }
}

fn without(v: &Value, keys: &[&str]) -> Value {
    let o = v.as_object().cloned().unwrap_or_default();
    Value::Object(
        o.into_iter()
            .filter(|(k, _)| !keys.contains(&k.as_str()))
            .collect::<Map<_, _>>(),
    )
}

/// derive_scope(old, new, end)
fn derive(old: &Value, new: &Value, end: f64) -> Scope {
    let mut s = Scope {
        differences: vec![],
        not_derivable: vec![],
        removed: vec![],
        picture: vec![],
        sound: vec![],
    };
    let mut shift = 0.0;
    if TIMELINE.iter().any(|k| differs(&old[*k], &new[*k])) {
        match trim(old, new, end) {
            Err(why) => s.not_derivable.push(why),
            Ok((removed, head)) => {
                shift = head;
                s.differences
                    .push(json!({"key": "clips", "removed": pairs(&removed)}));
                s.removed = removed;
            }
        }
    }
    let ex = &new["export"];
    let normalizes = truthy(&new["loudness"])
        || match &ex["normalize"] {
            Value::Null => truthy(&ex["preset"]) && is_platform_preset(&py_text(&ex["preset"])),
            v => truthy(v),
        };
    if !s.removed.is_empty() && (truthy(&new["audio"]) || normalizes) {
        s.whole("clips", &["sound"], end);
    }
    let mut keys: Vec<&String> = old
        .as_object()
        .into_iter()
        .chain(new.as_object())
        .flat_map(|o| o.keys())
        .collect();
    keys.sort();
    keys.dedup();
    for key in keys {
        let key = key.as_str();
        if TIMELINE.contains(&key) || ["captions", "graphics", "overlays"].contains(&key) {
            continue;
        }
        let (mut a, mut b) = (fp(&old[key]), fp(&new[key]));
        if key == "brand" {
            // the brand file's bytes, and the names of the files it points at
            let with = |raw: &Value, hashed: Value| match raw.as_str().filter(|p| !p.is_empty()) {
                Some(p) => json!([hashed, brand_asset_files(p)]),
                None => hashed,
            };
            (a, b) = (with(&old[key], a), with(&new[key], b));
        }
        if a == b {
            continue;
        }
        let sides: &[&str] = match key {
            "brand" | "platform" => &["picture"],
            "audio" | "loudness" => &["sound"],
            "export" => &["picture", "sound"],
            _ => continue,
        };
        s.whole(key, sides, end);
    }

    let (ca, cb) = (&old["captions"], &new["captions"]);
    if differs(ca, cb) || (!s.removed.is_empty() && truthy(cb)) {
        match (cues(ca), cues(cb)) {
            (Some(qa), Some(qb)) => {
                let qa: Vec<Cue> = qa
                    .into_iter()
                    .map(|(a, b, t)| (r6(a - shift), r6(b - shift), t))
                    .collect();
                let restyled = truthy(ca)
                    && truthy(cb)
                    && differs(
                        &without(ca, &["text", "srt"]),
                        &without(cb, &["text", "srt"]),
                    );
                let gone = qa
                    .iter()
                    .filter(|c| restyled || c.0 < 0.0 || !qb.contains(c));
                let added = qb.iter().filter(|c| restyled || !qa.contains(c));
                let moved: Vec<(f64, Option<f64>)> =
                    gone.chain(added).map(|c| (c.0, Some(c.1))).collect();
                if !moved.is_empty() {
                    s.changed("captions", &moved, end);
                }
            }
            _ => s.whole("captions", &["picture"], end),
        }
    }
    for kind in ["graphics", "overlays"] {
        let (la, lb) = (list(&old[kind]), list(&new[kind]));
        for i in 0..la.len().max(lb.len()) {
            let at = |l: &Vec<Value>| l.get(i).filter(|v| truthy(v)).cloned();
            let (a, b) = (at(&la), at(&lb));
            let window = |x: &Value, by: f64| -> Option<(f64, Option<f64>)> {
                let start = match &x["start"] {
                    Value::Null => 0.0,
                    v => secs(v)?,
                };
                let stop = match &x["end"] {
                    Value::Null => None,
                    v => Some(r6(secs(v)? - by)),
                };
                Some((r6(start - by), stop))
            };
            let wa = a.as_ref().map(|x| window(x, shift));
            let wb = b.as_ref().map(|x| window(x, 0.0));
            if wa == Some(None) || wb == Some(None) {
                s.not_derivable.push(format!(
                    "{kind}[{i}]: a start or end that is not in seconds or H:MM:SS"
                ));
                continue;
            }
            let (wa, wb) = (wa.flatten(), wb.flatten());
            let mut same = false;
            if let (Some(a), Some(b), Some(wa), Some(wb)) = (&a, &b, &wa, &wb) {
                same = !differs(
                    &without(a, &["start", "end"]),
                    &without(b, &["start", "end"]),
                );
                let cut = !s.removed.is_empty();
                let moving = truthy(&b["video"]);
                if same
                    && [a, b]
                        .iter()
                        .all(|x| x["start"].is_null() && x["end"].is_null())
                {
                    same = !cut || (kind == "overlays" && !moving && !truthy(&b["fade"]));
                } else if same {
                    same = wa == wb && (!cut || (!moving && !b["end"].is_null() && wa.0 >= 0.0));
                }
            }
            if !same {
                let windows: Vec<(f64, Option<f64>)> = [wa, wb].into_iter().flatten().collect();
                s.changed(&format!("{kind}[{i}]"), &windows, end);
            }
        }
    }
    s.picture = unique(std::mem::take(&mut s.picture));
    s.sound = unique(std::mem::take(&mut s.sound));
    s
}

/// compare_plan(path, new): the previous render and the derived declaration, or a refusal.
pub fn compare_plan(path: &str, new: &Value) -> Value {
    let old = match read_json(path) {
        Ok(v) => v,
        Err(m) => die(format!("--compare-project: cannot read {path}: {m}")),
    };
    if !old.is_object() || old.get("plan_version").is_some() {
        die(format!("--compare-project {path}: not a render project"));
    }
    validate(&old, false, None);
    let base = dirname(&realpath(path));
    let old = rebase(&settled(&old), &base);
    let reference = if truthy(&old["output"]) {
        py_text(&old["output"])
    } else {
        under(&base, "final.mp4")
    };
    if !Path::new(&reference).is_file() {
        die(format!(
            "--compare-project: the previous render {}: {reference}; render {path} first, or name the project that wrote it",
            absent_word(&reference)
        ));
    }
    let meta = probe(&reference, Role::Input);
    let (video, audio) = (truthy(&meta["video"]), truthy(&meta["audio"]));
    let Some(length) = meta["duration"]
        .as_f64()
        .filter(|d| *d != 0.0 && (video || audio))
    else {
        die(format!(
            "--compare-project: the previous render {reference} has no picture or sound of a length ffprobe can read"
        ))
    };
    let s = derive(&old, new, round_to(length, 3));
    if !s.not_derivable.is_empty() {
        refuse(
            "input",
            "project_diff_not_derivable",
            format!(
                "--compare-project {path}: the change cannot be stated as spans: {}",
                s.not_derivable.join("; ")
            ),
            Some("render without --compare-project, or make the edit one a span states (a layer, a cue, a trim at either end)".into()),
            json!({"project": path, "reference": reference, "not_derivable": s.not_derivable, "differences": s.differences}),
        );
    }
    let flag = |spans: &Spans| -> Vec<String> {
        spans
            .iter()
            .map(|(s, e)| format!("{s:.3}-{e:.3}"))
            .collect()
    };
    let or_none = |spans: &Spans| {
        let f = flag(spans);
        json!(if f.is_empty() { vec!["none".into()] } else { f })
    };
    json!({"project": abspath(path), "reference": reference, "differences": s.differences,
        "expect_changed": if video { or_none(&s.picture) } else { Value::Null },
        "expect_audio_changed": if audio { or_none(&s.sound) } else { Value::Null },
        "expect_removed": flag(&s.removed), "check": null, "ok": null})
}
