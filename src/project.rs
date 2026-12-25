//! render's project.json: the keys each object takes and every refusal made before the first
//! stage (validate), the files a project names (input_files, rebase), the delivery templates
//! (templates/*.json, built into the binary) filled with a run's arguments, and the parts of the
//! platform and preset tables render reads. Ported from ffmpeg-skill's render.py.

use crate::brand::{brand_caption_style, close_match, load_brand, type_name};
use crate::decision::truthy;
use crate::fitting::json_repr;
use crate::os::{isabs, path_child};
use crate::platforms::{frame_and_safe, resolve};
use crate::py::{path_join, path_stem, repr};
use crate::runner::{absent_word, abspath, dirname, realpath};
use crate::stage::py_text;
use crate::state::{DieOpts, die, die_hint, die_with, parse_py_float, warn};
use serde_json::{Map, Value, json};
use std::path::Path;

const PROJECT_KEYS: [&str; 18] = [
    "output",
    "platform",
    "frame",
    "clips",
    "transition",
    "silence",
    "brand",
    "captions",
    "graphics",
    "overlays",
    "audio",
    "loudness",
    "fit",
    "export",
    "check",
    "chapters",
    "audiogram",
    "snap",
];

/// Where 4.x took what has one place now; read, and named in no list.
const OLD_KEYS: [(&str, &str); 6] = [
    ("project", "template"),
    ("fit", "aspect"),
    ("fit", "fit"),
    ("fit", "width"),
    ("fit", "height"),
    ("fit", "fps"),
];

fn object_keys(schema: &str) -> Vec<&'static str> {
    let mut k: Vec<&str> = match schema {
        "project" => PROJECT_KEYS.to_vec(),
        "clips[]" => vec!["src", "in", "out", "speed", "snap"],
        "snap" => vec!["to", "tolerance", "min_confidence", "source"],
        "frame" => vec!["aspect", "width", "height", "fps", "fit"],
        "transition" => vec!["type", "duration"],
        "silence" => vec![
            "threshold",
            "min_silence",
            "margin",
            "margin_lead",
            "margin_tail",
        ],
        "audiogram" => vec![
            "image",
            "image_fit",
            "style",
            "position",
            "vis_height",
            "opacity",
            "platform",
            "title",
            "color",
            "background",
            "width",
            "height",
            "fps",
        ],
        "captions" => vec![
            "text",
            "srt",
            "ass",
            "font",
            "size",
            "color",
            "position",
            "margin",
            "animate",
            "highlight_color",
            "outline",
            "karaoke",
            "bold",
            "box",
            "lang",
            "offset",
            "max_lines",
            "min_duration",
            "fit_size",
            "min_size",
            "fit_size_scope",
        ],
        "graphics[]" => vec![
            "template",
            "name",
            "title",
            "subtitle",
            "start",
            "end",
            "position",
            "from",
            "scale",
            "primary",
            "text_color",
            "lang",
            "text",
            "top",
            "bottom",
            "duration",
            "margin",
            "platform",
        ],
        "overlays[]" => vec![
            "logo",
            "image",
            "text",
            "position",
            "start",
            "end",
            "fade",
            "opacity",
            "scale",
            "font_size",
            "font",
            "font_file",
            "margin",
            "box",
            "platform",
            "video",
            "chromakey",
            "chromakey_similarity",
            "chromakey_blend",
        ],
        "audio" => vec![
            "music",
            "replace",
            "music_volume",
            "fade_in",
            "fade_out",
            "music_fade_out",
            "gain",
            "duck_amount",
            "duck_threshold",
            "duck_attack",
            "duck_release",
            "voice",
            "denoise",
            "duck",
            "music_loop",
            "stereo",
            "mono",
            "downmix",
            "stereo_widen",
            "effects",
            "effects_volume",
            "stems",
        ],
        "audio.stems" => vec!["dialogue", "music", "effects"],
        "chapters[]" => vec!["at", "title"],
        "loudness" => vec!["lufs", "tp"],
        "fit" => vec!["duration", "method", "smooth"],
        "export" => vec!["preset", "fit", "crf", "normalize"],
        "check" => vec!["platform", "content"],
        _ => unreachable!(),
    };
    k.sort();
    k
}

