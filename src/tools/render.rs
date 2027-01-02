//! render: a port of ffmpeg-skill's render.py. A project.json describing the whole edit, rendered
//! in one command: clips (cut, speed) -> audiogram -> join -> silence -> fit -> captions ->
//! graphics -> overlays -> audio -> loudness -> export -> chapters -> check, each stage the ported
//! tool beside this one run as a child with the arguments render.py gives it; or, for one uncut
//! clip before a platform export, the one-pass render, whose stages only plan their filters and
//! whose export encodes once (stage.rs, `render_path`). Also --init, --template (a pack of them),
//! --write-project, --export-timeline (timeline.rs), --cache/--from (stagecache.rs),
//! --compare-project (projectdiff.rs), --preview, --stop-after and a saved plan (planrun.rs).
//! tests/compare.py runs both versions on the same projects.
//!
//! Refused before anything is written: a project that is not UTF-8 or not JSON (NaN, half a character),
//! a frame side past nine digits, a timeline time past 128-bit fractions, and whatever a stage refuses
//! in the dry run a render makes of itself first.

use crate::analysis::{display_size, guard_sidecar, write_sidecar};
use crate::args::{Opt, Parsed, Ty, Val, apply_common, choice, common, opt, parse_optional_input};
use crate::brand::{load_brand, type_name};
use crate::clock::read_time;
use crate::decision::{X264_PRESETS, truthy};
use crate::emit::{emit as emit_document, emit_none};
use crate::fitting::{aspect_ratio, frame_size, json_repr};
use crate::os::{SEP, getcwd as cwd};
use crate::planrun;
use crate::platforms::{frame_and_safe, resolve};
use crate::probe::{Role, probe};
use crate::project::{
    Fill, check_snap_to, expand_templates, float_of, frame_from_preset, has_frame, input_files,
    is_platform_preset, load_template, preset, reaches, rebase, repr60, settled, starter,
    template_dest, template_ext, template_limits, template_names, template_project, under,
    validate,
};
use crate::projectdiff::compare_plan;
use crate::py::{
    g, path_name, path_parent, path_stem, path_str, path_suffix, path_with_suffix, repr,
};
use crate::pyjson::{os_call_error, read_json};
use crate::runner::{
    AUDIO_CODECS, AUDIO_MEDIA_EXT, absent_word, abspath, basename, child_args, dirname, ext_of,
    make_dir_in, make_temp_dir, place_output, realpath, refuse_output_is_input,
    refuse_unwritten_output, require_tool, run_quiet, run_tool, run_tool_env, same_file,
};
use crate::stage::{
    Extra, STAGE_ENV, absorb_stage, check_not_run, doc_of, dry_run_first, failed_rows,
    guidance_warns, option_args, py_text, run_check, shortened, stderr_records,
};
use crate::stagecache::{AUDIT_LOG, Cache, STAGE_ORDER, audit, owned_identity};
use crate::state::{DieOpts, die, die_hint, die_with, info, record_skip, refuse, st};
use crate::timeline;
use crate::{compact, round_to};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

const TOOL: &str = "render";
const PREVIEW_LINES: i64 = 540;
const SRT_TRIM_TOLERANCE: f64 = 0.25;
/// The stages whose x264/x265 encode is an intermediate when an encoding export follows.
const X264_STAGES: [&str; 8] = [
    "cut", "fit", "join", "silence", "caption", "graphics", "overlay", "waveform",
];

pub fn options() -> Vec<Opt> {
    let text = |name: &'static str, dest: &'static str| opt(&[name], dest, Ty::Str, "", Val::None);
    let flag =
        |name: &'static str, dest: &'static str| opt(&[name], dest, Ty::Flag, "", Val::Bool(false));
    let pick = |name: &'static str, dest: &'static str, choices: &[&'static str]| Opt {
        choices: Some(choices.to_vec()),
        ..opt(&[name], dest, Ty::Str, "", Val::None)
    };
    let mut o = vec![
        text("--init", "init"),
        text("--work", "work"),
        flag("--keep", "keep"),
        text("--cache", "cache"),
        pick("--from", "from_stage", &STAGE_ORDER),
        text("--export-timeline", "export_timeline"),
        text("--audit-log", "audit_log"),
        choice(
            &["--intermediate-preset"],
            "intermediate_preset",
            &X264_PRESETS,
            "superfast",
        ),
        text("--compare-project", "compare_project"),
        flag("--staged", "staged"),
        flag("--preview", "preview"),
        pick(
            "--stop-after",
            "stop_after",
            &STAGE_ORDER[..STAGE_ORDER.len() - 1],
        ),
        text("--template", "template"),
        flag("--list-templates", "list_templates"),
        text("--cues", "cues"),
        text("--srt", "srt"),
        text("--logo", "logo"),
        text("--title", "title"),
        text("--brand", "brand"),
        text("--chapters", "chapters"),
        text("--image", "image"),
        pick("--fit", "fit", &["crop", "pad", "blur"]),
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        text("--write-project", "write_project"),
    ];
    o.extend(
        common(0)
            .into_iter()
            .filter(|x| x.dest != "codec" && x.dest != "quality"),
    );
    o
}

/// The value of a text option, None when it was not given or is empty.
fn val(a: &Parsed, dest: &str) -> Option<String> {
    a.str(dest).filter(|s| !s.is_empty())
}

/// refuse_output_is_input() with the audit record render.py's --audit-log keeps of it.
fn guard_inputs(output: &str, inputs: &[String]) {
    if AUDIT_LOG.get().is_some()
        && let Some(inp) = inputs
            .iter()
            .find(|i| !i.is_empty() && same_file(i, output))
    {
        audit(
            "output_is_input_refused",
            json!({"output": output, "input": inp, "resolved": realpath(output)}),
            None,
            None,
        );
    }
    refuse_output_is_input(output, inputs, "the result would replace the source");
}

fn guard_side(path: &str, inputs: &[String], siblings: &[&str]) {
    if AUDIT_LOG.get().is_some() && !siblings.iter().any(|s| same_file(s, path)) {
        crate::runner::check_output_path(&[path.to_string()]);
        guard_inputs(
            path,
            &inputs
                .iter()
                .filter(|i| !i.is_empty())
                .cloned()
                .collect::<Vec<_>>(),
        );
    }
    let inputs: Vec<&str> = inputs.iter().map(String::as_str).collect();
    guard_sidecar(path, &inputs, siblings);
}

// ---- running the stages ------------------------------------------------------------------------

/// What one render remembers between its stages.
#[derive(Default)]
struct Run {
    cache: Cache,
    /// the x264 preset of the stages a later one re-encodes, whether one received it, and whether
    /// only the clip cuts take it (no encoding export follows, a join does)
    preset: Option<String>,
    preset_applied: bool,
    preset_clips_only: bool,
    /// the document the most recent stage printed
    last: Value,
    /// the project's one picture/sound source, and what each stage said of the start timecode
    source: Option<String>,
    /// every clip with a picture of its own: a mix of them says whose subtitles it lost
    clips: Vec<String>,
    timecode: Vec<&'static str>,
    work: Option<String>,
    delivery: Option<String>,
    /// files this run delivered (the bool: beside the output, not the output)
    delivered: Vec<(String, bool)>,
    /// what was at a destination outside the work directory before a child wrote it
    watched: Option<(String, Option<Value>)>,
    /// the stage files an earlier render left in an explicit --work: {real path: identity}
    own_dir: String,
    own_manifest: Option<String>,
    own_files: Map<String, Value>,
}

/// What a stage's document says about the start timecode: "kept", "dropped", or "" (compared none).
fn timecode_verdict(doc: &Value) -> &'static str {
    let has = |k: &str| {
        doc["source_carry"][k]
            .as_array()
            .is_some_and(|l| l.iter().any(|x| x == "timecode" || x["item"] == "timecode"))
    };
    if has("dropped") {
        "dropped"
    } else if has("kept") {
        "kept"
    } else {
        ""
    }
}

impl Run {
    fn preset_used(&self) -> Value {
        json!(self.preset.as_ref().filter(|_| self.preset_applied))
    }

    fn in_work(&self, path: &str) -> bool {
        self.work
            .as_ref()
            .is_some_and(|w| realpath(path).starts_with(&format!("{}{SEP}", realpath(w))))
    }

    /// emit(), with source_carry measured against the project's one source.
    fn emit(&self, output: &str, mut extra: Extra) {
        if self.source.is_none() && !st().dry_run {
            let read: Vec<&String> = self
                .clips
                .iter()
                .filter(|p| Path::new(p).is_file())
                .collect();
            for p in &read {
                probe(p, Role::Output);
            }
            extra.push(("picture_from".into(), json!(read)));
        }
        if let Some(src) = &self.source
            && !st().dry_run
            && Path::new(src).is_file()
            && Path::new(output).is_file()
            && realpath(src) != realpath(output)
        {
            {
                let mut s = st();
                s.first_input = None;
                s.video_inputs.clear();
                s.audio_inputs.clear();
            }
            probe(src, Role::Input);
            let said = |w: &str| self.timecode.contains(&w);
            let expected = if said("dropped") {
                Some(String::new())
            } else if said("kept") && !said("unknown") {
                let tc = &probe(output, Role::Output)["timecode"]["value"];
                Some(tc.as_str().unwrap_or("").to_string())
            } else {
                None
            };
            st().expected_timecode = expected;
        }
        emit_document(output, extra);
    }

    // -- an explicit --work's own stage files (A98)

    fn own_stage_files(&mut self, work: &str, load: bool) {
        self.own_dir = realpath(work);
        self.own_manifest = load.then(|| under(work, ".ffskill-render-stages.json"));
        if let Some(m) = &self.own_manifest
            && let Ok(Value::Object(o)) =
                serde_json::from_slice::<Value>(&std::fs::read(m).unwrap_or_default())
            && let Some(Value::Object(files)) = o.get("files")
        {
            self.own_files = files
                .iter()
                .filter(|(_, v)| v.is_object())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
        }
    }

    /// The real path of a stage file directly in the --work directory.
    fn own_path(&self, dest: &str) -> Option<String> {
        self.own_manifest.as_ref()?;
        if !Path::new(dest).is_file() {
            return None;
        }
        Some(realpath(dest)).filter(|r| dirname(r) == self.own_dir)
    }

    fn earlier_own(&self, dest: &str) -> bool {
        self.own_path(dest).is_some_and(|real| {
            self.own_files
                .get(&real)
                .is_some_and(|e| owned_identity(&real).as_ref() == Some(e))
        })
    }

    fn record_own(&mut self, dest: &str) {
        if st().dry_run {
            return;
        }
        if let Some(real) = self.own_path(dest)
            && let Some(id) = owned_identity(&real)
        {
            self.own_files.insert(real, id);
            let doc = json!({"files": self.own_files});
            let _ = crate::files::whole_text(
                self.own_manifest.as_ref().unwrap(),
                &crate::indented(&doc, 1),
            );
        }
    }

    // -- what is on disk when a stage is stopped (#415)

    fn kept(&self) -> Vec<(String, bool)> {
        let mut kept: Vec<(String, bool)> = self
            .delivered
            .iter()
            .filter(|(p, _)| Path::new(p).is_file())
            .cloned()
            .collect();
        if let Some((p, before)) = &self.watched {
            let now = owned_identity(p);
            if now.is_some() && now != *before && !kept.iter().any(|k| k.0 == *p) {
                kept.push((p.clone(), false));
            }
        }
        kept
    }

    fn kept_clause(&self) -> String {
        let kept: Vec<String> = self.kept().into_iter().map(|k| k.0).collect();
        if kept.is_empty() {
            return "nothing was written".into();
        }
        format!(
            "{} had already been written by this run and {} kept, without the step that was stopped (pass --overwrite to make it again)",
            kept.join(", "),
            if kept.len() == 1 { "is" } else { "are" }
        )
    }

    fn kept_output(&self) -> Option<String> {
        let kept = self.kept();
        kept.iter()
            .rev()
            .find(|k| !k.1)
            .or(kept.last())
            .map(|k| k.0.clone())
    }

    fn refuse_uncached(&self, stage: &str) {
        let at = |s: &str| STAGE_ORDER.iter().position(|x| *x == s);
        if let Some(target) = &self.cache.from
            && let (Some(a), Some(b)) = (at(stage), at(target))
            && a < b
        {
            die(format!(
                "--from {target}: the {stage} stage is not in {} for this project and these inputs, so there is nothing to start from. Render once without --from to fill the cache (note that a different ffmpeg build or skill version never reuses one).",
                self.cache.dir.as_deref().unwrap_or("")
            ));
        }
    }

    /// sh(): run a sibling tool as `stage`, or serve it from the cache; the path it wrote.
    fn sh(&mut self, name: &str, argv: Vec<String>, stage: Option<&str>) -> String {
        self.sh_env(name, argv, stage, &[])
    }

