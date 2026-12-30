//! Stateless JSON computations. No paths, subprocesses or models here.
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

mod audio;
mod color;
pub(super) use color::bake;
mod edl;
mod geometry;
mod graphics;
mod metrics;
mod otio;
mod quality;
mod selection;
mod speech;
mod text;
mod timeline;

type Answer = Result<Value, String>;
type Run = fn(&Value) -> Answer;

fn parse<T: DeserializeOwned>(doc: &Value) -> Result<T, String> {
    T::deserialize(doc).map_err(|e| e.to_string())
}

fn check(condition: bool, message: &str) -> Result<(), String> {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}

const OPS: &[(&str, &str, Run)] = &[
    (
        "nle-bridge/otio",
        "timeline (nle-bridge/timeline@1, optional legacy_file_urls) to export or otio (Timeline JSON) to import",
        otio::run,
    ),
    (
        "media-analysis/budget",
        "budget {timeout,max_analysis_calls,max_total_seconds}, elapsed (seconds per call), request_timeout",
        quality::budget,
    ),
    (
        "qc/word_sync",
        "cues [{index,start,end}], words [{start,end,position,...}]",
        quality::sync,
    ),
    (
        "qc/cuts",
        "expected, detected (seconds or null), fps, window_sec",
        quality::cuts,
    ),
    (
        "motion-graphics/lower_thirds",
        "text (CSV), video, output, fit_width; optional max_lines, min_scale, start, duration, gap",
        graphics::lower_thirds,
    ),
    (
        "transcription/select",
        "transcript, mode (remove or keep), words (inclusive ranges), segments, overlap (refuse or include)",
        selection::select,
    ),
    (
        "nle-bridge/diff",
        "before, after (export timelines with stable event IDs)",
        edl::diff,
    ),
    (
        "nle-bridge/import",
        "rate [n,d], start_frame, edl (AX cuts with clip, source and ID comments)",
        edl::import,
    ),
    (
        "nle-bridge/export",
        "title, rate [n,d], drop_frame, start_frame, events [{id,channel,name,path,source_in,record_in,record_out}]",
        edl::export,
    ),
    (
        "slide-sync/decide",
        "scores (page number to similarity), min_score, min_margin",
        metrics::decide,
    ),
    (
        "diarization/score",
        "reference, hypothesis [[start,end,speaker]], step. der is null without reference ticks, see reason",
        metrics::der,
    ),
    (
        "detection/cer",
        "reference, hypothesis (OCR text)",
        metrics::cer,
    ),
    (
        "detection/score",
        "truth, found (xywh boxes), threshold 0..1 inclusive, positive overlap required",
        metrics::boxes,
    ),
    (
        "color-grading/legal_lut",
        "profile (bt709, ebu-r103), knee, lut_size",
        color::legal_lut,
    ),
    (
        "subtitle/generate",
        "format (ttml, ebu-tt-d, srt, vtt, ass), id, language, cues [{id,start,end,text,style?,speaker?,ruby?}], optional max_width and legacy_codepoint_wrap, ASS width and height",
        text::generate,
    ),
    (
        "voice-enhance/blocks",
        "frames, rate, optional block_seconds",
        speech::blocks,
    ),
    (
        "dubbing/timing",
        "cues [{index,start,end,measured}], max_tempo, max_overrun",
        speech::timing,
    ),
    (
        "audio-production/fillers",
        "words, duration, pad, merge_gap, lexicon {presets,words,keep}",
        speech::fillers,
    ),
    (
        "video-editing/ripple",
        "rate, frames, job (cut --ripple document)",
        timeline::ripple,
    ),
    (
        "audio-production/match",
        "reference, target (Hz to dB or null), grid, max_gain_db, target_rate",
        audio::match_eq,
    ),
    (
        "color-grading/matrix",
        "reference, target (paired normalized RGB triplets)",
        color::matrix,
    ),
    (
        "motion-graphics/place",
        "canvas [w,h], size [w,h], margin, reserved [[x,y,w,h],...]",
        geometry::place,
    ),
    (
        "subtitle/ttml",
        "language, cues [{start_ms,end_ms,text},...]",
        text::ttml,
    ),
    (
        "thumbnail/crop",
        "source [w,h], output [w,h], focus [x,y,w,h]",
        geometry::crop,
    ),
    (
        "nle-bridge/conform",
        "events (ripple events), start_frame, end_frame",
        timeline::conform,
    ),
    (
        "slide-sync/chapters",
        "slides [{index,start,end},...], titles, min_chapter",
        timeline::chapters,
    ),
    (
        "media-analysis/highlights",
        "observations [{start,end,score,reason},...], budget_seconds",
        timeline::highlights,
    ),
    (
        "qc/streams",
        "input and optional output (probe documents)",
        quality::streams,
    ),
    (
        "transcription/find",
        "words [{start,end,text},...], query (whole words) or transcript(s), phrase, optional fuzzy and context",
        text::find,
    ),
    (
        "ingest/compare",
        "source and copy (relative path to SHA-256 hex)",
        quality::inventory,
    ),
    (
        "voice-enhance/check",
        "source and output ({samples,rate,channels}), tolerance_ms",
        audio::duration,
    ),
    (
        "detection/map",
        "source [w,h], model [w,h], boxes [[x,y,w,h],...] in letterboxed model pixels",
        geometry::map,
    ),
    (
        "diarization/assign",
        "words [{start,end,...},...], turns [{start,end,speaker_id},...], optional one_speaker_per_utterance for contiguous exclusive turns",
        text::assign,
    ),
    (
        "dubbing/fit",
        "start, end, take_seconds, cloned_voice, consent, disclosure",
        audio::fit,
    ),
    (
        "sound-design/cues",
        "duration, cues [{source,provenance,start,end},...]",
        timeline::cues,
    ),
    (
        "remotion-ffmpeg/frames",
        "fps [numerator,denominator], intervals_ms [[start,end],...]",
        timeline::frames,
    ),
    (
        "hyperframes/verify",
        "expected and measured ({width,height,fps,alpha,audio})",
        quality::render,
    ),
];

pub(super) fn lookup(name: &str) -> Option<(&'static str, Run)> {
    OPS.iter().find(|t| t.0 == name).map(|t| (t.1, t.2))
}
pub(super) fn catalog() -> Value {
    Value::Array(
        OPS.iter()
            .map(|t| json!({"name":t.0,"input":t.1}))
            .collect(),
    )
}