/// The slips difflib cannot see.
fn near_key(schema: &str, key: &str) -> Option<&'static str> {
    Some(match (schema, key) {
        ("clips[]", "start" | "from") => "in",
        ("clips[]", "end" | "to") => "out",
        ("audio.stems", "voice" | "speech") => "dialogue",
        ("audio.stems", "sfx") => "effects",
        ("audio.stems", "bed") => "music",
        ("chapters[]", "start" | "time") => "at",
        ("chapters[]", "name") => "title",
        _ => return None,
    })
}

fn check_keys(obj: &Value, schema: &str, label: &str) {
    let Value::Object(o) = obj else { return };
    let valid = object_keys(schema);
    for key in o.keys() {
        if valid.contains(&key.as_str()) || OLD_KEYS.contains(&(schema, key)) {
            continue;
        }
        let near = near_key(schema, key)
            .map(str::to_string)
            .or_else(|| close_match(key, &valid));
        die(format!(
            "{label}: unknown key {}{}",
            repr(key),
            match near {
                Some(n) => format!(" (did you mean {}?)", repr(&n)),
                None => format!(" (valid keys: {})", valid.join(", ")),
            }
        ));
    }
}

/// `{value!r:.60}`
pub fn repr60(v: &Value) -> String {
    crate::fitting::json_said(v).chars().take(60).collect()
}

fn got(v: &Value) -> String {
    format!("got {} {}", type_name(v), repr60(v))
}

fn require_object(obj: &Value, label: &str) {
    if truthy(obj) && !obj.is_object() {
        die(format!("{label}: must be an object {{...}}, {}", got(obj)));
    }
}

pub fn check_snap_to(snap: &Value, label: &str) {
    if !snap.is_object() || !truthy(&snap["to"]) {
        return;
    }
    if !["none", "beats"].contains(&py_text(&snap["to"]).as_str()) {
        die(format!(
            "{label}.to: only \"beats\" (or \"none\") is a beat grid this skill can measure, got {}",
            json_repr(&snap["to"])
        ));
    }
}

fn check_overlay(ov: &Value, label: &str, rendered: bool) {
    if !ov.is_object() {
        return;
    }
    let set = |k: &&&str| !ov[**k].is_null();
    let layers = ["video", "logo", "image", "text"];
    let drawn: Vec<&str> = layers.into_iter().filter(|k| truthy(&ov[*k])).collect();
    if let [one, other, ..] = drawn[..] {
        die(format!(
            "{label}: give one of logo, image, text or video per entry, not {one} and {other} (add a second overlays[] entry for the other layer)"
        ));
    }
    if truthy(&ov["video"]) {
    } else if let Some(k) = ["chromakey", "chromakey_similarity", "chromakey_blend"]
        .iter()
        .find(set)
    {
        die(format!(
            "{label}: {k} keys a colour out of a video layer and needs \"video\" (ffmpeg-skill overlay --chromakey needs --video)"
        ));
    }
    if rendered && truthy(&ov["video"]) && truthy(&ov["fade"]) {
        die(format!(
            "{label}: fade fades an image, logo or text layer; a video layer is shown from start to end without one (drop \"fade\" from this entry)"
        ));
    }
    if ov["chromakey"].is_null()
        && let Some(k) = ["chromakey_similarity", "chromakey_blend"].iter().find(set)
    {
        die(format!(
            "{label}: {k} tunes \"chromakey\", which this entry does not set"
        ));
    }
    if truthy(&ov["text"])
        && !["logo", "image", "video"].iter().any(|k| truthy(&ov[*k]))
        && !ov["scale"].is_null()
    {
        die(format!(
            "{label}: scale sizes an image, logo or video layer; text size is font_size"
        ));
    }
}

const READ_ORDER: [&str; 13] = [
    "clips",
    "audiogram",
    "join",
    "silence",
    "fit",
    "captions",
    "graphics",
    "overlays",
    "audio",
    "loudness",
    "export",
    "chapters",
    "check",
];

/// Whether a run that stops after `stop_after` still runs `stage`.
pub fn reaches(stage: &str, stop_after: Option<&str>) -> bool {
    let at = |s: &str| READ_ORDER.iter().position(|x| *x == s).unwrap();
    stop_after.is_none_or(|s| at(stage) <= at(s))
}

/// float(value), or None where Python raises.
pub fn float_of(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::String(s) => parse_py_float(s),
        _ => None,
    }
}