    fn sh_env(
        &mut self,
        name: &str,
        mut argv: Vec<String>,
        stage: Option<&str>,
        env: &[(&str, String)],
    ) -> String {
        let script = name;
        if let Some(p) = &self.preset
            && X264_STAGES.contains(&name)
            && (!self.preset_clips_only || stage == Some("clips"))
            && !argv.iter().any(|a| a == "--preset")
        {
            argv.extend(["--preset".into(), p.clone()]);
            if !self.preset_applied {
                info(&format!(
                    "intermediate stages: preset {p} (the {} re-encodes them; --intermediate-preset medium for the stages' own default)",
                    if self.preset_clips_only {
                        "join"
                    } else {
                        "export"
                    }
                ));
            }
            self.preset_applied = true;
        }
        let dest = argv[..argv.len() - 1]
            .iter()
            .position(|a| a == "-o")
            .map(|i| argv[i + 1].clone());
        let mut keyed = None;
        if let Some(stage) = stage
            && self.cache.dir.is_some()
        {
            if let Some(dest) = &dest {
                let there = |a: &String| Path::new(a).exists();
                let inputs: Vec<String> = argv
                    .iter()
                    .filter(|a| there(a) && *a != dest)
                    .cloned()
                    .collect();
                let key_args: Vec<String> = argv
                    .iter()
                    .map(|a| if a == dest { "<out>".into() } else { a.clone() })
                    .collect();
                let files: Vec<String> = key_args.iter().filter(|a| there(a)).cloned().collect();
                let key = self
                    .cache
                    .key(stage, script, &key_args, &inputs, dest, &files);
                self.last = json!({});
                let owned = self.earlier_own(dest);
                if let Some(meta) = self.cache.lookup(stage, &key, dest, owned) {
                    if !st().dry_run {
                        self.replay(name, stage, &meta["result"]);
                    }
                    self.cache.hits.push(stage.into());
                    info(&format!("→ {script} {stage}: served from --cache"));
                    self.last["cached"] = json!(true);
                    if !st().dry_run {
                        crate::bounds::remember(dest);
                        self.record_own(dest);
                    }
                    return dest.clone();
                }
                self.cache.misses.push(stage.into());
                self.refuse_uncached(stage);
                keyed = Some((key, key_args, inputs, files));
            } else {
                self.cache.misses.push(stage.into());
                self.cache.miss(stage, "no_output_path", vec![]);
            }
        }
        let started = Instant::now();
        let mut cmd = argv.clone();
        if let Some(d) = &dest
            && !st().overwrite
            && self.earlier_own(d)
        {
            cmd.push("--overwrite".into());
            info(&format!(
                "    {} is an earlier render's own stage file in {}, unchanged since: replaced",
                basename(d),
                self.own_dir
            ));
        }
        cmd.extend(child_args());
        info(&format!("→ {script} {}", cmd.join(" ")));
        cmd.push("--json".into());
        let is_delivery = |d: &String| {
            self.delivery
                .as_ref()
                .is_some_and(|x| realpath(x) == realpath(d))
        };
        let outside = dest
            .as_ref()
            .is_some_and(|d| !self.in_work(d) || is_delivery(d));
        if outside && !st().dry_run {
            let d = dest.clone().unwrap();
            let before = owned_identity(&d);
            st().watched = Some((d.clone(), before.clone()));
            self.watched = Some((d, before));
        }
        let (code, stdout, stderr) = run_tool_env(name, &cmd, env);
        for (is_command, line) in stderr_records(&stderr) {
            if is_command {
                st().commands.push(line);
            } else if !line.trim().is_empty() {
                info(&format!("    {line}"));
            }
        }
        let doc = doc_of(&stdout);
        if code != 0 {
            self.stage_failed(name, script, &doc, &stderr);
        }
        self.last = if doc.is_object() {
            doc.clone()
        } else {
            json!({})
        };
        self.timecode.push(timecode_verdict(&doc));
        absorb_stage(name, &doc);
        let out = doc["output"].as_str().unwrap_or("").to_string();
        if !st().dry_run {
            for p in [Some(&out), dest.as_ref()].into_iter().flatten() {
                if Path::new(p).is_file() {
                    crate::bounds::remember(p);
                }
            }
            if let Some(d) = &dest {
                self.record_own(d);
            }
        }
        self.watched = None;
        st().watched = None;
        if let (Some((key, key_args, inputs, files)), Some(dest), Some(stage)) =
            (keyed, &dest, stage)
            && !st().dry_run
        {
            // the key was made before the child ran: an input edited while it ran made an artifact
            // the key does not describe
            let now = self
                .cache
                .key(stage, script, &key_args, &inputs, dest, &files);
            if now != key {
                record_skip(
                    &format!(
                        "cache: the {stage} stage's inputs changed while it ran, so its artifact is not stored (the next run makes it again)"
                    ),
                    "cache_inputs_changed",
                    vec![("stage", json!(stage))],
                );
            } else {
                let made = if out.is_empty() { dest } else { &out };
                self.cache
                    .store(stage, &key, made, started.elapsed().as_secs_f64(), &doc);
            }
        }
        out
    }

    /// A cache hit's recorded result, as if the stage had run.
    fn replay(&mut self, name: &str, stage: &str, result: &Value) {
        let Value::Object(o) = result else {
            self.timecode.push("unknown");
            record_skip(
                &format!(
                    "cache: the {stage} entry predates recorded results, so what that stage verified is not known; rerun without --cache to see it"
                ),
                "cache_result_unrecorded",
                vec![("stage", json!(stage))],
            );
            return;
        };
        self.timecode.push(if o.contains_key("source_carry") {
            timecode_verdict(result)
        } else {
            "unknown"
        });
        for k in ["picture", "crop", "placed", "timing"] {
            if result[k].is_object() {
                self.last[k] = result[k].clone();
            }
        }
        let mut doc = result.clone();
        doc["status"] = json!("completed");
        doc["dry_run"] = json!(false);
        absorb_stage(name, &doc);
    }

    /// A stage's own failure, raised again: its kind, exit code, hint, reason and details.
    fn stage_failed(&self, name: &str, script: &str, doc: &Value, stderr: &str) -> ! {
        let err = &doc["error"];
        let (reason, details) = absorb_stage(name, doc);
        let mut extra: Extra = vec![("stage".into(), json!(script))];
        if truthy(&doc["encoder"]) {
            extra.push(("encoder".into(), doc["encoder"].clone()));
        }
        let mut why = if truthy(&err["message"]) {
            py_text(&err["message"])
        } else {
            shortened(stderr.trim().lines().last().unwrap_or("?"), 300)
        };
        let kind = err["kind"]
            .as_str()
            .filter(|k| !k.is_empty())
            .unwrap_or("input")
            .to_string();
        if kind == "timeout" || kind == "interrupted" {
            if !self.kept().is_empty() {
                why = format!(
                    "{} ({})",
                    why.replace("; nothing was written", ""),
                    self.kept_clause()
                );
                extra.push(("output".into(), json!(self.kept_output())));
            } else if doc["output"]
                .as_str()
                .is_some_and(|o| Path::new(o).is_file())
            {
                extra.push(("output".into(), doc["output"].clone()));
            }
        }
        die_with(
            &kind,
            format!("{script} failed: {why}"),
            DieOpts {
                hint: err["hint"].as_str().map(str::to_string),
                code: Some(doc["exit_code"].as_i64().filter(|c| *c != 0).unwrap_or(1) as i32),
                reason,
                details,
                extra,
            },
        )
    }
}

// ---- the stages' arguments ---------------------------------------------------------------------

/// `flag value` for each key of `obj` that is not null, in this order.
fn flags(obj: &Value, table: &[(&str, &str)]) -> Vec<String> {
    table
        .iter()
        .filter(|(k, _)| !obj[*k].is_null())
        .flat_map(|(k, f)| option_args(f, &obj[*k]))
        .collect()
}

fn switches(obj: &Value, table: &[(&str, &str)]) -> Vec<String> {
    table
        .iter()
        .filter(|(k, _)| truthy(&obj[*k]))
        .map(|(_, f)| f.to_string())
        .collect()
}

const FIT_FLAGS: [(&str, &str); 8] = [
    ("duration", "--duration"),
    ("method", "--method"),
    ("aspect", "--aspect"),
    ("fit", "--fit"),
    ("width", "--width"),
    ("height", "--height"),
    ("fps", "--fps"),
    ("smooth", "--smooth"),
];

fn caption_argv(cap: &Value, rel: &dyn Fn(&Value) -> String) -> Vec<String> {
    let source = [("text", "--text"), ("srt", "--srt"), ("ass", "--ass")]
        .into_iter()
        .find(|(k, _)| truthy(&cap[*k]));
    let Some((key, flag)) = source else {
        die("captions needs text, srt or ass")
    };
    let mut argv = vec![flag.to_string(), rel(&cap[key])];
    argv.extend(flags(
        cap,
        &[
            ("font", "--font"),
            ("size", "--size"),
            ("color", "--color"),
            ("position", "--position"),
            ("margin", "--margin"),
            ("animate", "--animate"),
            ("highlight_color", "--highlight-color"),
            ("outline", "--outline"),
            ("lang", "--lang"),
            ("offset", "--offset"),
            ("max_lines", "--max-lines"),
            ("min_duration", "--min-duration"),
            ("fit_size", "--fit-size"),
            ("min_size", "--min-size"),
            ("fit_size_scope", "--fit-size-scope"),
        ],
    ));
    argv.extend(switches(
        cap,
        &[
            ("karaoke", "--karaoke"),
            ("bold", "--bold"),
            ("box", "--box"),
        ],
    ));
    argv
}

fn export_options(ex: &Value, output: &str, loudness_stage: bool) -> Vec<String> {
    let name = py_text(&ex["preset"]);
    let mut argv = vec![
        "--preset".to_string(),
        name.clone(),
        "-o".into(),
        output.to_string(),
    ];
    if truthy(&ex["fit"]) {
        argv.extend(option_args("--fit", &ex["fit"]));
    }
    argv.extend(flags(ex, &[("crf", "--crf")]));
    let platform = is_platform_preset(&name);
    let levels = match &ex["normalize"] {
        Value::Null => !loudness_stage,
        v => truthy(v),
    };
    if platform && !levels {
        argv.push("--no-normalize".into());
    }
    argv
}

fn overlay_argv(
    ov: &Value,
    i: usize,
    rel: &dyn Fn(&Value) -> String,
    brand: &[String],
    platform: &[String],
) -> Vec<String> {
    let mut argv = if truthy(&ov["logo"]) {
        vec!["--logo".to_string()]
    } else if truthy(&ov["image"]) {
        vec!["--image".into(), rel(&ov["image"])]
    } else if truthy(&ov["text"]) {
        option_args("--text", &ov["text"])
    } else if truthy(&ov["video"]) {
        vec!["--video".into(), rel(&ov["video"])]
    } else {
        die(format!("overlays[{i}] needs logo, image, text or video"))
    };
    let mut ov = ov.clone();
    if truthy(&ov["font_file"]) {
        ov["font_file"] = json!(rel(&ov["font_file"]));
    }
    argv.extend(flags(
        &ov,
        &[
            ("position", "--position"),
            ("start", "--start"),
            ("end", "--end"),
            ("fade", "--fade"),
            ("opacity", "--opacity"),
            ("scale", "--scale"),
            ("font_size", "--font-size"),
            ("font", "--font"),
            ("font_file", "--font-file"),
            ("margin", "--margin"),
            ("platform", "--platform"),
            ("chromakey", "--chromakey"),
            ("chromakey_similarity", "--chromakey-similarity"),
            ("chromakey_blend", "--chromakey-blend"),
        ],
    ));
    argv.extend(switches(&ov, &[("box", "--box")]));
    argv.extend(brand.iter().cloned());
    if !truthy(&ov["platform"]) {
        argv.extend(platform.iter().cloned());
    }
    argv
}

fn graphics_argv(gr: &Value, i: usize, brand: &[String], platform: &[String]) -> Vec<String> {
    if !truthy(&gr["template"]) {
        die(format!("graphics[{i}] needs a template"));
    }
    let mut argv = option_args("--template", &gr["template"]);
    argv.extend(flags(
        gr,
        &[
            ("name", "--name"),
            ("title", "--title"),
            ("subtitle", "--subtitle"),
            ("start", "--start"),
            ("end", "--end"),
            ("position", "--position"),
            ("from", "--from"),
            ("scale", "--scale"),
            ("primary", "--primary"),
            ("text_color", "--text-color"),
            ("lang", "--lang"),
            ("text", "--text"),
            ("top", "--top"),
            ("bottom", "--bottom"),
            ("duration", "--duration"),
            ("margin", "--margin"),
            ("platform", "--platform"),
        ],
    ));
    argv.extend(brand.iter().cloned());
    if !truthy(&gr["platform"]) {
        argv.extend(platform.iter().cloned());
    }
    argv
}

fn loudness_argv(ld: &Value) -> Vec<String> {
    flags(ld, &[("lufs", "--lufs"), ("tp", "--tp")])
}

/// A list of the project's, empty for a value that is not one (a falsy value is none).
fn items(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}

/// int(value) of a frame side, None for one that is falsy or not plain digits.
fn side(v: &Value) -> Option<i64> {
    if !truthy(v) {
        return None;
    }
    let t = py_text(v);
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    t.parse().ok().filter(|n| *n < 1_000_000_000)
}

// ---- the one-pass render -----------------------------------------------------------------------

/// fuse_blocker(): why this project renders stage by stage; None when it renders in one pass.
fn fuse_blocker(proj: &Value, a: &Parsed, src: &str, preset_name: &str) -> Option<String> {
    let clips = items(&proj["clips"]);
    let clip = if clips.len() == 1 {
        &clips[0]
    } else {
        &Value::Null
    };
    let meta = if clip.is_object() && Path::new(src).is_file() {
        probe(src, Role::Input)
    } else {
        json!({})
    };
    let v = &meta["video"];
    let several = |k: &str| truthy(&proj[k]);
    let layers = items(&proj["overlays"])
        .iter()
        .any(|o| !o.is_object() || truthy(&o["video"]) || truthy(&o["chromakey"]));
    let sar = &v["sample_aspect_ratio"];
    for (reason, blocked) in [
        ("staged_requested", a.flag("staged")),
        ("cache", val(a, "cache").is_some()),
        ("stop_after", val(a, "stop_after").is_some()),
        ("preview", a.flag("preview")),
        (
            "export_not_a_platform_preset",
            !is_platform_preset(preset_name),
        ),
        (
            "clips_cut_or_joined",
            !truthy(&meta) || ["in", "out", "speed"].iter().any(|k| !clip[*k].is_null()),
        ),
        ("audiogram_stage", several("audiogram")),
        ("silence_stage", several("silence")),
        ("audio_stage", several("audio")),
        ("overlays_stage", layers),
        (
            "source_variable_frame_rate",
            truthy(&v["variable_frame_rate_suspected"]),
        ),
        (
            "source_rotated_or_anamorphic",
            truthy(&v["rotation"]) || !(sar.is_null() || sar == "1:1"),
        ),
        ("source_hdr", truthy(&v["bt2020_or_hdr"])),
        (
            "source_subtitle_or_data_streams",
            crate::probe::other_streams(&meta),
        ),
        (
            "source_several_audio_tracks",
            items(&meta["audio_streams"]).len() > 1,
        ),
    ] {
        if blocked {
            return Some(reason.into());
        }
    }
    None
}

