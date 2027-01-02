//! Resolve the legacy operation DAG before rendering. IDs are never file names.
//! Edges are ordered lists: a repeated shot or the same take at two levels
//! must survive dependency sorting. Each producer is rendered once.
mod camera;
mod groups;
mod ocio;
use super::*;
use super::{sound, video_fx};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

struct Step {
    id: String,
    kind: String,
    refs: Vec<String>,
    params: Value,
}
struct Target {
    id: String,
    from: String,
    path: String,
}
struct Plan {
    domain: String,
    sources: BTreeMap<String, String>,
    images: BTreeSet<String>,
    steps: Vec<Step>,
    targets: Vec<Target>,
}
fn array<'a>(d: &'a Value, k: &str) -> Result<&'a [Value], String> {
    d[k].as_array()
        .filter(|l| (1..=500).contains(&l.len()))
        .map(Vec::as_slice)
        .ok_or_else(|| format!("{k} must have 1..500 items"))
}
fn refs(d: &Value, k: &str) -> Result<Vec<String>, String> {
    array(d, k)?
        .iter()
        .map(|x| {
            x.as_str()
                .filter(|s| !s.is_empty())
                .map(String::from)
                .ok_or_else(|| format!("invalid {k} reference"))
        })
        .collect()
}
fn checked(path: &str, write: bool) -> Result<String, String> {
    safe(path)?;
    let p = os::abspath(path);
    if let Some((_, why, _)) = bounds::outside_refusal(&p, write) {
        return Err(why);
    }
    if write {
        if Path::new(&p).symlink_metadata().is_ok() || !Path::new(&os::dirname(&p)).is_dir() {
            return Err(format!(
                "output exists or parent directory is missing: {path}"
            ));
        }
    } else if !Path::new(&p).is_file() {
        return Err(format!("missing source: {path}"));
    }
    Ok(p)
}
impl Plan {
    fn source(&mut self, id: String, path: &str, image: bool) -> Result<(), String> {
        if self
            .sources
            .insert(id.clone(), checked(path, false)?)
            .is_some()
        {
            return Err(format!("duplicate source {id}"));
        }
        if image {
            self.images.insert(id);
        }
        Ok(())
    }
    fn load(name: &str, d: &Value) -> Result<Self, String> {
        let domain = name.trim_end_matches("/run");
        let mut plan = Self {
            domain: domain.into(),
            sources: BTreeMap::new(),
            images: BTreeSet::new(),
            steps: vec![],
            targets: vec![],
        };
        if domain == "motion-graphics" {
            fields(d, "schema video output elements")?;
            fields(&d["video"], "path")?;
            fields(&d["output"], "path")?;
            plan.source("video".into(), text(&d["video"], "path")?, false)?;
            let mut last = String::from("video");
            for el in array(d, "elements")? {
                fields(el, "type id start end parameters fit")?;
                if el.get("fit").is_some() {
                    ffskill::state::note(NO_FIT);
                }
                let id = text(el, "id")?.to_string();
                let mut params = el.get("parameters").cloned().unwrap_or(json!({}));
                let o = params.as_object_mut().ok_or("expected parameters")?;
                for k in ["start", "end"] {
                    if let Some(v) = el.get(k)
                        && (!v.is_number() || o.insert(k.into(), v.clone()).is_some())
                    {
                        return Err(format!("invalid {k}"));
                    }
                }
                let kind = text(el, "type")?;
                if kind != "shape" && !media::contains(&format!("{domain}/{kind}")) {
                    return Err(format!("unsupported element {kind}"));
                }
                for key in ["image", "video", "font_file"] {
                    if params.get(key).is_some() {
                        checked(text(&params, key)?, false)?;
                    }
                }
                plan.steps.push(Step {
                    id: id.clone(),
                    kind: kind.into(),
                    refs: vec![last],
                    params,
                });
                last = id;
            }
            plan.targets.push(Target {
                id: "video".into(),
                from: last,
                path: checked(text(&d["output"], "path")?, true)?,
            });
            return Ok(plan);
        }
        fields(
            d,
            if domain == "video-editing" {
                "schema project timing"
            } else {
                "schema project"
            },
        )?;
        let p = &d["project"];
        let video = domain == "video-editing";
        let audio = domain == "audio-production";
        if video {
            fields(p, "id sources operations outputs")?;
            if p.get("id").is_some() {
                text(p, "id")?;
            }
            for s in array(p, "sources")? {
                fields(s, "id path kind")?;
                let image = match s.get("kind").and_then(Value::as_str) {
                    Some("image") => true,
                    Some("video") => false,
                    None if s.get("kind").is_none() => false,
                    _ => return Err("unknown source kind".into()),
                };
                let path = text(s, "path")?;
                if image
                    && !matches!(
                        os::ext_of(path).to_lowercase().as_str(),
                        ".png" | ".jpg" | ".jpeg"
                    )
                {
                    return Err(format!("unsupported still: {path}"));
                }
                plan.source(text(s, "id")?.into(), path, image)?;
            }
        } else if audio {
            fields(p, "project_id sources tracks operations outputs")?;
            text(p, "project_id")?;
            let mut paths = HashMap::new();
            for s in array(p, "sources")? {
                fields(s, "source_id path")?;
                let id = text(s, "source_id")?;
                if paths.insert(id, text(s, "path")?).is_some() {
                    return Err(format!("duplicate audio source {id}"));
                }
            }
            for t in array(p, "tracks")? {
                fields(t, "track_id source_id range gain_db label")?;
                let id = text(t, "track_id")?;
                let src = text(t, "source_id")?;
                let input = paths
                    .get(src)
                    .ok_or_else(|| format!("missing source {src}"))?;
                // Private refs cannot be supplied as user track names.
                let base = format!("track:{id}");
                let mut last = format!("raw:{id}");
                plan.source(last.clone(), input, false)?;
                if let Some(range) = t.get("range") {
                    fields(range, "start end")?;
                    let key = format!("range:{id}");
                    plan.steps.push(Step {
                        id: key.clone(),
                        kind: "TRIM".into(),
                        refs: vec![last],
                        params: range.clone(),
                    });
                    last = key;
                }
                if let Some(gain) = t.get("gain_db")
                    && gain.as_f64() != Some(0.)
                {
                    plan.steps.push(Step {
                        id: base,
                        kind: "GAIN".into(),
                        refs: vec![last],
                        params: json!({"gain_db":gain}),
                    });
                } else {
                    plan.steps.push(Step {
                        id: base,
                        kind: "TRACK".into(),
                        refs: vec![last],
                        params: json!({}),
                    });
                }
            }
        } else {
            fields(p, "project_id source operations outputs")?;
            text(p, "project_id")?;
            fields(&p["source"], "source_id path")?;
            text(&p["source"], "source_id")?;
            plan.source("source".into(), text(&p["source"], "path")?, false)?;
        }
        for op in array(p, "operations")? {
            let kind = text(op, "type")?;
            let (id, mut inputs, params) = if video {
                let many = kind == "CONCAT";
                fields(
                    op,
                    if many {
                        "id type inputs params"
                    } else {
                        "id type input params"
                    },
                )?;
                let input = if many {
                    refs(op, "inputs")?
                } else {
                    vec![text(op, "input")?.into()]
                };
                (text(op, "id")?.to_string(), input, op.get("params"))
            } else {
                fields(
                    op,
                    if audio {
                        "op_id type inputs parameters"
                    } else {
                        "op_id type input parameters"
                    },
                )?;
                let input = if audio {
                    refs(op, "inputs")?
                } else {
                    vec![text(op, "input")?.into()]
                };
                if audio
                    && input
                        .iter()
                        .any(|s| !s.starts_with("op:") && !s.starts_with("track:"))
                {
                    return Err("expected track: or op:".into());
                }
                (
                    format!("op:{}", text(op, "op_id")?),
                    input,
                    op.get("parameters"),
                )
            };
            let mut params = params.cloned().unwrap_or(json!({}));
            if !params.is_object() {
                return Err("expected parameters object".into());
            }
            if video {
                if kind == "OVERLAY" {
                    inputs.push(text(&params, "image")?.into());
                    params.as_object_mut().unwrap().remove("image");
                }
                for (index, key) in inputs.iter().enumerate() {
                    if (kind == "IMAGE_INSERT" || kind == "OVERLAY" && index == 1)
                        != plan.images.contains(key)
                    {
                        return Err(format!("{id}: wrong input kind for {key}"));
                    }
                }
            }
            if !PROJECTS[name].iter().any(|k| k == kind) && !additional(name).contains(&kind) {
                return Err(format!("{id}: unsupported operation {kind}"));
            }
            if kind == "CONCAT" && !(2..=100).contains(&inputs.len()) {
                return Err(format!("{id}: CONCAT requires 2..100 inputs"));
            }
            if inputs.len() != 1
                && !matches!(
                    kind,
                    "CONCAT"
                        | "OVERLAY"
                        | "MIX"
                        | "MIX_TRACKS"
                        | "MIX_AT"
                        | "AUTOMIX"
                        | "STEMS"
                        | "MATCH_REFERENCE"
                )
            {
                return Err(format!("{id} needs one input"));
            }
            let step = Step {
                id,
                kind: kind.into(),
                refs: inputs,
                params,
            };
            if audio {
                groups::expand(step, &mut plan.steps)?;
            } else {
                plan.steps.push(step);
            }
        }
        if audio {
            for set in plan.steps.iter().filter(|s| s.kind == "TRACK_SET") {
                if plan.steps.iter().any(|s| s.refs.contains(&set.id)) {
                    return Err("a track set cannot be an operation input".into());
                }
            }
        }
        for o in array(p, "outputs")? {
            fields(
                o,
                if video {
                    "id operation path"
                } else {
                    "output_id operation path format"
                },
            )?;
            let from = text(o, "operation")?.to_string();
            if !video && !from.starts_with("op:") {
                return Err(format!("invalid output producer {from}"));
            }
            let id = text(o, if video { "id" } else { "output_id" })?.to_string();
            let path = checked(output(o)?, true)?;
            let ext = os::ext_of(&path).to_lowercase();
            let producer = plan
                .steps
                .iter()
                .find(|s| s.id == from)
                .ok_or_else(|| format!("unknown producer {from}"))?;
            if producer.kind == "STEM" && !matches!(ext.as_str(), ".wav" | ".flac") {
                return Err("stems need a lossless format".into());
            }
            if if audio && producer.kind == "TRACK_SET" {
                !matches!(ext.as_str(), ".mkv" | ".mp4")
            } else if audio {
                !matches!(ext.as_str(), ".wav" | ".mp3" | ".m4a" | ".flac")
            } else {
                !matches!(ext.as_str(), ".mov" | ".mp4" | ".mkv")
            } {
                return Err(format!("unsupported output format {ext}"));
            }
            plan.targets.push(Target { id, from, path });
        }
        Ok(plan)
    }
    fn order(&self) -> Result<Vec<usize>, String> {
        let mut known: BTreeSet<_> = self.sources.keys().cloned().collect();
        let mut ids = BTreeSet::new();
        for s in &self.steps {
            if !ids.insert(&s.id) || known.contains(&s.id) {
                return Err(format!("duplicate operation {}", s.id));
            }
            for k in &s.refs {
                if !self.sources.contains_key(k) && !self.steps.iter().any(|x| x.id == *k) {
                    return Err(format!("{}: missing input {k}", s.id));
                }
            }
        }
        let mut outputs = BTreeSet::new();
        let mut files = BTreeSet::new();
        for t in &self.targets {
            if !ids.contains(&t.from) {
                return Err(format!("unknown output operation {}", t.from));
            }
            if !outputs.insert(&t.id) || !files.insert(os::normcase(&os::realpath(&t.path))) {
                return Err(format!("duplicate output {}", t.id));
            }
        }
        let mut order = vec![];
        while order.len() < self.steps.len() {
            let old = order.len();
            for (i, s) in self.steps.iter().enumerate() {
                if !known.contains(&s.id) && s.refs.iter().all(|r| known.contains(r)) {
                    known.insert(s.id.clone());
                    order.push(i)
                }
            }
            if old == order.len() {
                return Err("cycle in operation graph".into());
            }
        }
        let mut used: BTreeSet<_> = self.targets.iter().map(|t| t.from.clone()).collect();
        for &i in order.iter().rev() {
            let s = &self.steps[i];
            if used.contains(&s.id) {
                used.extend(s.refs.iter().cloned());
            } else if (s.id.starts_with("op:") || self.domain != "audio-production")
                && !matches!(s.kind.as_str(), "TRACK_SET" | "LANGUAGE")
            {
                return Err(format!("unreachable operation {}", s.id));
            }
        }
        order.retain(|&i| used.contains(&self.steps[i].id));
        Ok(order)
    }
    fn render(&self, timing: Option<&Value>) -> Answer {
        let order = self.order()?;
        let mut clips = BTreeMap::new();
        if let Some(data) = timing {
            timeline::validate(data, &self.sources)?;
        }
        if self.domain == "video-editing" {
            for (id, path) in &self.sources {
                clips.insert(
                    id.clone(),
                    timeline::Clip::load(id, path, self.images.contains(id))?,
                );
            }
        }
        let stage = media::Stage::new(&self.targets[0].path)?;
        let mut paths = self.sources.clone();
        let mut records = vec![];
        let mut probes: BTreeMap<String, Value> = BTreeMap::new();
        let mut lost: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for i in order {
            let s = &self.steps[i];
            let inputs: Vec<_> = s.refs.iter().map(|r| paths[r].clone()).collect();
            if s.kind == "TRACK" {
                paths.insert(s.id.clone(), inputs[0].clone());
                continue;
            }
            let audio = self.domain == "audio-production";
            let exts: BTreeSet<_> = self
                .targets
                .iter()
                .filter(|t| t.from == s.id)
                .map(|t| os::ext_of(&t.path).to_lowercase())
                .collect();
            if (!audio || s.kind == "TRACK_SET") && exts.len() > 1 {
                return Err(format!("{}: conflicting output formats", s.id));
            }
            let ext = if audio && s.kind != "TRACK_SET" {
                ffskill::decision::BETWEEN_STEPS
            } else {
                exts.first().map(String::as_str).unwrap_or(".mp4")
            };
            let dst = stage.file(&format!("op{i}{ext}"));
            let mut p = s.params.clone();
            let k = &s.kind;
            let mut result = match self.domain.as_str() {
                "video-editing" => video_fx::render(k, &inputs, &dst, &mut p),
                "audio-production" => sound::render(k, &inputs, &dst, &mut p),
                "color-grading" => grade(k, &inputs[0], &dst, &mut p),
                "motion-graphics" if k == "shape" => rectangle(&inputs[0], &dst, p),
                _ => one_step(&self.domain, k, &inputs[0], &dst, p),
            }
            .map_err(|e| format!("{} ({k}): {e}", s.id))?;
            if k == "VERSION" {
                result["measurements"] = groups::measure(&dst, &s.params)?;
            }
            let probe = if result["probe"].is_object() {
                result["probe"].clone()
            } else {
                media::tool("probe", std::slice::from_ref(&dst))?
            };
            let duration = probe["duration"]
                .as_f64()
                .filter(|v| *v > 0.)
                .ok_or_else(|| format!("{}: unmeasured duration", s.id))?;
            let stream = if audio { "audio" } else { "video" };
            if probe["stream_counts"][stream].as_u64().unwrap_or(0) == 0 {
                return Err(format!("{}: missing {stream}", s.id));
            }
            let mut dropped = vec![];
            if !audio {
                for key in &s.refs {
                    if !probes.contains_key(key) {
                        let found = media::tool("probe", std::slice::from_ref(&paths[key]))?;
                        probes.insert(key.clone(), found);
                    }
                }
                let most = |f: &dyn Fn(&Value) -> usize| {
                    s.refs.iter().map(|r| f(&probes[r])).max().unwrap_or(0)
                };
                let list =
                    |key: &'static str| move |p: &Value| p[key].as_array().map_or(0, Vec::len);
                for (item, key) in [
                    ("subtitles", "subtitle_streams"),
                    ("chapters", "chapters"),
                    ("sound tracks", "audio_streams"),
                ] {
                    // clips one after the other: the chapters of each belong in it
                    let all = || s.refs.iter().map(|r| list(key)(&probes[r])).sum();
                    let left = list(key)(&probe);
                    if match (key, k.as_str()) {
                        ("chapters", "CONCAT") => left < all(),
                        ("chapters", _) => left == 0 && most(&list(key)) > 0,
                        _ => left < most(&list(key)),
                    } {
                        dropped.push(json!({"item":item,"reason":"not_carried"}));
                    }
                }
                let mut told: Vec<String> = vec![];
                for note in s.refs.iter().filter_map(|r| lost.get(r)).flatten() {
                    if !told.contains(note) {
                        told.push(note.clone());
                    }
                }
                told.extend(dropped.iter().map(|d| {
                    let what = d["item"].as_str().unwrap_or("");
                    format!("{} ({k}) leaves out {what} of its input", s.id)
                }));
                lost.insert(s.id.clone(), told);
            }
            if self.domain == "video-editing" {
                let src: Vec<_> = s.refs.iter().map(|key| &clips[key]).collect();
                let clip = timeline::Clip::apply(k, &src, &inputs, &s.params, &result, &probe)?;
                clips.insert(s.id.clone(), clip);
            }
            let mut record = json!({"operation":s.id,"kind":k,"inputs":s.refs,"duration":duration,"stream_counts":probe["stream_counts"],"measurements":result.get("measurements")});
            if !dropped.is_empty() {
                record["source_carry"] = json!({"dropped":dropped});
            }
            records.push(record);
            probes.insert(s.id.clone(), probe);
            paths.insert(s.id.clone(), dst);
        }
        // Check every output, including late exports, before publishing any file.
        let mut prepared = vec![];
        let mut outputs = vec![];
        for t in &self.targets {
            let dir = media::Stage::new(&t.path)?;
            let ext = os::ext_of(&t.path);
            let tmp = dir.file(&format!("ready{ext}"));
            let src = &paths[&t.from];
            let mut info = probes[&t.from].clone();
            let mut notes = lost.get(&t.from).cloned().unwrap_or_default();
            let step = self.steps.iter().find(|s| s.id == t.from).unwrap();
            if self.domain == "audio-production" && step.kind != "TRACK_SET" {
                let peak = sound::peak(src).map_err(|e| format!("{}: {e}", t.path))?;
                // One step of sixteen bits above full scale is rounding.
                if peak > 1. + 1. / 32768. {
                    notes.push(format!(
                        "the sound goes {:.1} dB over full scale and is cut off there: lower the levels, or finish with NORMALIZE or a limiter",
                        20. * peak.log10()
                    ));
                }
                // Sixteen bits first, whatever the container, so every format gets the same samples.
                let pcm = dir.file("pcm.wav");
                media::tool("audio", &[src.clone(), "-o".into(), pcm.clone()])?;
                if ext.eq_ignore_ascii_case(".wav") {
                    files::share(&pcm, &tmp).map_err(|e| format!("{}: {e}", t.path))?;
                } else {
                    media::tool("audio", &[pcm, "-o".into(), tmp.clone()])?;
                }
                info = media::tool("probe", std::slice::from_ref(&tmp))?;
                if info["stream_counts"]["audio"] != 1
                    || info["duration"].as_f64().is_none_or(|n| n <= 0.)
                {
                    return Err("audio export not verified".into());
                }
            } else {
                files::share(src, &tmp).map_err(|e| format!("{}: {e}", t.path))?;
            }
            info["file"] = json!(t.path);
            let mut item = json!({"id":t.id,"operation":t.from,"path":t.path,"probe":info});
            if !notes.is_empty() {
                item["notes"] = json!(notes);
            }
            if step.kind == "MATCH_REFERENCE" {
                let goal = records
                    .iter()
                    .find(|x| x["operation"] == step.id)
                    .ok_or("missing match measurement")?["measurements"]["target_lufs"]
                    .clone();
                let mut params = step.params.clone();
                params["target_lufs"] = goal;
                item["measured"] = groups::measure(&tmp, &params)?;
            }
            if step.kind == "VERSION" {
                item["measured"] = groups::measure(&tmp, &step.params)?;
            }
            if let Some(c) = clips.get(&t.from) {
                item["timeline"] = c.json();
                if let Some(data) = timing {
                    item["timing"] = c.project(data, &item["probe"])?;
                }
            }
            outputs.push(item);
            prepared.push((dir, tmp, &t.path));
        }
        for (_, tmp, path) in &prepared {
            files::put_new(tmp, path).map_err(|e| format!("cannot publish {path}: {e}"))?;
        }
        Ok(json!({"route":format!("{}/run",self.domain),"operations":records,"outputs":outputs}))
    }
}
fn grade(k: &str, src: &str, dst: &str, p: &mut Value) -> Answer {
    match k {
        "MATCH_CAMERA" => return camera::run(src, dst, p),
        "OCIO_TRANSFORM" => return ocio::run(src, dst, p),
        _ => (),
    }
    if k == "HDR_TO_SDR"
        && let Some(peak) = p.as_object_mut().unwrap().remove("peak_nits")
    {
        if p.get("peak").is_some() {
            return Err("conflicting peak".into());
        }
        p["peak"] = peak;
    }
    if k == "LEGALIZE" {
        p.as_object_mut()
            .unwrap()
            .entry("profile")
            .or_insert(json!("bt709"));
    }
    if p.get("lut_path").is_some() {
        checked(text(p, "lut_path")?, false)?;
    }
    one_step("color-grading", k, src, dst, p.clone())
}
pub(super) fn run(name: &str, d: &Value) -> Answer {
    Plan::load(name, d)?.render(d.get("timing"))
}