/// validate_project(): every project error the run would hit, before the first ffmpeg call.
pub fn validate(proj: &Value, timeline: bool, stop_after: Option<&str>) {
    check_keys(proj, "project", "project");
    let clips = &proj["clips"];
    let count = clips.as_array().map_or(0, Vec::len);
    let several = count > 1 && (timeline || !truthy(&proj["audiogram"]));
    let read = |name: &str| {
        let wanted = match name {
            "frame" | "audio" => true,
            "transition" => several,
            _ => !timeline,
        };
        let stage = match name {
            "transition" => "join",
            "audiogram" | "silence" | "fit" | "captions" | "loudness" | "export" | "check" => name,
            _ => return wanted,
        };
        wanted && (timeline || reaches(stage, stop_after))
    };
    for name in [
        "frame",
        "transition",
        "silence",
        "audiogram",
        "captions",
        "audio",
        "loudness",
        "fit",
        "export",
        "check",
        "snap",
    ] {
        if read(name) {
            require_object(&proj[name], name);
        }
        check_keys(&proj[name], name, name);
    }
    check_keys(&proj["audio"]["stems"], "audio.stems", "audio.stems");
    if proj["audio"].is_object() {
        require_object(&proj["audio"]["stems"], "audio.stems");
    }
    let preset = &proj["export"]["preset"];
    if read("export") && truthy(preset) && !preset.is_string() {
        die(format!(
            "export.preset: must be a preset name (a string), {}",
            got(preset)
        ));
    }
    one_answer(proj);
    if let Value::Array(chapters) = &proj["chapters"] {
        for (i, item) in chapters.iter().enumerate() {
            check_keys(item, "chapters[]", &format!("chapters[{i}]"));
            let title = if truthy(&item["title"]) {
                py_text(&item["title"])
            } else {
                String::new()
            };
            if !item.is_object() || item["at"].is_null() || title.trim().is_empty() {
                die(format!(
                    "chapters[{i}]: needs {{\"at\": TIME, \"title\": STR}}"
                ));
            }
            if let Some(bad) = title.chars().find(|c| "\n\r\0".contains(*c)) {
                die(format!(
                    "chapters[{i}].title: holds U+{:04X} ({}), which a chapter title cannot carry -- a title is one line of text; remove it",
                    bad as u32,
                    if bad == '\0' { "NUL" } else { "a line break" }
                ));
            }
        }
    }
    for name in ["clips", "graphics", "overlays"] {
        let items = &proj[name];
        let reads = name == "clips" || (!timeline && reaches(name, stop_after));
        if reads {
            if truthy(items) && !items.is_array() {
                die(format!(
                    "{name}: must be a list of objects [{{...}}], {}",
                    got(items)
                ));
            }
            for (i, item) in items.as_array().into_iter().flatten().enumerate() {
                if !item.is_object() {
                    die(format!(
                        "{name}[{i}]: must be an object {{...}}, {}",
                        got(item)
                    ));
                }
            }
        }
        for (i, item) in items.as_array().into_iter().flatten().enumerate() {
            check_keys(item, &format!("{name}[]"), &format!("{name}[{i}]"));
            if name == "overlays" {
                check_overlay(item, &format!("overlays[{i}]"), reads);
            }
            if name != "clips" {
                continue;
            }
            if !truthy(&item["src"]) {
                die(format!("clips[{i}]: no src"));
            }
            if !item["speed"].is_null() && !timeline {
                let spd = float_of(&item["speed"]).unwrap_or(f64::NAN);
                if !(0.0..f64::INFINITY).contains(&spd) {
                    die(format!(
                        "clips[{i}]: speed must be a positive number, got {}",
                        repr60(&item["speed"])
                    ));
                }
            }
            if !item["snap"].is_null() {
                let label = format!("clips[{i}].snap");
                if !timeline && !(item["in"].is_null() && item["out"].is_null()) {
                    require_object(&item["snap"], &label);
                    check_snap_to(&item["snap"], &label);
                }
                check_keys(&item["snap"], "snap", &label);
            }
        }
    }
    if !timeline && truthy(&proj["audiogram"]) && count > 1 {
        die(format!(
            "audiogram: an audiogram is drawn from one audio source, and this project has {count} clips (only the first would be in the output); join them first (ffmpeg-skill join) and name the joined file as the one clip"
        ));
    }
    let chapters = &proj["chapters"];
    if truthy(chapters) && !chapters.is_string() && !chapters.is_array() {
        die(format!(
            "chapters: must be a chapters file path or a list of {{\"at\": TIME, \"title\": STR}}, {}",
            got(chapters)
        ));
    }
}