/// stage_recipe(): a stage run as it would run but stopped before ffmpeg: its document (`command`),
/// or None when it refused or failed.
fn stage_recipe(
    name: &str,
    argv: Vec<String>,
    output: &str,
    meta: Option<&Value>,
) -> Option<Value> {
    let input = argv[0].clone();
    let mut cmd = argv;
    cmd.extend(child_args());
    info(&format!(
        "→ {name} {} (planned for the one-pass render)",
        cmd.join(" ")
    ));
    cmd.push("--json".into());
    let mut spec = json!({"input": input, "output": output});
    if let Some(m) = meta {
        spec["meta"] = m.clone();
    }
    spec["recipe"] = json!(true);
    let (code, stdout, stderr) = run_tool_env(name, &cmd, &[(STAGE_ENV, compact(&spec))]);
    for (is_command, line) in stderr_records(&stderr) {
        if !is_command && !line.trim().is_empty() {
            info(&format!("    {line}"));
        }
    }
    let doc = doc_of(&stdout);
    if code != 0 || doc["status"] != "recipe" {
        return None;
    }
    absorb_stage(name, &doc);
    crate::sandbox::take(&doc["named"]);
    Some(doc)
}

fn command_of(doc: &Value) -> Vec<String> {
    items(&doc["command"]).iter().map(py_text).collect()
}

fn option<'a>(cmd: &'a [String], flag: &str) -> Option<&'a String> {
    let i = cmd[..cmd.len().saturating_sub(1)]
        .iter()
        .position(|a| a == flag)?;
    Some(&cmd[i + 1])
}

/// The stages' plans read into one: a chain of filters, and from the first graph on (a still
/// layer) named pads and extra inputs.
struct Graph {
    chains: Vec<String>,
    parts: Vec<String>,
    inputs: Vec<Vec<String>>,
    cur: String,
}

impl Graph {
    fn cut_chain(&mut self) {
        let n = self.parts.len();
        let chain = if self.chains.is_empty() {
            "null".into()
        } else {
            self.chains.join(",")
        };
        self.parts.push(format!("[{}]{chain}[g{n}]", self.cur));
        self.cur = format!("g{n}");
        self.chains.clear();
    }

    /// One more stage's planned command read in; false when it is not one over `src` and stills.
    fn take(&mut self, cmd: &[String], src: &str, n: &str) -> bool {
        if !cmd.iter().any(|a| a == "-filter_complex") {
            if cmd.iter().any(|a| a == "-af") || cmd.iter().filter(|a| *a == "-i").count() != 1 {
                return false;
            }
            self.chains
                .push(option(cmd, "-vf").cloned().unwrap_or("null".into()));
            return true;
        }
        if !self.chains.is_empty() || self.parts.is_empty() {
            self.cut_chain();
        }
        let Some((inputs, graph, out)) = graph_stage(cmd, src, n, &self.cur, self.inputs.len())
        else {
            return false;
        };
        self.inputs.extend(inputs);
        self.parts.push(graph);
        self.cur = out;
        true
    }
}

type StageGraph = (Vec<Vec<String>>, String, String);

/// _graph_stage(): (its extra inputs' arguments, its graph with the main picture read from [cur]
/// and its other inputs numbered after those already taken, its output label).
fn graph_stage(cmd: &[String], src: &str, n: &str, cur: &str, taken: usize) -> Option<StageGraph> {
    let last = cmd.len().saturating_sub(1);
    let at: Vec<usize> = (0..last).filter(|&i| cmd[i] == "-i").collect();
    let fc = option(cmd, "-filter_complex").filter(|f| !f.is_empty())?;
    let outs: Vec<&String> = (0..last)
        .filter(|&i| cmd[i] == "-map" && cmd[i + 1].starts_with('['))
        .map(|i| &cmd[i + 1])
        .collect();
    if at.is_empty()
        || outs.len() != 1
        || cmd.iter().any(|a| a == "-af")
        || abspath(&cmd[at[0] + 1]) != abspath(src)
    {
        return None;
    }
    // a looped still never ends: the stage bounds its output with -t, which goes on the still here
    let bound = option(&cmd[at[at.len() - 1] + 2..], "-t").cloned();
    let inputs = (1..at.len())
        .map(|k| {
            let mut args = cmd[at[k - 1] + 2..at[k]].to_vec();
            let looped = args.iter().any(|a| a == "-loop");
            if looped
                && !args.iter().any(|a| a == "-t")
                && let Some(b) = bound.clone().filter(|b| !b.is_empty())
            {
                args.extend(["-t".into(), b]);
            }
            args.extend(["-i".into(), cmd[at[k] + 1].clone()]);
            args
        })
        .collect();
    let mut graph = String::new();
    let mut rest = fc.as_str();
    while let Some(open) = rest.find('[') {
        let Some(len) = rest[open + 1..].find(']').filter(|l| *l > 0) else {
            // no label here: what follows the bracket is read on as it is
            graph.push_str(&rest[..=open]);
            rest = &rest[open + 1..];
            continue;
        };
        graph.push_str(&rest[..open]);
        let name = &rest[open + 1..open + 1 + len];
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let head = name.split(':').next().unwrap_or("");
        if let Some(k) = name.strip_suffix(":v").filter(|k| digits(k)) {
            if k == "0" {
                graph.push_str(&format!("[{cur}]"));
            } else {
                graph.push_str(&format!("[{}:v]", k.parse::<usize>().ok()? + taken));
            }
        } else if digits(head) {
            return None; // the stage reads a stream other than a picture
        } else {
            graph.push_str(&format!("[s{n}_{name}]"));
        }
        rest = &rest[open + len + 2..];
    }
    graph.push_str(rest);
    let label = &outs[0][1..outs[0].len() - 1];
    Some((inputs, graph, format!("s{n}_{label}")))
}

/// `scale=...:flags=X` on each scale of the chain that states none.
fn with_scale_flags(chain: &str, sws: &str) -> String {
    let mut out = String::new();
    let mut rest = chain;
    while let Some(i) = rest.find("scale=") {
        let body = i + "scale=".len();
        let end = rest[body..]
            .find([',', ';', '['])
            .map_or(rest.len(), |e| body + e);
        out.push_str(&rest[..end]);
        if !rest[body..end].contains("flags=") {
            out.push_str(&format!(":flags={sws}"));
        }
        rest = &rest[end..];
    }
    out + rest
}

/// What the one-pass render is made of, as the project gives it.
struct Fuse<'a> {
    src: &'a str,
    work: &'a str,
    mid: &'a str,
    fit: &'a Value,
    fit_argv: &'a [String],
    captions: Option<Vec<String>>,
    loudness: &'a Value,
    export: Vec<String>,
    output: &'a str,
    overlays: Vec<Vec<String>>,
    graphics: Vec<Vec<String>>,
}

impl Run {
    /// render_fused(): the caption stage's report after the one encode, or the reason, before any
    /// encode, that a stage's plan cannot be read into it.
    fn render_fused(&mut self, f: Fuse) -> Result<Value, &'static str> {
        let meta = probe(f.src, Role::Input);
        let v = &meta["video"];
        let mut planned: Option<Value> = None;
        let mut gr = Graph {
            chains: vec![],
            parts: vec![],
            inputs: vec![],
            cur: "IN".into(),
        };
        let file = |name: &str| under(f.work, &format!("{name}{}", f.mid));
        let argv = |out: &str, more: &[String]| {
            let mut a = vec![f.src.to_string(), "-o".into(), out.to_string()];
            a.extend(more.iter().cloned());
            a
        };
        if !f.fit_argv.is_empty() {
            let out = file("fit");
            let Some(doc) = stage_recipe("fit", argv(&out, f.fit_argv), &out, None) else {
                return Err("fit_not_planned");
            };
            let cmd = command_of(&doc);
            if ["-af", "-t", "-ss", "-filter_complex"]
                .iter()
                .any(|x| cmd.iter().any(|a| a == x))
                || cmd.iter().filter(|a| *a == "-i").count() != 1
            {
                return Err("fit_not_one_picture_chain");
            }
            if truthy(&f.fit["fps"]) {
                let want = float_of(&f.fit["fps"]).unwrap_or(0.0);
                if (want - v["fps"].as_f64().unwrap_or(0.0)).abs() > 1e-3 {
                    return Err("fit_changes_frame_rate");
                }
            }
            let mut chain = option(&cmd, "-vf").cloned().unwrap_or("null".into());
            if let Some(sws) = option(&cmd, "-sws_flags").filter(|s| !s.is_empty()) {
                chain = with_scale_flags(&chain, sws);
            }
            gr.chains.push(chain);
            let (sw, sh) = display_size(v);
            let sized = ["aspect", "width", "height"]
                .iter()
                .any(|k| truthy(&f.fit[*k]));
            let (w, h) = if sized {
                let ratio = Some(&f.fit["aspect"])
                    .filter(|x| truthy(x))
                    .and_then(|x| aspect_ratio(&py_text(x)));
                frame_size(ratio, side(&f.fit["width"]), side(&f.fit["height"]), sw, sh)
            } else {
                (sw, sh)
            };
            let mut p = json!({"width": w, "height": h, "sample_aspect_ratio": "1:1",
                "display_aspect": fraction_text(w, h)});
            for (key, flag) in [
                ("pix_fmt", "-pix_fmt"),
                ("color_space", "-colorspace"),
                ("color_primaries", "-color_primaries"),
                ("color_transfer", "-color_trc"),
            ] {
                if let Some(x) = option(&cmd, flag).filter(|x| !x.is_empty()) {
                    p[key] = json!(x);
                }
            }
            planned = Some(p);
        }
        let null = Value::Null;
        let plan = planned.as_ref().unwrap_or(&null);
        let mut report = Value::Null;
        if let Some(cap) = &f.captions {
            let out = file("captioned");
            let Some(doc) = stage_recipe("caption", argv(&out, cap), &out, Some(plan)) else {
                return Err("captions_not_planned");
            };
            if !gr.take(&command_of(&doc), f.src, "c") {
                return Err("captions_not_one_picture_chain");
            }
            report = doc["caption"].clone();
        }
        for (kind, name, list, reason) in [
            ("g", "graphics", &f.graphics, "graphics_stage"),
            ("o", "overlay", &f.overlays, "overlays_stage"),
        ] {
            for (i, more) in list.iter().enumerate() {
                let out = file(&format!("{name}{i:02}"));
                let doc = stage_recipe(name, argv(&out, more), &out, Some(plan));
                let read =
                    doc.is_some_and(|d| gr.take(&command_of(&d), f.src, &format!("{kind}{i}")));
                if !read {
                    return Err(reason);
                }
            }
        }
        if !gr.parts.is_empty() && !gr.chains.is_empty() {
            gr.cut_chain();
        }
        let mut af = Value::Null;
        if truthy(f.loudness) && truthy(&meta["audio"]["codec"]) {
            let out = file("loudnorm");
            let doc = stage_recipe(
                "loudness",
                argv(&out, &loudness_argv(f.loudness)),
                &out,
                None,
            );
            let cmd = doc.map(|d| command_of(&d)).unwrap_or_default();
            match option(&cmd, "-af").filter(|a| !a.is_empty()) {
                Some(a) => af = json!(a),
                None => return Err("loudness_not_planned"),
            }
        }
        let mut spec = json!({"input": f.src, "output": f.output, "meta": plan, "named": crate::sandbox::names(),
            "vf": Some(gr.chains.join(",")).filter(|c| !c.is_empty()), "af": af});
        if !gr.parts.is_empty() {
            spec["graph"] = json!(gr.parts.join(";"));
            spec["graph_out"] = json!(gr.cur);
            spec["inputs"] = json!(gr.inputs);
        }
        let mut export = vec![f.src.to_string()];
        export.extend(f.export);
        self.sh_env(
            "export",
            export,
            Some("export"),
            &[(STAGE_ENV, compact(&spec))],
        );
        let m = &self.last["loudness"];
        if truthy(f.loudness) && !af.is_null() && m.is_object() && !st().dry_run {
            // loudness.py's own check, on the delivery the export measured
            let want = |key: &str, default: f64| float_of(&f.loudness[key]).unwrap_or(default);
            let (lufs, tp) = (want("lufs", -14.0), want("tp", -1.0));
            let (got, peak) = (
                m["lufs"].as_f64().unwrap_or(f64::NAN),
                m["tp"].as_f64().unwrap_or(f64::NAN),
            );
            absorb_stage(
                "loudness",
                &json!({"status": "completed", "verification": [{
                    "step": "loudness", "property": "loudness", "stage": "loudness",
                    "provenance": "user_specified", "measured_on": "delivery",
                    "ok": (got - lufs).abs() <= 1.0 && peak <= tp + 0.1,
                    "expected": {"lufs": lufs, "tp_max": tp},
                    "measured": {"lufs": m["lufs"], "tp": m["tp"]},
                    "tolerance": {"lufs": 1.0, "tp": 0.1}}]}),
            );
        }
        Ok(report)
    }
}

