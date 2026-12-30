//! Optional local engines. A project or installed worker can execute code,
//! so these entry points are deliberately absent from MCP and restricted hosts.
use super::media::{Stage, tool};
use ffskill::{bounds, files, os, runner};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{env, fs};
mod ocr;
mod render;
mod takes;
mod workers;
pub(crate) use workers::diarization_turns;
type Answer = Result<Value, String>;
pub(super) struct Problem {
    pub kind: &'static str,
    pub message: String,
}
type Outcome = Result<Value, Problem>;
impl Problem {
    fn dependency(message: impl Into<String>) -> Self {
        Self {
            kind: "dependency",
            message: message.into(),
        }
    }
    fn execution(message: impl Into<String>) -> Self {
        Self {
            kind: "execution",
            message: message.into(),
        }
    }
    fn verification(message: impl Into<String>) -> Self {
        Self {
            kind: "verification",
            message: message.into(),
        }
    }
}
impl From<String> for Problem {
    fn from(message: String) -> Self {
        Self {
            kind: "input",
            message,
        }
    }
}
impl From<&str> for Problem {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}
fn media_problem(kind: &str, msg: String, output: bool) -> Problem {
    match kind {
        "dependency" | "missing_tool" => Problem::dependency(msg),
        "verification" => Problem::verification(msg),
        _ if output => Problem::verification(msg),
        "input" | "usage" => msg.into(),
        _ => Problem::execution(msg),
    }
}

fn input_media(name: &str, args: &[String]) -> Outcome {
    super::media::tool_with_kind(name, args).map_err(|(kind, msg)| media_problem(&kind, msg, false))
}

fn probe_result(path: &str) -> Outcome {
    regular(path).map_err(Problem::verification)?;
    super::media::tool_with_kind("probe", &[path.to_owned()])
        .map_err(|(kind, msg)| media_problem(&kind, msg, true))
}

fn required(name: &str) -> Result<String, Problem> {
    os::which(name).ok_or_else(|| Problem::dependency(format!("missing {name} on PATH")))
}

const WORKERS: [&str; 6] = [
    "detection",
    "transcription",
    "diarization",
    "voice-enhance",
    "dubbing",
    "sound-design",
];
pub(super) fn catalog() -> Value {
    let mut v = json!({
      "video-editing/takes":"Local CLI. actions: prepare (directory or sources), listen (input), pack (transcripts or directory), grades (optional input), timeline (input, start, end), plan/export/render (edl path, render requires approved). Optional workers on prepare/render. See docs/takes.md.",
      "remotion-ffmpeg/render":"project, composition, timeline, output, width, height, fps, frames, alpha, audio; optional workers, options, overlay, font, frame, codec, crf, fast, frame_range (inclusive)",
      "hyperframes/render":"project, output, width, height, fps, frames, alpha, audio; optional workers",
      "detection/ocr":"input, lang, optional at (seconds array), psm, level, min_score, vertical, analysis_width; Tesseract"
    });
    for domain in WORKERS {
        v[format!("{domain}/infer")] = json!(
            "engine_id, request (installed offline engine protocol); dubbing requires consent and disclosure"
        );
    }
    v["sound-design/infer"] =
        json!("engine_id, request; EzAudio requires acknowledge_ezaudio_training_data");
    v
}
pub(super) fn contains(name: &str) -> bool {
    matches!(
        name,
        "remotion-ffmpeg/render" | "hyperframes/render" | "detection/ocr" | "video-editing/takes"
    ) || name
        .strip_suffix("/infer")
        .is_some_and(|d| WORKERS.contains(&d))
}
pub(super) fn run(name: &str, v: &Value) -> Outcome {
    if [
        bounds::ROOTS_ENV,
        bounds::WRITE_ROOTS_ENV,
        bounds::OWNED_ENV,
    ]
    .iter()
    .any(|k| env::var_os(k).is_some())
    {
        return Err("external engines cannot enforce root restrictions".into());
    }
    match name {
        "detection/ocr" => ocr::run(v),
        "video-editing/takes" => takes::run(v).map_err(Into::into),
        "remotion-ffmpeg/render" | "hyperframes/render" => render::run(name, v),
        _ => workers::run(name.trim_end_matches("/infer"), v),
    }
}
fn decode<T: serde::de::DeserializeOwned>(v: &Value) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|e| e.to_string())
}
fn regular(path: &str) -> Result<(), String> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.len() > 0) {
        return Err(format!("expected nonempty regular file at {path}"));
    }
    Ok(())
}
fn destination(path: &str, ext: &str) -> Result<String, String> {
    let dst = os::abspath(path);
    if os::ext_of(&dst).to_ascii_lowercase() != ext || fs::symlink_metadata(&dst).is_ok() {
        return Err(format!("expected a new {ext} file at {dst}"));
    }
    Ok(dst)
}

#[cfg(test)]
mod error_tests {
    use super::*;
    #[test]
    fn unsupported_ffmpeg_is_a_dependency_on_both_sides_of_a_render() {
        for output in [false, true] {
            assert_eq!(
                media_problem("missing_tool", "unsupported version".into(), output).kind,
                "dependency"
            );
            assert_eq!(
                media_problem("input", "bad media".into(), output).kind,
                if output { "verification" } else { "input" }
            );
        }
    }
}