/// What would be read past in silence: a second answer to one question, and a setting of something that
/// is not there.
fn one_answer(proj: &Value) {
    let captions = &proj["captions"];
    let from = ["text", "srt", "ass"].into_iter();
    let from: Vec<&str> = from.filter(|k| truthy(&captions[*k])).collect();
    if let [one, other, ..] = from[..] {
        die(format!(
            "captions.{one} and captions.{other}: the captions come from one file; leave one out"
        ));
    }
    let (frame, fit) = (&proj["frame"], &proj["fit"]);
    for k in ["aspect", "fit", "width", "height", "fps"] {
        let (a, b) = (&frame[k], &fit[k]);
        if truthy(a) && truthy(b) && a != b {
            die(format!(
                "frame.{k} is {} and fit.{k} is {}: the picture's shape goes into \"frame\", and \"fit\" says how long it is",
                repr60(a),
                repr60(b)
            ));
        }
    }
    let export = proj["export"].as_object();
    let set = export.and_then(|e| e.iter().find(|(_, v)| !v.is_null()));
    if let Some((k, _)) = set
        && !truthy(&proj["export"]["preset"])
        && !["platform", "template"].iter().any(|k| truthy(&proj[*k]))
    {
        die(format!(
            "export.{k}: nothing reads it without a \"platform\" for the project, or a \"preset\" here"
        ));
    }
}

/// A project in the form the stages read. Its `platform` is where it goes: what is exported, what is
/// checked and where a letter may stand follow it, unless `export` or `check` names its own. 4.x named
/// it in `template`, in the export's preset and in the check.
pub fn settled(proj: &Value) -> Value {
    let Some(mut o) = proj.as_object().cloned() else {
        return proj.clone();
    };
    let old = o.shift_remove("template").filter(truthy);
    let Some(named) = o.get("platform").filter(|p| truthy(p)).cloned() else {
        if let Some(old) = old {
            let own = &proj["check"]["platform"];
            let place = match truthy(own) {
                true => own.clone(),
                false => json!(template_dest(&py_text(&old))),
            };
            o.insert("platform".into(), place);
        }
        return Value::Object(o);
    };
    let place = place_of(&named);
    o.insert("platform".into(), json!(place));
    let mut section = |key: &str, field: &str, value: Option<&str>| {
        let mut s = o.get(key).and_then(Value::as_object).cloned();
        let s = s.get_or_insert_default();
        if let Some(value) = value.filter(|_| !s.get(field).is_some_and(truthy)) {
            s.insert(field.into(), json!(value));
        }
        if !s.is_empty() {
            o.insert(key.into(), Value::Object(s.clone()));
        }
    };
    let writes = is_platform_preset(&place).then_some(place.as_str());
    section("export", "preset", writes);
    section("check", "platform", Some(&place));
    Value::Object(o)
}

/// The place a project's `platform` names, by any of its names.
fn place_of(named: &Value) -> String {
    let place = named.as_str().and_then(|n| resolve(Some(n)));
    if let Some(place) = place.filter(|p| p == "podcast" || p == "broadcast" || has_frame(p)) {
        return place;
    }
    let all = PLACES.join(", ");
    let near = named.as_str().and_then(|n| close_match(n, &PLACES));
    die(format!(
        "platform: {} is no place this knows{}",
        repr60(named),
        match near {
            Some(n) => format!(" (did you mean {}?)", repr(&n)),
            None => format!(" ({all})"),
        }
    ))
}

const PLACES: [&str; 9] = [
    "youtube",
    "shorts",
    "tiktok",
    "reels",
    "x",
    "linkedin",
    "facebook",
    "podcast",
    "broadcast",
];

/// brand_asset_files(path): (key, path) of the logo and the font a brand file names.
pub fn brand_asset_files(path: &str) -> Vec<(&'static str, String)> {
    let Some(data) = crate::pyjson::read_json_soft(path) else {
        return vec![];
    };
    let base = dirname(&realpath(path));
    ["logo", "font_file"]
        .into_iter()
        .filter_map(|key| {
            let v = data[key].as_str().filter(|v| !v.is_empty())?;
            Some((key, under(&base, v)))
        })
        .collect()
}