/// str(Fraction(w, h)).replace("/", ":")
fn fraction_text(w: i64, h: i64) -> String {
    let (mut a, mut b) = (w, h);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let a = a.max(1);
    if h / a == 1 {
        format!("{}", w / a)
    } else {
        format!("{}:{}", w / a, h / a)
    }
}

// ---- parts of a render -------------------------------------------------------------------------

/// project_source(): the project's single picture/sound source, or None when it mixes several.
fn project_source(proj: &Value, rel: &dyn Fn(&Value) -> String) -> Option<String> {
    let mut srcs: Vec<String> = items(&proj["clips"])
        .iter()
        .filter(|c| c["src"].is_string())
        .map(|c| realpath(&rel(&c["src"])))
        .collect();
    srcs.sort();
    srcs.dedup();
    let mixes = ["music", "replace", "effects"]
        .iter()
        .any(|k| truthy(&proj["audio"][*k]))
        || items(&proj["overlays"]).iter().any(|o| truthy(&o["video"]))
        || truthy(&proj["audiogram"]);
    (srcs.len() == 1 && !mixes).then(|| srcs.remove(0))
}

fn has_sound(current: &str, proj: &Value, rel: &dyn Fn(&Value) -> String) -> bool {
    if Path::new(current).exists() && !st().dry_run {
        return truthy(&probe(current, Role::Input)["audio"]["codec"]);
    }
    if truthy(&proj["audio"]["music"]) || truthy(&proj["audio"]["replace"]) {
        return true;
    }
    items(&proj["clips"]).iter().any(|c| {
        let src = rel(&c["src"]);
        !truthy(&c["src"])
            || !Path::new(&src).exists()
            || truthy(&probe(&src, Role::Input)["audio"]["codec"])
    })
}

/// planned_clip_length(): a dry run's length of a clip before its speed stage.
fn planned_clip_length(clip: &Value, src: &str, index: usize) -> f64 {
    let (mut length, mut fps) = (None, None);
    if Path::new(src).is_file() {
        let meta = probe(src, Role::Input);
        length = meta["duration"].as_f64().filter(|d| *d != 0.0);
        fps = meta["video"]["fps"].as_f64().filter(|d| *d != 0.0);
    }
    let time = |v: &Value| read_time(&py_text(v), fps).ok();
    let bounds = (|| {
        let start = match &clip["in"] {
            Value::Null => 0.0,
            v => time(v)?,
        };
        let end = match &clip["out"] {
            Value::Null => length,
            v => Some(time(v)?),
        };
        Some((start, end))
    })();
    if let Some((start, Some(end))) = bounds
        && end - start > 0.0
    {
        return end - start;
    }
    record_skip(
        &format!(
            "[dry-run] clip {index}: its length could not be read before the cut exists, so the speed stage is planned on a stand-in 10 s; a real run measures the cut"
        ),
        "speed_length_placeholder",
        vec![
            ("stage", json!("clips")),
            ("clip", json!(index)),
            ("path", json!(src)),
            ("placeholder_seconds", json!(10.0)),
        ],
    );
    10.0
}

fn iso_bmff(ext: &str) -> bool {
    [".mp4", ".mov", ".m4v", ".m4a", ".3gp"].contains(&ext)
}

/// refuse_copied_container(): a file of one container copied to a name that says another (A84).
fn refuse_copied_container(have: &str, output: &str) {
    let want = path_suffix(output).to_lowercase();
    if have == want || (iso_bmff(have) && iso_bmff(&want)) {
        return;
    }
    let or = |s: &str, other: &str| {
        if s.is_empty() {
            other.to_string()
        } else {
            s.to_string()
        }
    };
    die_with(
        "input",
        format!(
            "output {output}: this project has no \"export\" stage, so the delivery is the last stage's {} file copied as it is, which the name {} would mislabel -- name the output {}, or add an \"export\" stage, which writes the container its preset names",
            or(have, "extension-less"),
            or(&want, "(no extension)"),
            or(have, "with that extension")
        ),
        DieOpts {
            hint: (!have.is_empty()).then(|| {
                format!(
                    "\"output\": \"{}\"",
                    path_name(&path_with_suffix(output, have))
                )
            }),
            ..Default::default()
        },
    );
}

fn preview_width(current: &str, fit: &Value, first: &str) -> i64 {
    let (mut w, mut h) = if Path::new(current).is_file() {
        display_size(&probe(current, Role::Input)["video"])
    } else {
        (0, 0)
    };
    if w == 0 || h == 0 {
        (w, h) = display_size(&probe(first, Role::Input)["video"]);
        let ratio = Some(&fit["aspect"])
            .filter(|x| truthy(x))
            .and_then(|x| aspect_ratio(&py_text(x)));
        let (fw, fh) = (side(&fit["width"]), side(&fit["height"]));
        let sized = ratio.is_some() || fw.unwrap_or(0) != 0 || fh.unwrap_or(0) != 0;
        if w != 0 && h != 0 && sized {
            (w, h) = frame_size(ratio, fw, fh, w, h);
        }
    }
    if w == 0 || h == 0 {
        return PREVIEW_LINES;
    }
    let scale = (PREVIEW_LINES as f64 / w.min(h) as f64).min(1.0);
    2 * (w as f64 * scale / 2.0).round_ties_even() as i64
}

// ---- --export-timeline -------------------------------------------------------------------------

fn export_timeline(proj: &Value, rel: &dyn Fn(&Value) -> String, dest: &str, project: &str) {
    let Some(fmt) = timeline::format_of(&path_suffix(dest).to_lowercase()) else {
        die_with(
            "input",
            format!("--export-timeline {dest}: unknown timeline format"),
            DieOpts {
                hint: Some("name the file .fcpxml, .xml, .edl or .otio".into()),
                ..Default::default()
            },
        )
    };
    let mut paths: Vec<String> = items(&proj["clips"])
        .iter()
        .filter(|c| truthy(&c["src"]))
        .map(|c| rel(&c["src"]))
        .collect();
    if truthy(&proj["audio"]["music"]) {
        paths.push(rel(&proj["audio"]["music"]));
    }
    let mut brand = None;
    let mut guarded: Vec<String> = vec![];
    let overlays = &proj["overlays"];
    if fmt == "xmeml" && truthy(overlays) {
        let Value::Array(list) = overlays else {
            die(format!(
                "overlays: must be a list of objects [{{...}}], got {} {}",
                type_name(overlays),
                repr60(overlays)
            ))
        };
        let layer = |o: &Value| ["logo", "image", "video"].iter().any(|k| truthy(&o[*k]));
        if list.iter().any(layer) && truthy(&proj["brand"]) {
            if !proj["brand"].is_string() {
                die(format!(
                    "brand: must be a file path, got {}",
                    type_name(&proj["brand"])
                ));
            }
            let path = rel(&proj["brand"]);
            brand = Some(load_brand(Some(&path)));
            guarded.push(path);
        }
        for (i, ov) in list.iter().enumerate() {
            if !ov.is_object() {
                die(format!(
                    "overlays[{i}]: must be an object {{...}}, got {} {}",
                    type_name(ov),
                    repr60(ov)
                ));
            }
            if truthy(&ov["logo"]) {
                match brand.as_ref().map(|b| &b["logo"]).filter(|l| truthy(l)) {
                    Some(l) => paths.push(py_text(l)),
                    None => die(format!(
                        "--export-timeline: overlays[{i}]: logo needs a brand.json with a 'logo' entry"
                    )),
                }
                continue;
            }
            for k in ["image", "video"] {
                if truthy(&ov[k]) {
                    if !ov[k].is_string() {
                        die(format!(
                            "--export-timeline: overlays[{i}].{k}: must be a file path"
                        ));
                    }
                    paths.push(rel(&ov[k]));
                    break;
                }
            }
        }
    }
    let mut probes: HashMap<String, Value> = HashMap::new();
    for p in &paths {
        if probes.contains_key(p) {
            continue;
        }
        if !Path::new(p).exists() {
            die(format!("timeline source {}: {p}", absent_word(p)));
        }
        probes.insert(p.clone(), probe(p, Role::Input));
    }
    let mut frame = proj["frame"].as_object().cloned().unwrap_or_default();
    frame_from_preset(&mut frame, &proj["export"]);
    let fit = &proj["fit"];
    if fit.is_object() {
        if truthy(&fit["aspect"]) && aspect_ratio(&py_text(&fit["aspect"])).is_none() {
            die(format!(
                "--export-timeline: fit.aspect {}: use W:H with whole numbers, like 16:9 (ffmpeg-skill fit refuses it too)",
                json_repr(&fit["aspect"])
            ));
        }
        if !fit["fit"].is_null() && !["pad", "crop", "blur"].iter().any(|m| fit["fit"] == *m) {
            die(format!(
                "--export-timeline: fit.fit {}: use pad, crop or blur (fit's --fit)",
                json_repr(&fit["fit"])
            ));
        }
        for k in ["aspect", "fit", "width", "height", "fps"] {
            if !fit[k].is_null() {
                frame.insert(k.into(), fit[k].clone());
            }
        }
    }
    let mut proj = proj.clone();
    proj["frame"] = Value::Object(frame);
    let rel_text = |p: &str| rel(&json!(p));
    let made = timeline::build(&proj, &probes, &rel_text, brand.as_ref()).and_then(|mut tl| {
        if !fit["fps"].is_null() {
            tl.rate_source = "fit.fps".into();
        }
        let text = timeline::write(&mut tl, fmt)?;
        Ok((timeline::summary(&tl, fmt)?, text))
    });
    let (report, text) = match made {
        Ok(x) => x,
        Err(why) => die(format!("--export-timeline: {why}")),
    };
    let mut inputs = vec![project.to_string()];
    if proj["chapters"].is_string() {
        inputs.push(rel(&proj["chapters"]));
    }
    inputs.extend(paths);
    inputs.extend(guarded);
    guard_side(dest, &inputs, &[]);
    let dry = st().dry_run;
    let mut steps = json!([]);
    if !dry {
        write_sidecar(dest, &text);
        steps = json!([{"step": "parse", "ok": timeline::parses(dest, fmt)}]);
    }
    for line in items(&report["not_exported"]) {
        info(&format!("not exported: {}", py_text(&line)));
    }
    info(&format!(
        "{}{dest} ({fmt}, {} clips, {}s at {} fps)",
        if dry {
            "[dry-run] would write "
        } else {
            "wrote "
        },
        report["clips"],
        py_text(&report["duration"]),
        py_text(&report["rate"])
    ));
    emit_document(
        dest,
        vec![
            ("timeline".into(), Value::Object(report)),
            ("verification".into(), steps),
        ],
    );
}

// ---- templates ---------------------------------------------------------------------------------

fn list_templates() {
    let as_json = st().json;
    if !as_json {
        println!(
            "{:<15} {:<11} {:<5} {:>7}  {:<10} safe zones (fraction of the frame)",
            "template", "frame", "fit", "max", "loudness"
        );
    }
    let mut rows = vec![];
    for name in template_names() {
        let tpl = load_template(name);
        let dest = template_dest(name);
        let (frame, safe) = frame_and_safe(&dest).unwrap();
        let edges = [
            ("top", safe.top),
            ("bottom", safe.bottom),
            ("left", safe.left),
            ("right", safe.right),
        ];
        let (max, lufs) = template_limits(&dest);
        let fit = tpl["frame"]["fit"].as_str();
        rows.push(json!({"template": name, "destination": dest,
            "frame": frame.map(|(w, h)| json!({"width": w, "height": h})), "fit": fit,
            "max_duration": max, "lufs": lufs,
            "safe": edges.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<Map<_, _>>()}));
        if !as_json {
            let zones: Vec<String> = edges
                .iter()
                .filter(|e| e.1 != 0.0)
                .map(|(k, v)| format!("{k} {v:.2}"))
                .collect();
            println!(
                "{name:<15} {:<11} {:<5} {:>7}  {:<10} {}",
                frame.map_or("audio".into(), |(w, h)| format!("{w}x{h}")),
                fit.unwrap_or("-"),
                max.map_or("-".into(), |d| format!("{}s", g(d as f64))),
                lufs.map_or("-".into(), |l| format!("{l} LUFS")),
                if zones.is_empty() {
                    "none".into()
                } else {
                    zones.join(", ")
                }
            );
        }
    }
    if as_json {
        emit_none(vec![
            ("templates".into(), json!(rows)),
            ("stages".into(), json!([])),
            ("check".into(), Value::Null),
        ]);
    }
}

/// md_cell(): caller text in one cell of a GFM table row.
fn md_cell(text: &str) -> String {
    timeline::one_line(text)
        .replace('\\', "\\\\")
        .replace('|', "\\|")
}

