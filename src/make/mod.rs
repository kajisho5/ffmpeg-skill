//! `make`: whole jobs in one call. A job looks at and listens to the source, decides what an editor
//! would, does all of it from the one source, and checks what it made.

pub(crate) mod captions;
pub(crate) mod checks;
mod choices;
pub(crate) mod clean;
pub(crate) mod facts;
pub(crate) mod graph;
pub(crate) mod level;
pub mod page;
mod picture;
mod pieces;
mod question;
pub mod record;
pub(crate) mod render;
mod script;
mod server;
mod short;
pub(crate) mod sound;
pub(crate) mod source;
mod terms;

use ffskill::args::{argv, refused, set_call};
pub(crate) use ffskill::state::going_on;
pub(crate) use ffskill::{cache, listen};

const JOBS: &[(&str, &str)] = &[(
    "short",
    "someone talking, as a vertical clip: pauses and ums out, the face kept in the frame, captions on the words, loudness set",
)];

pub fn main() {
    let mut words = argv();
    let job = (!words.is_empty()).then(|| words.remove(0));
    let list = || {
        let mut t = String::from("usage: ffmpeg-skill make JOB INPUT [options]\n\njobs:\n");
        for (n, what) in JOBS {
            t.push_str(&format!("  {n:8} {what}\n"));
        }
        t.push_str("\n`ffmpeg-skill make JOB --help` lists a job's options.");
        t
    };
    match job.as_deref() {
        Some("short") => {
            set_call("make short", words);
            short::main();
        }
        Some("-h" | "--help") => println!("{}", list()),
        None => {
            eprintln!("{}", list());
            std::process::exit(2);
        }
        Some(other) => {
            let near =
                ffskill::brand::close_match(other, &JOBS.iter().map(|j| j.0).collect::<Vec<_>>());
            let near = near.map_or(String::new(), |n| format!("; did you mean {n}?"));
            let jobs = JOBS.iter().map(|(n, what)| format!("make {n}: {what}"));
            refused(
                &format!("make has no job {other:?}{near}"),
                &jobs.collect::<Vec<_>>(),
                None,
            );
        }
    }
}

/// That subtitles the picture had are outside the frame, and what of the picture went with them.
pub(crate) fn left_out((top, bottom): (f64, f64)) -> String {
    format!(
        "left the old subtitles out (the {} {:.0}%)",
        if top == 0.0 { "lowest" } else { "upper" },
        100.0 * (1.0 - bottom + top)
    )
}

/// What the checks say in one phrase.
pub(crate) fn verdict(all: usize, odd: usize) -> String {
    match (all, odd) {
        (1, 0) => "checked".into(),
        (2, 0) => "both checks passed".into(),
        (n, 0) => format!("all {n} checks passed"),
        (n, k) => format!("{k} of {n} checks did not pass"),
    }
}

/// The edit --edit gives: a file, or the JSON itself, which is short enough to stand in the call.
pub(crate) fn edit_in(given: &str) -> editing::edit::Edit {
    let read = if given.trim_start().starts_with('{') {
        Ok(given.to_string())
    } else {
        ffskill::bounds::refuse_input_outside(given);
        std::fs::read_to_string(given).map_err(|e| e.to_string())
    };
    read.and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))
        .and_then(|v| editing::edit::Edit::from_json(&v))
        .unwrap_or_else(|e| ffskill::state::die(format!("--edit {given}: {e}")))
}

/// `talk_short.mp4` for `talk.mov`.
pub fn output_for(input: &str, edit: &editing::edit::Edit) -> String {
    let suffix = match edit.frame_name() {
        "9:16" => "short".to_string(),
        f => f.replace(':', "x"),
    };
    format!("{}_{suffix}.mp4", ffskill::captions::splitext_root(input))
}

#[cfg(test)]
mod tests {
    use editing::edit::Edit;

    #[test]
    fn a_clip_is_named_after_its_source_and_its_shape() {
        let e = Edit {
            frame: Some("1:1".into()),
            ..Edit::default()
        };
        assert_eq!(super::output_for("a/talk.mov", &e), "a/talk_1x1.mp4");
        assert_eq!(
            super::output_for("talk.mov", &Edit::default()),
            "talk_short.mp4"
        );
    }
}