/// `p` when it is absolute, else str(Path(base) / p).
pub fn under(base: &str, p: &str) -> String {
    if isabs(p) {
        p.to_string()
    } else {
        path_child(base, p)
    }
}

/// project_input_files(proj, rel): every file the project names as an input.
pub fn input_files(proj: &Value, rel: &dyn Fn(&str) -> String) -> Vec<String> {
    let mut found: Vec<String> = vec![];
    let mut add = |v: &Value, must_exist: bool| {
        if let Some(s) = v.as_str().filter(|s| !s.is_empty()) {
            let p = rel(s);
            if !must_exist || Path::new(&p).is_file() {
                found.push(p);
            }
        }
    };
    for c in proj["clips"].as_array().into_iter().flatten() {
        add(&c["src"], false);
        add(&c["snap"]["source"], false);
    }
    for k in ["music", "replace", "effects"] {
        add(&proj["audio"][k], false);
    }
    add(&proj["captions"]["srt"], false);
    add(&proj["captions"]["ass"], false);
    add(&proj["captions"]["text"], true);
    add(&proj["audiogram"]["image"], false);
    add(&proj["snap"]["source"], false);
    add(&proj["brand"], false);
    if let Some(b) = proj["brand"].as_str().filter(|b| !b.is_empty()) {
        let brand = rel(b);
        let data = crate::pyjson::read_json_soft(&brand).unwrap_or(Value::Null);
        for k in ["logo", "font_file"] {
            // resolved against the brand file, as load_brand() resolves them
            if let Some(v) = data[k].as_str().filter(|v| !v.contains("://"))
                && !v.is_empty()
            {
                add(&json!(under(&dirname(&realpath(&brand)), v)), false);
            }
        }
    }
    add(&proj["chapters"], true);
    for ov in proj["overlays"].as_array().into_iter().flatten() {
        for k in ["image", "video", "font_file"] {
            add(&ov[k], false);
        }
    }
    found
}

/// decision.rebase_project_paths(proj, base): a copy whose relative file paths are joined onto it.
pub fn rebase(proj: &Value, base: &str) -> Value {
    let mut out = proj.clone();
    let fix = |obj: &mut Value, key: &str| {
        let Some(o) = obj.as_object_mut() else { return };
        if let Some(Value::String(s)) = o.get(key)
            && !s.is_empty()
            && !isabs(s)
            && !s.contains("://")
        {
            let joined = under(base, s);
            o.insert(key.into(), json!(joined));
        }
    };
    for key in ["output", "brand", "chapters"] {
        fix(&mut out, key);
    }
    let inner = |out: &mut Value, section: &str, keys: &[&str]| {
        if let Some(node) = out.as_object_mut().and_then(|o| o.get_mut(section)) {
            match node {
                Value::Array(list) if section == "clips" || section == "overlays" => {
                    for item in list {
                        for k in keys {
                            fix(item, k);
                        }
                        if section == "clips"
                            && let Some(snap) = item.as_object_mut().and_then(|o| o.get_mut("snap"))
                        {
                            fix(snap, "source");
                        }
                    }
                }
                node if section != "clips" && section != "overlays" => {
                    for k in keys {
                        fix(node, k);
                    }
                }
                _ => {}
            }
        }
    };
    inner(&mut out, "clips", &["src"]);
    inner(&mut out, "snap", &["source"]);
    inner(&mut out, "audio", &["music", "replace", "effects"]);
    inner(&mut out, "captions", &["text", "srt", "ass"]);
    inner(&mut out, "overlays", &["image", "video", "font_file"]);
    inner(&mut out, "audiogram", &["image"]);
    out
}

// ---- presets and platforms ---------------------------------------------------------------------

/// What render reads of an export.py preset: its frame, and whether it copies the picture.
pub struct Preset {
    pub w: Option<i64>,
    pub h: Option<i64>,
    pub copies: bool,
}