/// render_pack(): one edit delivered to every named destination, and a table of what was written.
fn render_pack(names: &[String], a: &Parsed) {
    let input = &a.input;
    let stem = path_stem(input);
    let outdir = match val(a, "output") {
        // a folder that is there, or a name that ends as one
        Some(o) if o.ends_with(std::path::is_separator) || Path::new(&o).is_dir() => {
            let bare = o.trim_end_matches(std::path::is_separator);
            // the root of a disk is not named without its separator: `C:` is where one stands on it
            if bare.is_empty() || bare.ends_with(':') {
                o
            } else {
                bare.to_string()
            }
        }
        Some(o) => path_parent(&o),
        None => dirname(&realpath(input)),
    };
    let pack = under(&outdir, &format!("{stem}_pack.md"));
    if Path::new(&outdir).is_dir() {
        let side: Vec<String> = [
            "cues",
            "srt",
            "logo",
            "title",
            "brand",
            "chapters",
            "image",
            "template",
            "audit_log",
        ]
        .iter()
        .filter_map(|k| val(a, k))
        .filter(|v| Path::new(v).is_file())
        .chain([input.clone()])
        .collect();
        guard_side(&pack, &side, &[]);
    }
    let dry = st().dry_run;
    let mut rows: Vec<Value> = vec![];
    let (mut outputs, mut failed): (Vec<String>, Vec<&String>) = (vec![], vec![]);
    let mut stopped: Vec<(String, i64)> = vec![];
    for name in names {
        let ext = template_ext(&template_dest(name));
        let dest = under(&outdir, &format!("{stem}_{name}{ext}"));
        let mut argv = vec![
            input.clone(),
            "--template".into(),
            name.clone(),
            "-o".into(),
            dest.clone(),
        ];
        for (flag, key) in [
            ("--cues", "cues"),
            ("--srt", "srt"),
            ("--logo", "logo"),
            ("--title", "title"),
            ("--brand", "brand"),
            ("--fit", "fit"),
            ("--chapters", "chapters"),
            ("--image", "image"),
            ("--intermediate-preset", "intermediate_preset"),
        ] {
            if let Some(v) = val(a, key) {
                argv.extend(option_args(flag, &json!(v)));
            }
        }
        if let Some(log) = AUDIT_LOG.get() {
            argv.extend(option_args("--audit-log", &json!(log)));
        }
        info(&format!("→ pack: {name}"));
        argv.extend(child_args());
        argv.push("--json".into());
        let (code, stdout, stderr) = run_tool(TOOL, &argv);
        let doc = doc_of(&stdout);
        for (is_command, text) in stderr_records(&stderr) {
            if is_command {
                st().commands.push(text);
            }
        }
        let commands: Vec<String> = items(&doc["commands"]).iter().map(py_text).collect();
        st().commands.extend(commands);
        absorb_stage(name, &doc);
        let out = if truthy(&doc["output"]) {
            py_text(&doc["output"])
        } else {
            dest
        };
        let check = &doc["check"];
        let ok = code == 0 && doc["status"] == "completed";
        if dry {
            rows.push(
                json!({"platform": name, "file": basename(&out), "path": out, "size_bytes": null,
                "duration": null, "check": "planned", "ok": ok}),
            );
            continue;
        }
        let size = std::fs::metadata(&out).map_or(0, |m| m.len());
        let verdict = if truthy(&check["ok"]) {
            "pass".to_string()
        } else if truthy(&check["failed"]) {
            format!("{} FAIL", check["failed"])
        } else if ok {
            "not checked".into()
        } else {
            "failed".into()
        };
        rows.push(
            json!({"platform": name, "file": basename(&out), "path": out, "size_bytes": size,
            "duration": doc["probe"]["duration"], "check": verdict,
            "guidance": guidance_warns(check), "ok": ok}),
        );
        outputs.push(out);
        if !ok {
            failed.push(name);
            let kind = doc["error"]["kind"].as_str().unwrap_or("");
            if kind == "timeout" || kind == "interrupted" {
                let exit = doc["exit_code"].as_i64().filter(|c| *c != 0);
                stopped.push((kind.into(), exit.unwrap_or(i64::from(code).max(1))));
            }
        }
    }
    let mut lines = vec![
        format!("# Social pack — {}", timeline::one_line(&stem)),
        String::new(),
        "| platform | file | size | duration | check |".into(),
        "|---|---|---|---|---|".into(),
    ];
    for r in &rows {
        let mb = match r["size_bytes"].as_f64().filter(|s| *s != 0.0) {
            Some(s) => format!("{:.1} MB", s / 1024.0 / 1024.0),
            None => "-".into(),
        };
        let dur = match r["duration"].as_f64().filter(|s| *s != 0.0) {
            Some(d) => format!("{d:.2} s"),
            None => "-".into(),
        };
        let mut verdict = py_text(&r["check"]);
        let advised: Vec<String> = items(&r["guidance"]).iter().map(py_text).collect();
        if !advised.is_empty() {
            verdict.push_str(&format!(" (upload-limit guidance: {})", advised.join("; ")));
        }
        let cells = [
            py_text(&r["platform"]),
            py_text(&r["file"]),
            mb,
            dur,
            verdict,
        ];
        lines.push(format!("| {} |", cells.map(|c| md_cell(&c)).join(" | ")));
    }
    lines.extend([
        String::new(),
        format!(
            "{} destinations from one edit ({}).",
            rows.len(),
            timeline::one_line(&basename(input))
        ),
        "Rendered by ffmpeg-skill; `ffmpeg-skill report --pack` turns this table into an HTML report.".into(),
    ]);
    if !dry {
        if !Path::new(&outdir).is_dir() {
            die_with(
                "input",
                format!(
                    "pack: the output folder {outdir} does not exist, so the table was not written"
                ),
                DieOpts {
                    extra: vec![
                        ("pack".into(), json!(rows)),
                        ("outputs".into(), json!(outputs)),
                    ],
                    ..Default::default()
                },
            );
        }
        write_sidecar(&pack, &(lines.join("\n") + "\n"));
    }
    info(&format!(
        "{}{pack}",
        if dry {
            "[dry-run] would write "
        } else {
            "wrote "
        }
    ));
    if !failed.is_empty() {
        let names: Vec<&str> = failed.iter().map(|s| s.as_str()).collect();
        let (kind, code) = stopped
            .first()
            .cloned()
            .unwrap_or(("verification".into(), 1));
        die_with(
            &kind,
            format!(
                "pack: {} of {} destinations failed: {}",
                failed.len(),
                rows.len(),
                names.join(", ")
            ),
            DieOpts {
                code: Some(code as i32),
                extra: vec![
                    ("output".into(), json!(pack)),
                    ("dry_run".into(), json!(dry)),
                    ("pack".into(), json!(rows)),
                    ("outputs".into(), json!(outputs)),
                ],
                ..Default::default()
            },
        );
    }
    let steps: Vec<Value> = rows
        .iter()
        .filter(|r| r["check"] == "pass")
        .map(|r| json!({"step": "check", "ok": true, "platform": r["platform"]}))
        .collect();
    emit_document(
        &pack,
        vec![
            ("pack".into(), json!(rows)),
            ("outputs".into(), json!(outputs)),
            ("stages".into(), json!(["pack"])),
            ("verification".into(), json!(steps)),
        ],
    );
}

// ---- main --------------------------------------------------------------------------------------

/// The picture fields of a result: each clip's decisions, and what the framing stages reported.
#[derive(Default)]
struct Pictures {
    clips: Vec<Value>,
    timing: Option<Value>,
    picture: Option<Value>,
    stages: Map<String, Value>,
    said: bool,
}

impl Pictures {
    fn stage(&mut self, stage: &str, picture: &Value) {
        if picture.is_object() {
            self.stages.insert(stage.into(), picture.clone());
            self.picture = Some(picture.clone());
            self.said = true;
        }
    }

    fn fields(&self) -> Extra {
        let mut out: Extra = vec![("clips".into(), json!(self.clips))];
        for (k, v) in [("timing", &self.timing), ("picture", &self.picture)] {
            if let Some(v) = v {
                out.push((k.into(), v.clone()));
            }
        }
        if self.said {
            out.push(("stage_pictures".into(), json!(self.stages)));
        }
        out
    }
}

pub fn main() {
    let opts = options();
    let mut a = parse_optional_input(TOOL, &opts);
    apply_common(TOOL, &opts, &mut a);
    if let Some(log) = val(&a, "audit_log") {
        let _ = AUDIT_LOG.set(crate::py::path_join(&cwd(), &log));
    }
    for written in ["work", "cache", "audit_log"] {
        // written by this process itself, by its absolute name: "pipe:x" is a file here
        if let Some(w) = val(&a, written) {
            crate::bounds::refuse_output_outside(&crate::bounds::as_file(&w));
        }
    }
    let stop = val(&a, "stop_after");
    let stop = stop.as_deref();
    let (init, write_project) = (val(&a, "init"), val(&a, "write_project"));
    let (timeline_to, compare_to) = (val(&a, "export_timeline"), val(&a, "compare_project"));
    let listing = a.flag("list_templates");
    let preview = a.flag("preview");
    if compare_to.is_some()
        && (stop.is_some()
            || timeline_to.is_some()
            || write_project.is_some()
            || init.is_some()
            || listing)
    {
        die(
            "--compare-project checks a delivered render against the previous one: it does not combine with --stop-after, --export-timeline, --write-project, --init or --list-templates, which deliver none",
        );
    }
    for (flag, set) in [
        ("--stop-after", stop.is_some()),
        ("--export-timeline", timeline_to.is_some()),
        ("--write-project", write_project.is_some()),
        ("--init", init.is_some()),
        ("--list-templates", listing),
        ("--compare-project", compare_to.is_some()),
    ] {
        if preview && set {
            die(format!(
                "--preview renders the whole project small; {flag} {}",
                if flag == "--compare-project" {
                    "checks a full-size delivered render, and a preview is a small one no check runs on"
                } else {
                    "makes no such render"
                }
            ));
        }
    }
    if listing {
        return list_templates();
    }
    if let Some(path) = init {
        guard_side(&path, &[], &[]);
        if !st().dry_run {
            write_sidecar(&path, &(crate::pretty(&starter()) + "\n"));
        }
        info(&format!(
            "wrote {path}; edit clips/src and run: ffmpeg-skill render {path}"
        ));
        return emit_document(
            &path,
            vec![("stages".into(), json!([])), ("check".into(), Value::Null)],
        );
    }
    if a.input.is_empty() {
        die("give a project.json (or --init FILE, or --template NAME INPUT)");
    }
    if crate::planfile::asked() {
        die(
            "ffmpeg-skill render has no --plan: the project file is the plan (use --dry-run to preview it)",
        );
    }
    let (proj, base) = load_project(&a);
    validate(&proj, timeline_to.is_some(), stop);
    let written = proj.clone();
    let proj = settled(&proj);
    if let Some(path) = write_project {
        let at = dirname(&realpath(&a.input));
        let mut inputs = vec![a.input.clone()];
        inputs.extend(
            items(&proj["clips"])
                .iter()
                .filter_map(|c| c["src"].as_str())
                .map(|s| under(&at, s)),
        );
        inputs.extend(input_files(&proj, &|p| under(&at, p)));
        guard_side(&path, &inputs, &[]);
        if !st().dry_run {
            write_sidecar(&path, &(crate::pretty(&written) + "\n"));
        }
        info(&format!(
            "wrote {path}; edit it and run: ffmpeg-skill render {path}"
        ));
        return emit_document(
            &path,
            vec![
                ("template".into(), json!(a.str("template"))),
                ("stages".into(), json!([])),
                ("check".into(), Value::Null),
            ],
        );
    }
    let proj = rebase(&proj, &base);
    let rel = |p: &Value| under(&base, &py_text(p));
    if proj["chapters"].is_string() {
        let p = rel(&proj["chapters"]);
        if !Path::new(&p).exists() {
            die(format!("chapters file {}: {p}", absent_word(&p)));
        }
    }
    if let Some(dest) = timeline_to {
        return export_timeline(&proj, &rel, &dest, &a.input);
    }
    render(&a, &proj, &rel, compare_to, stop, preview)
}

/// The project a run renders and the folder its paths are read against: a template filled with the
/// run's arguments, or the file named; a pack, or a saved plan, ends the run here.
fn load_project(a: &Parsed) -> (Value, String) {
    let filled = [
        "cues", "srt", "logo", "title", "brand", "chapters", "image", "fit",
    ];
    let Some(template) = val(a, "template") else {
        for key in filled.iter().chain(["write_project"].iter()) {
            if val(a, key).is_some() {
                die(format!(
                    "--{} belongs to --template NAME INPUT; a project.json states it in the project itself",
                    key.replace('_', "-")
                ));
            }
        }
        let proj = match read_json(&a.input) {
            Ok(p) => p,
            Err(m) => die(format!("cannot read project: {m}")),
        };
        if !proj.is_object() {
            die(format!(
                "{}: not a project or plan object (top level is {})",
                a.input,
                type_name(&proj)
            ));
        }
        if proj.get("plan_version").is_some() {
            if val(a, "compare_project").is_some() {
                die("--compare-project compares two render projects; a plan runs one tool");
            }
            if a.flag("preview") {
                die("--preview renders a project; a saved plan runs its own commands as written");
            }
            if let Some(o) = val(a, "output") {
                die_hint(
                    format!("-o {o}: a saved plan writes where it was made to write"),
                    "leave -o away, or make the plan again with this -o",
                );
            }
            planrun::execute(&proj, &abspath(&a.input));
        }
        let mut proj = proj;
        if let Some(o) = val(a, "output") {
            proj["output"] = json!(abspath(&o));
        }
        return (proj, dirname(&realpath(&a.input)));
    };
    if !Path::new(&a.input).is_file() {
        die(format!("input {}: {}", absent_word(&a.input), a.input));
    }
    let names = expand_templates(&template);
    if names.len() > 1 {
        if val(a, "write_project").is_some() {
            die("--write-project writes one project; name a single template");
        }
        for key in [
            "stop_after",
            "cache",
            "from_stage",
            "work",
            "keep",
            "export_timeline",
            "compare_project",
            "preview",
        ] {
            if val(a, key).is_some() || a.flag(key) {
                let flag = match key {
                    "from_stage" => "--from".to_string(),
                    k => format!("--{}", k.replace('_', "-")),
                };
                die(format!(
                    "{flag} applies to one render, and --template {template} is a pack of {} ({}), each a full render of its own: name a single template to use {flag}",
                    names.len(),
                    names.join(", ")
                ));
            }
        }
        render_pack(&names, a);
        crate::state::leave();
    }
    let fill = Fill {
        input: a.input.clone(),
        output: val(a, "output"),
        cues: val(a, "cues"),
        srt: val(a, "srt"),
        logo: val(a, "logo"),
        title: val(a, "title"),
        brand: val(a, "brand"),
        chapters: val(a, "chapters"),
        image: val(a, "image"),
        fit: val(a, "fit"),
        write_project: val(a, "write_project").is_some(),
    };
    (template_project(&names[0], &fill), cwd())
}