/// A solid plate is visible only during the requested overlay window. Its
/// source must cover the window from frame zero through the absolute end.
fn rectangle(src: &str, dst: &str, mut params: Value) -> Answer {
    fields(
        &params,
        "start end width height color position margin opacity",
    )?;
    let mut args = vec![];
    let stage = media::Stage::new(dst)?;
    let clip = stage.file("plate.mp4");
    let start = params["start"].as_f64().ok_or("shape requires start")?;
    let end = params["end"].as_f64().ok_or("shape requires end")?;
    if start < 0. || end <= start || end > 86400. {
        return Err("invalid shape window".into());
    }
    for k in ["width", "height"] {
        let n = params[k]
            .as_u64()
            .filter(|n| (2..=7680).contains(n) && n % 2 == 0)
            .ok_or("invalid rectangle size")?;
        args.push(format!("--{k}={n}"));
    }
    let color = text(&params, "color")?;
    let color = if color.len() == 6 && color.bytes().all(|c| c.is_ascii_hexdigit()) {
        format!("0x{color}")
    } else if color.bytes().all(|c| c.is_ascii_alphabetic())
        && !color.eq_ignore_ascii_case("random")
    {
        color.to_lowercase()
    } else {
        return Err("expected opaque RRGGBB or a color name".into());
    };
    args.extend([
        format!("--color={color}"),
        format!("--duration={end:.3}"),
        "-o".into(),
        clip.clone(),
    ]);
    media::tool("background", &args)?;
    let probe = media::tool("probe", std::slice::from_ref(&clip))?;
    if probe["video"]["width"] != params["width"]
        || probe["video"]["height"] != params["height"]
        || probe["duration"]
            .as_f64()
            .is_none_or(|s| s + 1. / 30. < end)
    {
        return Err("generated plate does not cover requested geometry or time".into());
    }
    let opts = params.as_object_mut().unwrap();
    for k in ["width", "height", "color"] {
        opts.remove(k);
    }
    opts.entry("position").or_insert(json!("center"));
    opts.entry("margin").or_insert(json!(24));
    opts.insert("video".into(), json!(clip));
    one_step("motion-graphics", "video_overlay", src, dst, params)
}

fn sha(bytes: &[u8]) -> String {
    let mut sha = ffskill::sha256::Sha256::default();
    sha.update(bytes);
    sha.hex()
}
fn apply_cube(
    src: &str,
    dst: &str,
    stage: &media::Stage,
    cube: &str,
    target: Option<&str>,
) -> Answer {
    let file = stage.file("transform.cube");
    files::own(&file, cube.as_bytes()).map_err(|e| e.to_string())?;
    if std::fs::read(&file).map_err(|e| e.to_string())? != cube.as_bytes() {
        return Err("LUT readback mismatch".into());
    }
    let mut args = json!({"lut_path":file});
    if let Some(tags) = target {
        args["lut_target"] = json!(tags);
    }
    one_step("color-grading", "LUT_APPLY", src, dst, args)
}