pub fn preset(name: &str) -> Option<Preset> {
    let (w, h) = match name {
        "youtube" | "facebook" | "youtube-av1" => (Some(1920), Some(1080)),
        "youtube4k" => (Some(3840), Some(2160)),
        "reels" | "tiktok" | "shorts" => (Some(1080), Some(1920)),
        "x" => (Some(1280), Some(720)),
        "linkedin" => (Some(1080), Some(1080)),
        "gif" => (Some(480), None),
        "prores" | "dnxhr-lb" | "dnxhr-sq" | "dnxhr-hq" | "dnxhr-hqx" | "dnxhr-444"
        | "prores4444" | "prores4444xq" | "qtrle" | "vp9-alpha" | "hap-alpha" | "key-fill"
        | "png-sequence" | "h265" | "copy" | "youtube-hdr" => (None, None),
        _ => return None,
    };
    Some(Preset {
        w,
        h,
        copies: name == "copy",
    })
}

/// `resolve_platform(name) in PLATFORM_OF`: a preset that writes one platform's file.
pub fn is_platform_preset(name: &str) -> bool {
    matches!(
        resolve(Some(name)).as_deref(),
        Some(
            "facebook"
                | "linkedin"
                | "reels"
                | "shorts"
                | "tiktok"
                | "x"
                | "youtube"
                | "youtube-av1"
                | "youtube-hdr"
                | "youtube4k"
        )
    )
}

/// `name in PLATFORMS and PLATFORMS[name].get("frame")`
pub fn has_frame(name: &str) -> bool {
    frame_and_safe(name).is_some_and(|p| p.0.is_some())
}

/// frame_from_preset(frame, export): an aspect-only frame takes the size of an export preset of
/// the same aspect.
pub fn frame_from_preset(frame: &mut Map<String, Value>, export: &Value) {
    let get = |f: &Map<String, Value>, k: &str| f.get(k).cloned().unwrap_or(Value::Null);
    if !truthy(&get(frame, "aspect"))
        || truthy(&get(frame, "width"))
        || truthy(&get(frame, "height"))
    {
        return;
    }
    let name = if truthy(&export["preset"]) {
        py_text(&export["preset"])
    } else {
        String::new()
    };
    let Some(Preset {
        w: Some(w),
        h: Some(h),
        ..
    }) = preset(&name)
    else {
        return;
    };
    // \s*(\d+(?:\.\d+)?)\s*[:/]\s*(\d+(?:\.\d+)?)\s*
    let text = py_text(&get(frame, "aspect"));
    let Some((a, b)) = text.split_once([':', '/']) else {
        return;
    };
    let side = |s: &str| {
        let s = s.trim();
        let (i, f) = s.split_once('.').map_or((s, None), |(i, f)| (i, Some(f)));
        let digits = |x: &str| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit());
        (digits(i) && f.is_none_or(digits)).then(|| s.parse::<f64>().unwrap_or(0.0))
    };
    let (Some(a), Some(b)) = (side(a), side(b)) else {
        return;
    };
    if b == 0.0 || (a / b - w as f64 / h as f64).abs() > 0.01 {
        return;
    }
    frame.insert("width".into(), json!(w));
    frame.insert("height".into(), json!(h));
    warn(
        &format!(
            "frame: {w}x{h} from the {name} export preset (captions and overlays are sized for delivery)"
        ),
        "frame_from_export_preset",
        vec![
            ("preset", json!(name)),
            ("width", json!(w)),
            ("height", json!(h)),
        ],
    );
}

// ---- templates ---------------------------------------------------------------------------------

const TEMPLATES: [(&str, &str); 10] = [
    ("audiogram", include_str!("../templates/audiogram.json")),
    ("facebook", include_str!("../templates/facebook.json")),
    ("linkedin", include_str!("../templates/linkedin.json")),
    ("podcast", include_str!("../templates/podcast.json")),
    ("reels", include_str!("../templates/reels.json")),
    ("shorts", include_str!("../templates/shorts.json")),
    ("tiktok", include_str!("../templates/tiktok.json")),
    ("x", include_str!("../templates/x.json")),
    ("youtube", include_str!("../templates/youtube.json")),
    (
        "youtube-shorts",
        include_str!("../templates/youtube-shorts.json"),
    ),
];

pub fn template_names() -> Vec<&'static str> {
    let mut n: Vec<&str> = TEMPLATES.iter().map(|t| t.0).collect();
    n.sort();
    n
}

pub fn load_template(name: &str) -> Value {
    let found = TEMPLATES.iter().find(|t| t.0 == name);
    found.map_or(Value::Null, |t| {
        serde_json::from_str(t.1).unwrap_or_default()
    })
}