/// Every clip source that cannot be read, named in one refusal before the first one is cut.
fn check_sources(clips: &[Value], rel: &dyn Fn(&Value) -> String) {
    let mut problems: Vec<Value> = vec![];
    for (i, c) in clips.iter().enumerate() {
        let src = rel(&c["src"]);
        let reason = if crate::mixing::path_denied(&src) {
            "permission denied".to_string()
        } else {
            match std::fs::metadata(&src) {
                Err(_) => "missing".into(),
                Ok(m) if m.is_dir() => "a directory, not a file".into(),
                Ok(m) if m.len() == 0 => "empty (0 bytes)".into(),
                Ok(_) if st().dry_run => continue,
                Ok(_) => {
                    let mut cmd = vec![require_tool("ffprobe")];
                    cmd.extend(
                        [
                            "-v",
                            "error",
                            "-show_entries",
                            "stream=codec_type",
                            "-of",
                            "csv=p=0",
                            &src,
                        ]
                        .map(String::from),
                    );
                    let o = run_quiet(cmd);
                    let media = o
                        .stdout
                        .lines()
                        .any(|l| ["audio", "video"].contains(&l.trim()));
                    if o.ok() && media {
                        continue;
                    }
                    let last = o.stderr.trim().lines().last().map(str::to_string);
                    format!(
                        "unreadable: {}",
                        last.unwrap_or("no audio or video stream".into())
                    )
                }
            }
        };
        problems.push(json!({"index": i, "path": src, "reason": reason}));
    }
    if problems.is_empty() {
        return;
    }
    let said: Vec<String> = problems
        .iter()
        .map(|p| {
            format!(
                "clip {}: {}: {}",
                p["index"],
                py_text(&p["reason"]),
                py_text(&p["path"])
            )
        })
        .collect();
    die_with(
        "input",
        format!(
            "{} of {} clip sources unusable: {}",
            problems.len(),
            clips.len(),
            said.join("; ")
        ),
        DieOpts {
            hint: Some("fix or remove these clips in the project; nothing was cut".into()),
            extra: vec![("problems".into(), json!(problems))],
            ..Default::default()
        },
    );
}

