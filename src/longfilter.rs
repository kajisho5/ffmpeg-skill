//! runner.long_filters_in_files(): a filter graph too long for a command line is handed to ffmpeg
//! in a file. Linux refuses one argument over 128 KiB and Windows a whole command over 32767
//! characters, and a graph grows with the items it is built from (scenes, cues, clips). The
//! command a run records and prints keeps the graph inline.

use crate::os::{LONG_FILTER_CHARS, mkstemp};

/// The files a command's graphs were moved to, removed when it has ended.
#[derive(Default)]
pub struct Files(Vec<String>);

impl Drop for Files {
    fn drop(&mut self) {
        for f in &self.0 {
            let _ = std::fs::remove_file(f);
        }
    }
}

/// The option that reads `option`'s value from a file: `-/OPTION` from FFmpeg 7.0, a `_script`
/// spelling before it. None for an option that holds no graph.
fn file_option(option: &str) -> Option<String> {
    let spec = match option {
        "-filter_complex" | "-lavfi" => None,
        "-vf" => Some(":v"),
        "-af" => Some(":a"),
        o => Some(
            o.strip_prefix("-filter")
                .filter(|s| s.is_empty() || (s.starts_with(':') && s.len() > 1))?,
        ),
    };
    let slash = crate::runner::ffmpeg_version() >= (7, 0);
    Some(match (spec, slash) {
        (None, true) => "-/filter_complex".into(),
        (None, false) => "-filter_complex_script".into(),
        (Some(s), true) => format!("-/filter{s}"),
        (Some(s), false) => format!("-filter_script{s}"),
    })
}

/// An ffmpeg command with every graph longer than this system takes in a file of its own.
pub fn in_files(cmd: &[String]) -> (Vec<String>, Files) {
    let mut out = cmd.to_vec();
    let mut files = Files(vec![]);
    for i in 1..cmd.len().saturating_sub(1) {
        if cmd[i + 1].len() > LONG_FILTER_CHARS
            && cmd[i + 1].chars().count() > LONG_FILTER_CHARS
            && let Some(option) = file_option(&cmd[i])
            && let Ok(path) = mkstemp("ffmpeg-skill-graph-", ".txt")
        {
            files.0.push(path.clone());
            if crate::files::own(&path, crate::os::text_mode(&cmd[i + 1])).is_ok() {
                (out[i], out[i + 1]) = (option, path);
            }
        }
    }
    (out, files)
}