/// The destination a template delivers to.
pub fn template_dest(name: &str) -> String {
    match load_template(name)["platform"].as_str() {
        Some(place) => place.to_string(),
        None => name.to_string(),
    }
}

/// ".mp4", or ".m4a" for a destination with no frame.
pub fn template_ext(dest: &str) -> &'static str {
    if has_frame(dest) { ".mp4" } else { ".m4a" }
}

const PACK_DEFAULT: [&str; 7] = [
    "tiktok", "reels", "shorts", "youtube", "x", "linkedin", "facebook",
];

/// expand_templates(value): the templates a --template names.
pub fn expand_templates(value: &str) -> Vec<String> {
    if value.trim() == "all" {
        return PACK_DEFAULT.map(String::from).to_vec();
    }
    let names: Vec<&str> = value
        .split(',')
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .collect();
    if names.is_empty() {
        die("--template needs a name, a comma-separated list, or 'all'");
    }
    let known = template_names();
    let mut seen: Vec<String> = vec![];
    for name in names {
        let name = if known.contains(&name) {
            name.to_string()
        } else {
            resolve(Some(name)).unwrap_or(name.to_string())
        };
        if !known.contains(&name.as_str()) {
            die_hint(
                format!("unknown template {}", repr(&name)),
                format!("templates: {} (or 'all')", known.join(", ")),
            );
        }
        if !seen.contains(&name) {
            seen.push(name);
        }
    }
    seen
}

/// list_templates(): (max_duration, lufs) of a destination's spec.
pub fn template_limits(dest: &str) -> (Option<i64>, Option<i64>) {
    match dest {
        "tiktok" | "linkedin" => (Some(600), Some(-14)),
        "reels" => (Some(90), Some(-14)),
        "shorts" => (Some(180), Some(-14)),
        "youtube" => (Some(43200), Some(-14)),
        "x" => (Some(140), Some(-14)),
        "facebook" => (Some(14400), Some(-14)),
        "podcast" => (None, Some(-16)),
        _ => (None, None),
    }
}

/// The arguments a template is filled with.
#[derive(Default)]
pub struct Fill {
    pub input: String,
    pub output: Option<String>,
    pub cues: Option<String>,
    pub srt: Option<String>,
    pub logo: Option<String>,
    pub title: Option<String>,
    pub brand: Option<String>,
    pub chapters: Option<String>,
    pub image: Option<String>,
    pub fit: Option<String>,
    pub write_project: bool,
}

fn given(v: &Option<String>) -> Option<&String> {
    v.as_ref().filter(|s| !s.is_empty())
}

fn fill(node: &Value, values: &[(&str, Option<String>)]) -> (Value, bool) {
    match node {
        Value::String(s) => match values.iter().find(|(k, _)| k == s) {
            Some((_, v)) => (json!(v), v.is_some()),
            None => (node.clone(), true),
        },
        Value::Array(list) => (
            Value::Array(
                list.iter()
                    .map(|i| fill(i, values))
                    .filter(|x| x.1)
                    .map(|x| x.0)
                    .collect(),
            ),
            true,
        ),
        Value::Object(o) => {
            let mut out = Map::new();
            let mut complete = true;
            for (k, v) in o {
                match fill(v, values) {
                    (v, true) => {
                        out.insert(k.clone(), v);
                    }
                    _ => complete = false,
                }
            }
            (Value::Object(out), complete)
        }
        _ => (node.clone(), true),
    }
}

fn brand_states_caption_size(path: Option<&String>) -> bool {
    let Some(path) = path.filter(|p| Path::new(p.as_str()).is_file()) else {
        return false;
    };
    let brand = load_brand(Some(path));
    brand_caption_style(&brand["_stated"])
        .get("size")
        .is_some_and(|s| !s.is_null())
}