fn render(
    a: &Parsed,
    proj: &Value,
    rel: &dyn Fn(&Value) -> String,
    compare_to: Option<String>,
    stop: Option<&str>,
    preview: bool,
) {
    let clips = items(&proj["clips"]);
    if clips.is_empty() {
        die("project.clips is empty");
    }
    let rel_text = |p: &str| rel(&json!(p));
    let mut output = if truthy(&proj["output"]) {
        rel(&proj["output"])
    } else {
        rel_text("final.mp4")
    };
    let mut compared = compare_to.as_ref().map(|old| compare_plan(old, proj));
    let mut inputs = vec![abspath(&a.input)];
    if let (Some(c), Some(old)) = (&compared, &compare_to) {
        inputs.extend([abspath(old), py_text(&c["reference"])]);
    }
    inputs.extend(input_files(proj, &rel_text));
    let last = output.clone();
    let audio_only = |p: &str| {
        let e = path_suffix(p).to_lowercase();
        !e.is_empty() && AUDIO_CODECS.contains(&e.as_str())
    };
    if preview {
        if audio_only(&output) {
            die(format!(
                "--preview makes a small picture, and {output} delivers sound only"
            ));
        }
        output = crate::py::path_with_name(&output, &format!("{}_preview.mp4", path_stem(&output)));
        st().fast = true;
    }
    let delivers = stop.is_none() || stop == Some("export");
    if delivers {
        guard_inputs(&output, &inputs);
    }
    if reaches("overlays", stop) {
        for (i, ov) in items(&proj["overlays"]).iter().enumerate() {
            if truthy(&ov["video"]) {
                let layer = rel(&ov["video"]);
                guard_inputs(&output, std::slice::from_ref(&layer));
                if !Path::new(&layer).is_file() {
                    die(format!(
                        "overlays[{i}].video: file {}: {layer}",
                        absent_word(&layer)
                    ));
                }
            }
        }
    }
    crate::runner::check_existing_output(&["ffmpeg".into(), output.clone()]);
    let mid = if audio_only(&output) {
        path_suffix(&output).to_lowercase()
    } else {
        ".mp4".into()
    };
    let ex_cfg = &proj["export"];
    let only = (clips.len() == 1).then(|| &clips[0]);
    let passthrough = only.is_some_and(|c| c["in"].is_null() && c["out"].is_null());
    if delivers && !passthrough {
        refuse_unwritten_output(&output);
        if !truthy(&ex_cfg["preset"]) {
            refuse_copied_container(&mid, &output);
        }
    }
    dry_run_first(TOOL, "stage's filters and encoders");
    let dry = st().dry_run;
    let (keep, own_work) = (a.flag("keep"), val(a, "work"));
    let mut created = own_work.as_ref().is_some_and(|w| !Path::new(w).exists());
    let made = match &own_work {
        Some(w) => std::fs::create_dir_all(w).map(|_| path_str(w)),
        None => {
            created = true;
            let parent = path_parent(&output);
            std::fs::create_dir_all(&parent).and_then(|_| {
                let stem = path_stem(&output);
                make_dir_in(&parent, &format!("{stem}_work_{}_", std::process::id()))
            })
        }
    };
    let work = made.unwrap_or_else(|e| {
        let at = own_work.clone().unwrap_or(path_parent(&output));
        die(format!(
            "cannot create the work directory {at}: {}",
            os_call_error(&e, &at)
        ))
    });
    let mut run = Run::default();
    run.own_stage_files(&work, own_work.is_some());
    let previewing = stop.is_some_and(|s| s != "export") && !dry;
    let temporary = !keep && own_work.is_none();
    if previewing && temporary {
        info(&format!(
            "--stop-after {}: keeping the work directory {work}, since the result's output is in it",
            stop.unwrap()
        ));
    }
    if (temporary && !previewing) || (dry && created) {
        st().temp_dirs.push(work.clone());
    }
    run.work = Some(work.clone());
    run.delivery = Some(output.clone());
    let file = |name: &str| under(&work, &format!("{name}{mid}"));

    let mut caption_srt: Option<String> = None;
    if proj["captions"].is_object() && truthy(&proj["captions"]["text"]) && delivers {
        let target = format!("{}.srt", &output[..output.len() - ext_of(&output).len()]);
        guard_side(&target, &inputs, &[&output]);
        caption_srt = Some(target);
    }
    let mut frame = proj["frame"].as_object().cloned().unwrap_or_default();
    let trans = &proj["transition"];
    frame_from_preset(&mut frame, ex_cfg);
    let frame = Value::Object(frame);
    let brand_args: Vec<String> = if truthy(&proj["brand"]) {
        vec!["--brand".into(), rel(&proj["brand"])]
    } else {
        vec![]
    };
    let dest = proj["platform"].as_str().unwrap_or("").to_string();
    let platform_args: Vec<String> = if has_frame(&dest) {
        vec!["--platform".into(), dest]
    } else {
        vec![]
    };
    let ex_preset = if truthy(&ex_cfg["preset"]) {
        py_text(&ex_cfg["preset"])
    } else {
        String::new()
    };
    let export_re =
        !ex_preset.is_empty() && !preset(&ex_preset).is_some_and(|p| p.copies) && delivers;
    let asked = val(a, "intermediate_preset").unwrap_or_default();
    let joins = clips.len() > 1 && !truthy(&proj["audiogram"]) && stop != Some("clips");
    if (export_re || joins) && asked != "medium" && !st().fast {
        run.preset = Some(asked);
        run.preset_clips_only = !export_re;
    }
    let mut done: Vec<String> = vec![];
    let mut captioned: Option<(String, String, bool)> = None;
    let mut caption_report = Value::Null;
    let mut pics = Pictures::default();

    run.source = project_source(proj, rel);
    if !truthy(&proj["audiogram"]) {
        run.clips = items(&proj["clips"])
            .iter()
            .map(|c| rel(&c["src"]))
            .collect();
    }
    if let Some(dir) = val(a, "cache") {
        let d = path_str(&dir);
        let ready = if dry {
            if std::fs::symlink_metadata(&d).is_ok() && !Path::new(&d).is_dir() {
                Err(d.clone())
            } else {
                Ok(())
            }
        } else {
            std::fs::create_dir_all(&d)
                .and_then(|_| make_dir_in(&d, ".ffskill-cache-"))
                .map(|t| {
                    let _ = std::fs::remove_dir(t);
                })
                .map_err(|e| os_call_error(&e, &d))
        };
        if let Err(e) = ready {
            die_with(
                "output",
                format!("--cache {dir}: not a writable directory ({e})"),
                DieOpts::default(),
            );
        }
        run.cache.read_banner();
        run.cache.entries = std::fs::read_dir(&d)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".json"))
            .count();
        run.cache.dir = Some(d);
    }
    run.cache.from = val(a, "from_stage");
    if let (Some(from), None) = (&run.cache.from, &run.cache.dir) {
        die(format!(
            "--from {from} needs --cache DIR with a previous run's stages: without a cache there is no earlier artifact to start from, so every stage would run anyway."
        ));
    }
    check_snap_to(&proj["snap"], "snap");

    // ---- clips
    check_sources(&clips, rel);
    let mut parts: Vec<String> = vec![];
    for (i, c) in clips.iter().enumerate() {
        let src = rel(&c["src"]);
        let mut part = src.clone();
        pics.clips.push(
            json!({"clip": i, "src": src, "speed_factor": 1.0, "crop": null, "placed": null}),
        );
        if !(c["in"].is_null() && c["out"].is_null()) {
            part = file(&format!("clip{i:02}"));
            let mut argv = vec![src.clone(), "-o".into(), part.clone(), "--accurate".into()];
            argv.extend(flags(c, &[("in", "--start"), ("out", "--end")]));
            let mut snap = proj["snap"].as_object().cloned().unwrap_or_default();
            snap.extend(c["snap"].as_object().cloned().unwrap_or_default());
            let snap = Value::Object(snap);
            if truthy(&snap["to"]) && py_text(&snap["to"]) == "beats" {
                argv.extend(["--snap".into(), "beats".into()]);
                argv.extend(flags(
                    &snap,
                    &[
                        ("tolerance", "--snap-tolerance"),
                        ("min_confidence", "--min-confidence"),
                    ],
                ));
                if truthy(&snap["source"]) {
                    argv.extend(["--snap-source".into(), rel(&snap["source"])]);
                }
            }
            run.sh("cut", argv, Some("clips"));
        }
        if !c["speed"].is_null() {
            let spd = float_of(&c["speed"]).unwrap_or(f64::NAN);
            if spd != 0.0 && (spd - 1.0).abs() > 1e-6 {
                let dur = if dry {
                    planned_clip_length(c, &src, i)
                } else {
                    probe(&part, Role::Input)["duration"]
                        .as_f64()
                        .unwrap_or(0.0)
                };
                let fitted = file(&format!("clip{i:02}_speed"));
                let want = format!("{:.3}", dur / spd);
                run.sh(
                    "fit",
                    vec![
                        part,
                        "--duration".into(),
                        want.clone(),
                        "--method".into(),
                        "speed".into(),
                        "-o".into(),
                        fitted.clone(),
                    ],
                    Some("clips"),
                );
                let factor = &run.last["timing"]["speed_factor"];
                pics.clips[i]["speed_factor"] = if truthy(factor) {
                    factor.clone()
                } else {
                    json!(round_to(dur / want.parse::<f64>().unwrap_or(f64::NAN), 6))
                };
                part = fitted;
            }
        }
        parts.push(part);
    }
    done.push("clips".into());
    let mut current = parts[0].clone();

    if stop == Some("clips") {
        return run.stopped(&current, &done, &pics, caption_report, unfit_path(), vec![]);
    }

    // ---- audiogram
    let ag = &proj["audiogram"];
    if truthy(ag) {
        if !truthy(&ag["image"]) && !truthy(&ag["background"]) {
            die(
                "audiogram: give an \"image\" (a local file) or a \"background\" colour -- this skill never fetches a picture and never invents cover art",
            );
        }
        let next = file("audiogram");
        let mut ag = ag.clone();
        if let Some(p) = ag["image"].as_str().filter(|p| !p.contains("://")) {
            ag["image"] = json!(rel_text(p));
        }
        let mut argv = vec![current, "-o".into(), next.clone()];
        argv.extend(flags(
            &ag,
            &[
                ("image", "--image"),
                ("image_fit", "--image-fit"),
                ("style", "--style"),
                ("position", "--position"),
                ("vis_height", "--vis-height"),
                ("opacity", "--opacity"),
                ("platform", "--platform"),
                ("title", "--title"),
                ("color", "--color"),
                ("background", "--background"),
                ("width", "--width"),
                ("height", "--height"),
                ("fps", "--fps"),
            ],
        ));
        argv.extend(brand_args.clone());
        run.sh("waveform", argv, Some("audiogram"));
        current = next;
        parts = vec![current.clone()];
        done.push("audiogram".into());
    }
    if stop == Some("audiogram") {
        return run.stopped(&current, &done, &pics, caption_report, unfit_path(), vec![]);
    }

    // ---- join
    let own_fit = &proj["fit"];
    let mut join_crop: Option<(i64, i64)> = None;
    if parts.len() > 1 {
        current = file("joined");
        let mut argv = parts.clone();
        let t_type = trans.get("type").map_or("fade".into(), py_text);
        argv.extend([
            "-o".into(),
            current.clone(),
            "--transition".into(),
            t_type.clone(),
        ]);
        if t_type != "none" {
            argv.extend([
                "--duration".into(),
                trans.get("duration").map_or("0.5".into(), py_text),
            ]);
        }
        let of = |k: &str| {
            if own_fit[k].is_null() {
                &frame[k]
            } else {
                &own_fit[k]
            }
        };
        let first_size = || display_size(&probe(&rel(&clips[0]["src"]), Role::Input)["video"]);
        let (mut jw, mut jh) = (frame["width"].clone(), frame["height"].clone());
        if of("fit") == "crop" {
            let aspect = of("aspect");
            let ratio = if truthy(aspect) {
                aspect_ratio(&py_text(aspect))
            } else {
                None
            };
            let (w, h) = (of("width"), of("height"));
            let plain = |v: &Value| v.is_null() || side(v).is_some_and(|n| n > 0);
            if (!truthy(aspect) || ratio.is_some()) && plain(w) && plain(h) {
                let (fw, fh) = first_size();
                if fw != 0 && fh != 0 {
                    let size = frame_size(ratio, side(w), side(h), fw, fh);
                    if size.0.min(size.1) > 0 {
                        join_crop = Some(size);
                        (jw, jh) = (json!(size.0), json!(size.1));
                        argv.extend(["--fit".into(), "crop".into()]);
                    }
                }
            }
        }
        if join_crop.is_none() && truthy(&jw) != truthy(&jh) {
            if truthy(&jw) && !own_fit["width"].is_null() && own_fit["height"].is_null() {
                jw = own_fit["width"].clone();
            } else if truthy(&jh) && !own_fit["height"].is_null() && own_fit["width"].is_null() {
                jh = own_fit["height"].clone();
            }
        }
        if truthy(&jw) != truthy(&jh) && side(if truthy(&jw) { &jw } else { &jh }).is_some() {
            let (fw, fh) = first_size();
            if fw != 0 && fh != 0 {
                let (w, h) = frame_size(None, side(&jw), side(&jh), fw, fh);
                (jw, jh) = (json!(w), json!(h));
            }
        }
        for (v, flag) in [(&jw, "--width"), (&jh, "--height")] {
            if truthy(v) {
                argv.extend(option_args(flag, v));
            }
        }
        let fps = if truthy(&own_fit["fps"]) {
            &own_fit["fps"]
        } else {
            &frame["fps"]
        };
        if truthy(fps) {
            argv.extend(option_args("--fps", fps));
        }
        run.sh("join", argv, Some("join"));
        done.push("join".into());
    }
    if stop == Some("join") {
        return run.stopped(&current, &done, &pics, caption_report, unfit_path(), vec![]);
    }

    // ---- silence
    if truthy(&proj["silence"]) {
        let next = file("tight");
        let mut argv = vec![current, "-o".into(), next.clone()];
        argv.extend(flags(
            &proj["silence"],
            &[
                ("threshold", "--threshold"),
                ("min_silence", "--min-silence"),
                ("margin", "--margin"),
                ("margin_lead", "--margin-lead"),
                ("margin_tail", "--margin-tail"),
            ],
        ));
        run.sh("silence", argv, Some("silence"));
        current = next;
        done.push("silence".into());
    }
    if stop == Some("silence") {
        return run.stopped(&current, &done, &pics, caption_report, unfit_path(), vec![]);
    }

    // ---- fit (duration and/or frame): the fit object wins, the frame's value only where it has none
    let mut fit: Map<String, Value> = own_fit.as_object().cloned().unwrap_or_default();
    fit.retain(|_, v| !v.is_null());
    let several = parts.len() > 1;
    let take = |fit: &mut Map<String, Value>, k: &str| {
        if truthy(&frame[k]) {
            fit.entry(k).or_insert(frame[k].clone());
        }
    };
    take(&mut fit, "aspect");
    take(&mut fit, "fit");
    if !fit.is_empty() || !several {
        take(&mut fit, "width");
        take(&mut fit, "height");
    }
    if !several {
        take(&mut fit, "fps");
    }
    if let Some((w, h)) = join_crop {
        fit.insert("width".into(), json!(w));
        fit.insert("height".into(), json!(h));
    }
    let fit = Value::Object(fit);
    let fit_argv = flags(&fit, &FIT_FLAGS);
    let (cap, ex) = (&proj["captions"], ex_cfg);
    let mut ld = proj["loudness"].clone();
    let cap_argv = (cap.is_object() && truthy(cap)).then(|| {
        let mut argv = caption_argv(cap, rel);
        argv.extend(brand_args.iter().chain(&platform_args).cloned());
        argv
    });
    let mut reason = Some("no_encoding_export".to_string());
    let encodes = resolve(Some(&ex_preset))
        .and_then(|p| preset(&p))
        .is_some_and(|p| !p.copies);
    if encodes {
        reason = fuse_blocker(proj, a, &rel(&clips[0]["src"]), &ex_preset);
    }
    let no_sound = || {
        record_skip(
            "the loudness stage is not run: the video has no audio",
            "loudness_no_audio",
            vec![("stage", json!("loudness"))],
        );
    };
    let (graphics, overlays) = (items(&proj["graphics"]), items(&proj["overlays"]));
    let mut fused = false;
    if reason.is_none() {
        if truthy(&ld) && !has_sound(&current, proj, rel) {
            no_sound();
            ld = Value::Null;
        }
        let export = export_options(ex, &output, truthy(&ld));
        let layers = overlays
            .iter()
            .enumerate()
            .map(|(i, ov)| overlay_argv(ov, i, rel, &brand_args, &platform_args))
            .collect();
        let titles = graphics
            .iter()
            .enumerate()
            .map(|(i, gr)| graphics_argv(gr, i, &brand_args, &platform_args))
            .collect();
        match run.render_fused(Fuse {
            src: &current,
            work: &work,
            mid: &mid,
            fit: &fit,
            fit_argv: &fit_argv,
            captions: cap_argv.clone(),
            loudness: &ld,
            export,
            output: &output,
            overlays: layers,
            graphics: titles,
        }) {
            Ok(report) => {
                fused = true;
                caption_report = report;
            }
            Err(why) => reason = Some(why.into()),
        }
    }
    let path = if fused { "fused" } else { "staged" };
    info(&match &reason {
        Some(r) if !fused => format!("render path: {path} ({r})"),
        _ => format!("render path: {path}"),
    });
    let render_path: Extra = vec![
        ("render_path".into(), json!(path)),
        ("render_path_reason".into(), json!(reason)),
    ];
    if fused {
        for (stage, on) in [
            ("fit", truthy(&fit)),
            ("captions", truthy(cap)),
            ("graphics", !graphics.is_empty()),
            ("overlays", !overlays.is_empty()),
            ("loudness", truthy(&ld)),
            ("export", true),
        ] {
            if on {
                done.push(stage.into());
            }
        }
        if truthy(&cap["text"]) {
            captioned = Some((under(&work, "captioned.srt"), file("captioned"), false));
        }
        let picture = run.last["picture"].clone();
        pics.stage("export", &picture);
    }
    if truthy(&fit) && !fused {
        let next = file("fit");
        let mut argv = vec![current.clone(), "-o".into(), next.clone()];
        argv.extend(fit_argv.clone());
        run.sh("fit", argv, Some("fit"));
        let mut framed = run.last.clone();
        let shape = flags(
            &fit,
            &[
                ("aspect", "--aspect"),
                ("fit", "--fit"),
                ("width", "--width"),
                ("height", "--height"),
            ],
        );
        let alone = clips.len() == 1 && !truthy(ag);
        if dry && alone && !shape.is_empty() && !Path::new(&current).exists() {
            // the cut keeps the clip's picture, so fit's own dry run of it states the same window
            let mut argv = vec![rel(&clips[0]["src"])];
            argv.extend(shape);
            argv.extend(["-o".into(), next.clone(), "--overwrite".into()]);
            argv.extend(child_args());
            argv.push("--json".into());
            let (code, stdout, _) = run_tool("fit", &argv);
            if code == 0 {
                framed = doc_of(&stdout);
            }
        }
        if alone {
            pics.clips[0]["crop"] = framed["crop"].clone();
            pics.clips[0]["placed"] = framed["placed"].clone();
        }
        if truthy(&run.last["timing"]) {
            pics.timing = Some(run.last["timing"].clone());
        }
        let picture = run.last["picture"].clone();
        pics.stage("fit", &picture);
        current = next;
        done.push("fit".into());
    }
    if stop == Some("fit") {
        return run.stopped(&current, &done, &pics, caption_report, render_path, vec![]);
    }

    // ---- captions
    if let Some(more) = cap_argv.filter(|_| !fused) {
        let next = file("captioned");
        let mut argv = vec![current, "-o".into(), next.clone()];
        argv.extend(more);
        run.sh("caption", argv, Some("captions"));
        captioned = Some((
            under(&work, "captioned.srt"),
            next.clone(),
            truthy(&run.last["cached"]),
        ));
        if run.last["caption"].is_object() {
            caption_report = run.last["caption"].clone();
        }
        current = next;
        done.push("captions".into());
    }
    if stop == Some("captions") {
        return run.stopped(&current, &done, &pics, caption_report, render_path, vec![]);
    }

    // ---- graphics, overlays
    for (stage, tool, list) in [
        ("graphics", "graphics", &graphics),
        ("overlays", "overlay", &overlays),
    ] {
        for (i, layer) in list.iter().enumerate().filter(|_| !fused) {
            let next = file(&format!("{tool}{i:02}"));
            let mut argv = vec![current, "-o".into(), next.clone()];
            argv.extend(if stage == "graphics" {
                graphics_argv(layer, i, &brand_args, &platform_args)
            } else {
                overlay_argv(layer, i, rel, &brand_args, &platform_args)
            });
            run.sh(tool, argv, Some(stage));
            current = next;
            if i == 0 {
                done.push(stage.into());
            }
        }
        if stop == Some(stage) {
            return run.stopped(&current, &done, &pics, caption_report, render_path, vec![]);
        }
    }

    // ---- audio
    if truthy(&proj["audio"]) {
        let mut au = proj["audio"].as_object().cloned().unwrap_or_default();
        let stems = au.shift_remove("stems").unwrap_or(Value::Null);
        for (stem, what, file) in [
            ("effects", "effects", "sfx.wav"),
            ("music", "music", "bed.mp3"),
        ] {
            if !stems[stem].is_null() && !au.get(what).is_some_and(truthy) {
                die(format!(
                    "audio.stems.{stem} sets the level of \"audio\": {{\"{what}\": \"{file}\"}}, which this project does not have"
                ));
            }
        }
        for (stem, key) in [
            ("dialogue", "gain"),
            ("music", "music_volume"),
            ("effects", "effects_volume"),
        ] {
            if !stems[stem].is_null() {
                au.entry(key).or_insert(stems[stem].clone());
            }
        }
        let au = Value::Object(au);
        let next = file("audio");
        let mut argv = vec![current, "-o".into(), next.clone()];
        for (k, flag) in [
            ("music", "--music"),
            ("replace", "--replace"),
            ("effects", "--effects"),
        ] {
            if truthy(&au[k]) {
                argv.extend([flag.into(), rel(&au[k])]);
            }
        }
        argv.extend(flags(
            &au,
            &[
                ("music_volume", "--music-volume"),
                ("effects_volume", "--effects-volume"),
                ("fade_in", "--fade-in"),
                ("fade_out", "--fade-out"),
                ("music_fade_out", "--music-fade-out"),
                ("gain", "--gain"),
                ("duck_amount", "--duck-amount"),
                ("duck_threshold", "--duck-threshold"),
                ("duck_attack", "--duck-attack"),
                ("duck_release", "--duck-release"),
                ("stereo_widen", "--stereo-widen"),
            ],
        ));
        match &au["voice"] {
            Value::Null | Value::Bool(false) => {}
            Value::Bool(true) => argv.push("--voice".into()),
            v => argv.extend(option_args("--voice", v)),
        }
        argv.extend(switches(
            &au,
            &[
                ("denoise", "--denoise"),
                ("duck", "--duck"),
                ("music_loop", "--music-loop"),
                ("stereo", "--stereo"),
                ("mono", "--mono"),
                ("downmix", "--downmix"),
            ],
        ));
        run.sh("audio", argv, Some("audio"));
        current = next;
        done.push("audio".into());
    }
    if stop == Some("audio") {
        return run.stopped(&current, &done, &pics, caption_report, render_path, vec![]);
    }

    // ---- loudness
    if truthy(&ld) && !fused && !has_sound(&current, proj, rel) {
        no_sound();
        ld = Value::Null;
    }
    if truthy(&ld) && !fused {
        let next = file("loudnorm");
        let mut argv = vec![current, "-o".into(), next.clone()];
        argv.extend(loudness_argv(&ld));
        run.sh("loudness", argv, Some("loudness"));
        current = next;
        done.push("loudness".into());
    }
    if stop == Some("loudness") {
        return run.stopped(&current, &done, &pics, caption_report, render_path, vec![]);
    }

    // ---- export
    if fused {
    } else if truthy(ex) && truthy(&ex["preset"]) {
        let exported = if preview {
            under(&work, &format!("exported{}", path_suffix(&last)))
        } else {
            output.clone()
        };
        let mut argv = vec![current];
        argv.extend(export_options(ex, &exported, truthy(&proj["loudness"])));
        run.sh("export", argv, Some("export"));
        let p = preset(&ex_preset).or_else(|| resolve(Some(&ex_preset)).and_then(|p| preset(&p)));
        if p.is_some_and(|p| p.w.is_some()) {
            // the fit stage's report stays in stage_pictures, but it does not measure this delivery
            pics.picture = None;
            let picture = run.last["picture"].clone();
            pics.stage("export", &picture);
        }
        done.push("export".into());
        current = exported;
    } else if !preview {
        if done != ["clips"] {
            refuse_unwritten_output(&output);
        }
        let ext = path_suffix(&output).to_lowercase();
        let original = only.is_some_and(|c| current == rel(&c["src"]));
        if AUDIO_MEDIA_EXT.contains(&ext.as_str()) && (original || !dry) {
            let video = &probe(&current, Role::Input)["video"];
            if truthy(video) {
                refuse(
                    "input",
                    "output_extension_audio_only",
                    format!(
                        "output {}: {ext} holds sound only, and this render would copy the picture ({}) from {current}",
                        repr(&output),
                        py_text(&video["codec"])
                    ),
                    Some("name a video file of the source's container, or extract the sound with ffmpeg-skill cut or ffmpeg-skill audio".into()),
                    json!({"output": output, "extension": ext, "encoders": []}),
                );
            }
        }
        refuse_copied_container(&path_suffix(&current).to_lowercase(), &output);
        if !dry {
            place_output(&current, &output);
        }
        info(&format!(
            "{} final stage to {output}",
            if dry {
                "[dry-run] would copy"
            } else {
                "copied"
            }
        ));
    }
    if preview {
        let width = preview_width(&current, &fit, &rel(&clips[0]["src"]));
        run.sh(
            "proxy",
            vec![
                current,
                "--width".into(),
                width.to_string(),
                "-o".into(),
                output.clone(),
            ],
            None,
        );
        pics.picture = None;
        done.push("preview".into());
    }
    if !dry {
        run.delivered.push((output.clone(), false));
        st().delivered.push((output.clone(), false));
    }
    let caption_srt = json!(run.deliver_caption_srt(caption_srt, captioned, &output));
    if stop == Some("export") {
        let more = vec![
            ("check".into(), Value::Null),
            ("caption_srt".into(), caption_srt),
        ];
        return run.stopped(&output, &done, &pics, caption_report, render_path, more);
    }

    // ---- chapters
    let ch = &proj["chapters"];
    if truthy(ch) {
        let list = if let Value::Array(entries) = ch {
            let path = if dry {
                under(&make_temp_dir("ffskill_render_chapters_"), "chapters.txt")
            } else {
                under(&work, "chapters.txt")
            };
            let text: String = entries
                .iter()
                .map(|e| format!("{} {}\n", py_text(&e["at"]), py_text(&e["title"])))
                .collect();
            crate::runner::write_own(&path, &text);
            run.cache.content_keyed.push(abspath(&path));
            path
        } else {
            rel(ch)
        };
        let tagged = under(&work, &format!("chapters{}", path_suffix(&output)));
        run.sh(
            "metadata",
            vec![
                output.clone(),
                "--chapters".into(),
                list,
                "-o".into(),
                tagged.clone(),
            ],
            Some("chapters"),
        );
        if !dry {
            place_output(&tagged, &output);
        }
        done.push("chapters".into());
    }

    // ---- check
    let ck = &proj["check"];
    let content = ck["content"] == json!(true);
    let platform = &ck["platform"];
    let mut check = Value::Null;
    let mut check_failed = false;
    let label = if truthy(platform) {
        py_text(platform)
    } else {
        "content".into()
    };
    if truthy(platform) || content {
        if preview {
            record_skip(
                "the check stage is not run: a preview is not the delivery",
                "check_preview",
                vec![("platform", platform.clone())],
            );
        } else if dry {
            record_skip(
                "[dry-run] the check stage is not run: a dry run writes no output to check",
                "check_dry_run",
                vec![("platform", platform.clone()), ("content", json!(content))],
            );
        } else {
            check = run_check(&output, platform, content, &[]);
            check_failed = run.report_check(&check, &label, &output, &done);
            done.push("check".into());
        }
    } else if proj.get("check").is_some() {
        let mut keys: Vec<String> = ck
            .as_object()
            .into_iter()
            .flat_map(|o| o.keys().cloned())
            .collect();
        keys.sort();
        record_skip(
            "the check stage names neither \"platform\" nor \"content\": true, so nothing was checked",
            "check_nothing_to_check",
            vec![("keys", json!(keys))],
        );
    }
    let mut scope_rows: Vec<Value> = vec![];
    if let Some(c) = &mut compared {
        if dry {
            record_skip(
                "[dry-run] the --compare-project check is not run: a dry run writes no output to compare",
                "check_dry_run",
                vec![("compare_project", c["project"].clone())],
            );
        } else {
            let reference = py_text(&c["reference"]);
            let mut argv = vec![
                "--compare".to_string(),
                reference.clone(),
                "--no-loudness".into(),
            ];
            for (flag, key) in [
                ("--expect-changed", "expect_changed"),
                ("--expect-audio-changed", "expect_audio_changed"),
                ("--expect-removed", "expect_removed"),
            ] {
                for v in items(&c[key]) {
                    argv.push(format!("{flag}={}", py_text(&v)));
                }
            }
            let doc = run_check(&output, &Value::Null, false, &argv);
            run.check_stopped(
                &doc["error"],
                &doc,
                "ffmpeg-skill check --compare failed",
                &output,
                &done,
            );
            scope_rows = items(&doc["checks"])
                .into_iter()
                .filter(|r| r["check"] == "change_scope" || r["check"] == "audio_change_scope")
                .collect();
            let ok = !scope_rows.is_empty() && scope_rows.iter().all(|r| r["status"] != "FAIL");
            c["check"] = doc;
            c["ok"] = json!(ok);
            info(&format!(
                "compare-project: {} against {reference}",
                if ok { "OK" } else { "FAIL" }
            ));
        }
    }
    let differs = compared.as_ref().is_some_and(|c| c["ok"] == json!(false));
    let compared = json!(compared);
    if check_failed || differs {
        let mut why: Vec<String> = vec![];
        if check_failed {
            let rows = failed_rows(&check);
            why.push(format!(
                "the {label} check {}",
                match check_not_run(&check) {
                    Some(u) => format!("could not run, so nothing was checked: {u}"),
                    None if rows.is_empty() => "failed".into(),
                    None => format!("failed: {}", rows.join(", ")),
                }
            ));
        }
        if differs {
            let said: Vec<String> = scope_rows
                .iter()
                .filter(|r| r["status"] == "FAIL")
                .map(|r| format!("{}: {}", py_text(&r["check"]), py_text(&r["value"])))
                .collect();
            why.push(format!(
                "the check against {} failed: {}",
                py_text(&compared["reference"]),
                if said.is_empty() {
                    "ffmpeg-skill check graded no change_scope row".into()
                } else {
                    said.join("; ")
                }
            ));
        }
        let mut extra: Extra = vec![
            ("output".into(), json!(output)),
            ("dry_run".into(), json!(dry)),
            ("stages".into(), json!(done)),
            ("check".into(), check),
            ("compare_project".into(), compared),
            ("probe".into(), probe(&output, Role::Output)),
        ];
        extra.extend(render_path);
        die_with(
            "verification",
            format!("rendered {output} but {}", why.join(" and ")),
            DieOpts {
                extra,
                ..Default::default()
            },
        );
    }
    info(&format!("rendered {output} via {}", done.join(" → ")));
    let mut steps: Vec<Value> = vec![];
    if truthy(&check) {
        steps.push(json!({"step": "check", "ok": true, "platform": platform}));
    }
    if compared["ok"] == json!(true) {
        steps.push(json!({"step": "compare_project", "ok": true}));
    }
    let mut extra: Extra = vec![
        ("stages".into(), json!(done)),
        ("check".into(), check),
        ("snap".into(), Value::Null),
        ("cache".into(), run.cache.report()),
        ("caption".into(), caption_report),
        ("intermediate_preset".into(), run.preset_used()),
        ("caption_srt".into(), caption_srt),
        ("verification".into(), json!(steps)),
        ("compare_project".into(), compared),
    ];
    if preview {
        extra.push(("preview".into(), json!(true)));
    }
    extra.extend(render_path);
    extra.extend(pics.fields());
    run.emit(&output, extra);
}

