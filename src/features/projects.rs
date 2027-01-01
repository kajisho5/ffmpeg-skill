//! Import bounded subsets of pinned request formats. Do not reinterpret a
//! multi-step graph as its first operation, or retry failed writes via Python.
use super::{Value, bounds, json, media, native, os};
use ffskill::files;
use std::collections::BTreeMap;
use std::sync::LazyLock;
type Answer = Result<Value, String>;
static PROJECTS: LazyLock<BTreeMap<String, Vec<String>>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../extensions/projects.json"))
        .expect("project operations")
});
pub(super) fn contains(name: &str) -> bool {
    PROJECTS.contains_key(name)
}
pub(super) fn catalog() -> Value {
    json!(*PROJECTS)
}

fn fields(d: &Value, keys: &str) -> Result<(), String> {
    let obj = d.as_object().ok_or("expected object")?;
    for k in obj.keys() {
        if !keys.split_whitespace().any(|s| s == k) {
            return Err(format!("unsupported project field {k}"));
        }
    }
    Ok(())
}
fn text<'a>(d: &'a Value, key: &str) -> Result<&'a str, String> {
    d[key]
        .as_str()
        .filter(|s| !s.trim().is_empty() && !s.chars().any(char::is_control))
        .ok_or_else(|| format!("invalid {key}"))
}
fn one<'a>(d: &'a Value, key: &str) -> Result<&'a Value, String> {
    match d[key].as_array().map(Vec::as_slice) {
        Some([v]) => Ok(v),
        _ => Err(format!("need exactly one item in {key}")),
    }
}
fn expect(v: &Value, want: &str) -> Result<(), String> {
    if v == want {
        Ok(())
    } else {
        Err(format!("expected {want}"))
    }
}
fn output(d: &Value) -> Result<&str, String> {
    let path = text(d, "path")?;
    if d.get("format").is_some() {
        let ext = text(d, "format")?;
        if !matches!(
            ext,
            "png" | "jpg" | "jpeg" | "mp4" | "mov" | "mkv" | "wav" | "flac" | "m4a" | "mp3"
        ) || !path.to_lowercase().ends_with(&format!(".{ext}"))
        {
            return Err("output path must match format".into());
        }
    }
    Ok(path)
}
fn safe(path: &str) -> Result<(), String> {
    if os::isabs(path)
        || path.contains(':')
        || path.split(['/', '\\']).any(|p| p == ".." || p.is_empty())
    {
        return Err("project paths must be relative to the working directory".into());
    }
    Ok(())
}
/// Restrict these adapters to project-relative paths. The core tools also
/// check symlinks and any caller-supplied read/write roots.
fn execute(name: &str, kind: &str, input: &str, out: &str, params: Value) -> Answer {
    if !PROJECTS[name].iter().any(|k| k == kind) {
        return Err(format!("{name}: {kind} is not supported by this importer"));
    }
    safe(input)?;
    safe(out)?;
    let route = format!(
        "{}/{}",
        name.split_once('/').unwrap().0,
        kind.to_ascii_lowercase()
    );
    if !media::contains(&route) {
        return Err(format!("no destination for {route}"));
    }
    if let Some(path) = params.get("lut_path") {
        safe(path.as_str().ok_or("expected LUT path")?)?
    }
    let result = media::run(&route, &json!({"input":input,"output":out,"params":params}))?;
    Ok(json!({"route":route,"media":result}))
}
fn anchor(p: &mut Value) -> Result<(), String> {
    if let Some(anchor) = p.as_object_mut().and_then(|o| o.remove("anchor")) {
        fields(&anchor, "x y")?;
        for (key, dest) in [("x", "crop_x"), ("y", "crop_y")] {
            if p.get(dest).is_some() {
                return Err("conflicting crop position".into());
            }
            let pos = anchor[key]
                .as_f64()
                .filter(|v| (0.0..=1.).contains(v))
                .ok_or("invalid anchor")?;
            p[dest] = json!(format!("{pos:.3}"));
        }
    }
    Ok(())
}
fn video(name: &str, d: &Value) -> Answer {
    fields(d, "id sources operations outputs")?;
    text(d, "id")?;
    let (src, op, out) = (
        one(d, "sources")?,
        one(d, "operations")?,
        one(d, "outputs")?,
    );
    fields(src, "id path")?;
    fields(op, "id type input params")?;
    fields(out, "id operation path")?;
    text(out, "id")?;
    expect(&op["input"], text(src, "id")?)?;
    expect(&out["operation"], text(op, "id")?)?;
    let mut p = op.get("params").cloned().unwrap_or(json!({}));
    if op["type"] == "FILL" {
        anchor(&mut p)?;
    }
    execute(name, text(op, "type")?, text(src, "path")?, output(out)?, p)
}
fn grading_or_audio(name: &str, d: &Value) -> Answer {
    let audio = name == "audio-production/run";
    fields(
        d,
        if audio {
            "project_id sources tracks operations outputs"
        } else {
            "project_id source operations outputs"
        },
    )?;
    text(d, "project_id")?;
    let (op, out) = (one(d, "operations")?, one(d, "outputs")?);
    fields(out, "output_id operation path format")?;
    text(out, "output_id")?;
    expect(&out["operation"], &format!("op:{}", text(op, "op_id")?))?;
    let src = if audio {
        fields(op, "op_id type inputs parameters")?;
        let (track, src) = (one(d, "tracks")?, one(d, "sources")?);
        fields(track, "track_id source_id")?;
        expect(
            one(op, "inputs")?,
            &format!("track:{}", text(track, "track_id")?),
        )?;
        expect(&track["source_id"], text(src, "source_id")?)?;
        src
    } else {
        fields(op, "op_id type input parameters")?;
        expect(&op["input"], "source")?;
        &d["source"]
    };
    fields(src, "source_id path")?;
    text(src, "source_id")?;
    let mut p = op.get("parameters").cloned().unwrap_or(json!({}));
    let kind = text(op, "type")?;
    if kind == "NOISE_REDUCTION" {
        expect(&p["mode"], "fft")?;
        p.as_object_mut().unwrap().remove("mode");
    }
    if kind == "HDR_TO_SDR"
        && let Some(peak) = p.as_object_mut().and_then(|o| o.remove("peak_nits"))
    {
        if p.get("peak").is_some() {
            return Err("conflicting peak".into());
        }
        p["peak"] = peak;
    }
    if kind == "LEGALIZE"
        && let Some(o) = p.as_object_mut()
    {
        o.entry("profile").or_insert(json!("bt709"));
    }
    execute(name, kind, text(src, "path")?, output(out)?, p)
}
/// `motion-graphics/lower_thirds` writes down how wide a name may be.
const NO_FIT: &str = "`fit` is not carried out: a long name is drawn as long as it is (parameters.scale makes it smaller)";
fn graphics(name: &str, d: &Value) -> Answer {
    fields(d, "schema video output elements")?;
    fields(&d["video"], "path")?;
    fields(&d["output"], "path")?;
    let element = one(d, "elements")?;
    fields(element, "type id start end parameters fit")?;
    text(element, "id")?;
    if element.get("fit").is_some() {
        ffskill::state::note(NO_FIT);
    }
    let mut p = element.get("parameters").cloned().unwrap_or(json!({}));
    let obj = p.as_object_mut().ok_or("expected parameters")?;
    for k in ["start", "end"] {
        if let Some(v) = element.get(k)
            && (v.as_f64().is_none() || obj.insert(k.into(), v.clone()).is_some())
        {
            return Err(format!("invalid or duplicate {k}"));
        }
    }
    execute(
        name,
        text(element, "type")?,
        text(&d["video"], "path")?,
        output(&d["output"])?,
        p,
    )
}
fn thumbnail(name: &str, d: &Value) -> Answer {
    fields(d, "tool params")?;
    expect(&d["tool"], "thumbnail/extract_frame")?;
    let p = &d["params"];
    fields(p, "source output")?;
    fields(&p["source"], "path timestamp")?;
    fields(&p["output"], "path format")?;
    execute(
        name,
        "extract_frame",
        text(&p["source"], "path")?,
        output(&p["output"])?,
        json!({"timestamp":p["source"]["timestamp"]}),
    )
}
fn subtitle(d: &Value) -> Answer {
    fields(d, "operation workspace format output_path subtitle")?;
    expect(&d["operation"], "generate")?;
    if d.get("workspace").is_some() && os::realpath(text(d, "workspace")?) != os::realpath(".") {
        return Err("workspace must be the working directory".into());
    }
    let path = text(d, "output_path")?;
    safe(path)?;
    let path = os::abspath(path);
    if let Some((_, msg, _)) = bounds::outside_refusal(&path, true) {
        return Err(msg);
    }
    let mut input = d["subtitle"].clone();
    let obj = input.as_object_mut().ok_or("missing subtitle")?;
    if obj.insert("format".into(), d["format"].clone()).is_some() {
        return Err("duplicate format".into());
    }
    let generated = native::lookup("subtitle/generate").unwrap().1(&input)?;
    let stage = media::Stage::new(&path)?;
    let tmp = stage.file("subtitles");
    files::own(&tmp, generated["text"].as_str().unwrap().as_bytes())
        .and_then(|_| files::put_new(&tmp, &path))
        .map_err(|e| format!("{path}: {e}"))?;
    Ok(json!({"route":"subtitle/generate","output":path,"format":d["format"]}))
}
mod graph;
mod sound;
mod timeline;
mod video_fx;
fn one_step(domain: &str, kind: &str, input: &str, output: &str, params: Value) -> Answer {
    let route = format!("{domain}/{}", kind.to_ascii_lowercase());
    if !media::contains(&route) {
        return Err(format!("no media route for {route}"));
    }
    media::run(
        &route,
        &json!({"input":input,"output":output,"params":params}),
    )
}
fn additional(name: &str) -> &'static [&'static str] {
    match name {
        "color-grading/run" => &["OCIO_TRANSFORM", "MATCH_CAMERA"],
        "video-editing/run" => &["CONCAT", "OVERLAY", "PUNCH_IN", "CONDENSE"],
        "audio-production/run" => &[
            "MIX",
            "MIX_TRACKS",
            "MIX_AT",
            "AUTOMIX",
            "CONCAT",
            "STEMS",
            "LOUDNESS_SET",
            "MATCH_REFERENCE",
            "DYNAMICS",
            "SILENCE_REMOVE",
        ],
        "motion-graphics/run" => &[
            "image_overlay",
            "video_overlay",
            "rendered_layer",
            "logo",
            "shape",
        ],
        _ => &[],
    }
}
pub(super) fn graphs() -> Value {
    let mut m = json!({});
    for (name, ops) in PROJECTS
        .iter()
        .filter(|(name, _)| !matches!(name.as_str(), "thumbnail/run" | "subtitle/run"))
    {
        m[name] = json!(
            ops.iter()
                .map(String::as_str)
                .chain(additional(name).iter().copied())
                .collect::<Vec<_>>()
        );
    }
    m
}
fn use_graph(name: &str, d: &Value) -> bool {
    if name == "video-editing/run" && d.get("timing").is_some() {
        return true;
    }
    let p = &d["project"];
    let multi = |v: &Value| v.as_array().is_some_and(|l| l.len() > 1);
    if name == "motion-graphics/run" {
        return multi(&d["elements"])
            || additional(name).contains(&d["elements"][0]["type"].as_str().unwrap_or(""));
    }
    let t = &p["tracks"][0];
    let op = &p["operations"][0];
    ["sources", "tracks", "operations", "outputs"]
        .iter()
        .any(|k| multi(&p[*k]))
        || additional(name).contains(&op["type"].as_str().unwrap_or(""))
        || p["sources"][0].get("kind").is_some()
        || ["gain_db", "range", "label"]
            .iter()
            .any(|k| t.get(*k).is_some())
        || name == "video-editing/run"
            && (p.get("id").is_none()
                || op["type"] == "IMAGE_INSERT" && op["params"].get("fps").is_none())
}
pub(super) fn run(name: &str, d: &Value) -> Answer {
    if name == "thumbnail/run" {
        return thumbnail(name, d);
    }
    if name == "subtitle/run" {
        return subtitle(d);
    }
    let domain = name.split_once('/').unwrap().0;
    expect(&d["schema"], &format!("{domain}/request@1"))?;
    if use_graph(name, d) {
        return graph::run(name, d);
    }
    if domain == "motion-graphics" {
        return graphics(name, d);
    }
    fields(d, "schema project")?;
    if domain == "video-editing" {
        video(name, &d["project"])
    } else {
        grading_or_audio(name, &d["project"])
    }
}