/// template_project(name, args): one template plus the run's arguments as a ready project.
pub fn template_project(name: &str, a: &Fill) -> Value {
    let mut tpl = load_template(name);
    let dest = template_dest(name);
    if given(&a.srt).is_some() && tpl["captions"].get("text").is_some() {
        let old = tpl["captions"].as_object().unwrap().clone();
        let cap: Map<String, Value> = old
            .into_iter()
            .map(|(k, v)| {
                if k == "text" {
                    ("srt".into(), json!("$SRT"))
                } else {
                    (k, v)
                }
            })
            .collect();
        tpl["captions"] = Value::Object(cap);
    }
    if tpl["captions"].is_object() && has_frame(&dest) {
        let vertical = ["tiktok", "reels", "shorts"].contains(&dest.as_str());
        let bottom = frame_and_safe(&dest).unwrap().1.bottom;
        let units = |f: f64| (f * 288.0).round_ties_even() as i64;
        let states = brand_states_caption_size(given(&a.brand));
        let cap = tpl["captions"].as_object_mut().unwrap();
        cap.insert(
            "size".into(),
            json!(units(if vertical { 0.0833 } else { 0.0694 })),
        );
        cap.insert("margin".into(), json!(units(bottom)));
        for (k, v) in [
            ("position", json!("bottom")),
            ("animate", json!(if vertical { "pop" } else { "none" })),
            ("outline", json!(2)),
        ] {
            cap.entry(k).or_insert(v);
        }
        if !states {
            cap.entry("fit_size").or_insert(json!("on"));
        }
    }
    let output = given(&a.output).cloned().unwrap_or_else(|| {
        let stem = path_stem(&a.input);
        let parent = dirname(&realpath(&a.input));
        path_join(&parent, &format!("{stem}_{name}{}", template_ext(&dest)))
    });
    let abs = |v: &Option<String>| given(v).map(|p| abspath(p));
    let values = [
        ("$INPUT", Some(abspath(&a.input))),
        ("$OUTPUT", Some(abspath(&output))),
        ("$CUES", abs(&a.cues)),
        ("$SRT", abs(&a.srt)),
        ("$LOGO", abs(&a.logo)),
        ("$BRAND", abs(&a.brand)),
        ("$CHAPTERS", abs(&a.chapters)),
        ("$TITLE", a.title.clone()),
        ("$IMAGE", abs(&a.image)),
    ];
    for (flag, path) in [
        ("--cues", &a.cues),
        ("--srt", &a.srt),
        ("--logo", &a.logo),
        ("--brand", &a.brand),
        ("--chapters", &a.chapters),
        ("--image", &a.image),
    ] {
        if let Some(p) = given(path)
            && !Path::new(p).is_file()
        {
            die(format!("{flag}: file {}: {p}", absent_word(p)));
        }
    }
    let wants_image = tpl["audiogram"]
        .as_object()
        .is_some_and(|o| o.values().any(|v| v == "$IMAGE"));
    if wants_image && given(&a.image).is_none() && !a.write_project {
        die_with(
            "input",
            format!(
                "--template {name} draws the sound over a still picture and needs --image FILE (a local file: nothing is fetched and no cover art is invented)"
            ),
            DieOpts {
                hint: Some("for a plain colour behind the waveform, write the project with --write-project and give it \"audiogram\": {\"background\": COLOUR}".into()),
                ..Default::default()
            },
        );
    }
    let logo = values
        .iter()
        .find(|(k, _)| *k == "$LOGO")
        .unwrap()
        .1
        .clone();
    let (mut proj, _) = fill(&tpl, &values);
    if given(&a.logo).is_some()
        && let Some(overlays) = proj["overlays"].as_array_mut()
    {
        for ov in overlays {
            // as wide as overlay --logo draws it: at its own width a large file covered most of
            // the frame
            if ov["image"].as_str() == logo.as_deref()
                && let Some(o) = ov.as_object_mut()
            {
                o.entry("scale").or_insert_with(|| {
                    load_brand(given(&a.brand).map(String::as_str))["logo_scale"].clone()
                });
            }
        }
    }
    if let Some(fit) = given(&a.fit) {
        let o = proj.as_object_mut().unwrap();
        let frame = o.entry("frame").or_insert(json!({}));
        frame["fit"] = json!(fit);
    }
    proj
}

/// The starter project --init writes.
pub fn starter() -> Value {
    json!({
        "output": "final.mp4",
        "platform": "youtube",
        "frame": {"aspect": "16:9", "width": 1920, "fps": 30},
        "clips": [{"src": "REPLACE_ME.mp4", "in": "0:00", "out": "0:30"}],
        "transition": {"type": "fade", "duration": 0.5},
        "silence": null,
        "brand": null,
        "captions": null,
        "graphics": [],
        "overlays": [],
        "audio": null,
        "fit": null,
        "chapters": null,
    })
}