/// The render_path of a run that stops before the fit stage decides it.
fn unfit_path() -> Extra {
    vec![
        ("render_path".into(), json!("staged")),
        ("render_path_reason".into(), json!("stop_after")),
    ]
}

impl Run {
    /// --stop-after: the result so far, with what a full run reports of it.
    fn stopped(
        &self,
        current: &str,
        done: &[String],
        pics: &Pictures,
        caption: Value,
        render_path: Extra,
        more: Extra,
    ) {
        let mut extra: Extra = vec![
            ("stages".into(), json!(done)),
            ("snap".into(), Value::Null),
            ("cache".into(), self.cache.report()),
            ("caption".into(), caption),
            ("intermediate_preset".into(), self.preset_used()),
        ];
        extra.extend(more);
        extra.extend(render_path);
        extra.extend(pics.fields());
        self.emit(current, extra);
    }

    /// A check that was stopped, not failed: the run ends with its own kind and exit code, and says
    /// the delivery it had written is kept (#415).
    fn check_stopped(&self, err: &Value, doc: &Value, what: &str, output: &str, done: &[String]) {
        let kind = err["kind"].as_str().unwrap_or("");
        if kind != "timeout" && kind != "interrupted" {
            return;
        }
        let mut why = py_text(&err["message"]);
        if what == "check failed" {
            why = why.replace("; nothing was written", "");
        }
        let code = doc["exit_code"]
            .as_i64()
            .filter(|c| *c != 0 && what == "check failed")
            .or(err["exit_code"].as_i64().filter(|c| *c != 0))
            .unwrap_or(1);
        die_with(
            kind,
            format!("{what}: {why} ({})", self.kept_clause()),
            DieOpts {
                code: Some(code as i32),
                extra: vec![
                    ("stage".into(), json!("check")),
                    ("output".into(), json!(output)),
                    ("stages".into(), json!(done)),
                ],
                ..Default::default()
            },
        );
    }

    /// What the check stage found, said on stderr; whether it failed (or could not run).
    fn report_check(&self, check: &Value, label: &str, output: &str, done: &[String]) -> bool {
        if truthy(&check["failed"]) {
            let rows: Vec<String> = items(&check["checks"])
                .iter()
                .filter(|r| r["status"] == "FAIL")
                .map(|r| {
                    format!(
                        "{}={} ({})",
                        py_text(&r["check"]),
                        py_text(&r["value"]),
                        py_text(&r["fix"])
                    )
                })
                .collect();
            info(&format!(
                "check: {} FAIL — {}",
                check["failed"],
                rows.join("; ")
            ));
            return true;
        }
        let err = &check["error"];
        if truthy(err) || check["status"] == "failed" {
            self.check_stopped(err, check, "check failed", output, done);
            let said = if err.is_object() {
                &err["message"]
            } else {
                err
            };
            info(&format!(
                "check: could not run ffmpeg-skill check — {}",
                py_text(said)
            ));
            return true;
        }
        let advised = guidance_warns(check);
        info(&format!(
            "check: OK for {label}{}",
            if advised.is_empty() {
                String::new()
            } else {
                format!(
                    " — upload-limit guidance, the uploader checks the current limit: {}",
                    advised.join("; ")
                )
            }
        ));
        false
    }

    /// deliver_caption_srt(): the captions stage's generated SRT put at `target`, or None with a
    /// skip record when its times are not the delivery's (or the cache kept the video only).
    fn deliver_caption_srt(
        &mut self,
        target: Option<String>,
        made: Option<(String, String, bool)>,
        output: &str,
    ) -> Option<String> {
        let (target, (srt, video, cached)) = (target?, made?);
        if st().dry_run {
            info(&format!(
                "[dry-run] would deliver the captions' SRT as {target}"
            ));
            return Some(target);
        }
        let skip = |msg: String, reason: &str, trimmed: Option<Value>| {
            let mut data = vec![("reason", json!(reason)), ("path", json!(target))];
            if let Some(t) = trimmed {
                data.push(("trimmed", t));
            }
            record_skip(&msg, "caption_srt_not_delivered", data);
        };
        if cached || !Path::new(&srt).is_file() {
            skip("the captions stage's SRT is not delivered: the stage was served from --cache, which keeps its video only".into(), "cached", None);
            return None;
        }
        let mut trimmed = Some(self.last["trimmed"].clone()).filter(truthy);
        if trimmed.is_none() {
            let before = if Path::new(&video).is_file() {
                probe(&video, Role::Output)["duration"]
                    .as_f64()
                    .unwrap_or(0.0)
            } else {
                0.0
            };
            let after = probe(output, Role::Output)["duration"]
                .as_f64()
                .unwrap_or(0.0);
            if before != 0.0 && after != 0.0 && before - after > SRT_TRIM_TOLERANCE {
                trimmed = Some(json!({"from": round_to(before, 3), "to": round_to(after, 3)}));
            }
        }
        if let Some(t) = trimmed {
            skip(
                format!(
                    "the captions stage's SRT is not delivered: a later stage changed the timeline (the delivery was trimmed: {}), so its cue times are not the delivery's",
                    json_repr(&t)
                ),
                "timeline_changed",
                Some(t),
            );
            return None;
        }
        place_output(&srt, &target);
        self.delivered.push((target.clone(), true));
        st().delivered.push((target.clone(), true));
        info(&format!("delivered the captions' SRT as {target}"));
        Some(target)
    }
}
