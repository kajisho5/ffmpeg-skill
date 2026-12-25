//! A small clip of each join of a cut, to hear how it sounds before (or after) the cut is made.

use crate::cutting::join_from_source;
use crate::decision::truthy;
use crate::probe::{Role, probe};
use crate::round_to;
use crate::runner::{make_temp_dir, remove_temp_dir};
use crate::state::{die_with, info, st};
use serde_json::{Map, Value, json};

/// The clips' height at most, and how coarse they are.
pub const HEIGHT: i64 = 360;
const CRF: i64 = 30;

pub struct Audition {
    pub entry: Map<String, Value>,
    /// What is cut out of the source for it, one stretch or two.
    pub source: Vec<(f64, f64)>,
}

fn r3(x: f64) -> f64 {
    round_to(x, 3)
}

/// A text file staged beside its path and swapped in.
pub fn write_staged(path: &str, text: &str) {
    let tmp = crate::runner::sibling_temp(path, "text");
    if let Err(e) = crate::files::own(&tmp, crate::os::text_mode(text)) {
        let _ = std::fs::remove_file(&tmp);
        die_with(
            "output",
            format!("could not write {path}: {e}"),
            Default::default(),
        );
    }
    // under the map's lock, and only while it is the file the output check decided about
    let _lock = crate::runner::Lock::take(path);
    crate::bounds::refuse_changed_output(path, Some(&tmp));
    if let Err(e) = crate::files::put(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        die_with(
            "output",
            format!("could not write {path}: {e}"),
            Default::default(),
        );
    }
    crate::bounds::remember(path);
}

/// write_auditions(): each clip cut by the join the cut itself is made with, at `low` lines and
/// a fast encode, then measured; the index written last.
pub fn write_auditions(
    src: &str,
    cuts: &mut [Audition],
    index: &str,
    meta: &Value,
    low: Option<i64>,
    doc: &Map<String, Value>,
) {
    let codec = st().codec.take();
    let dry = st().dry_run;
    for c in cuts.iter_mut() {
        let clip = c.entry["clip"].as_str().unwrap().to_string();
        let tmp = make_temp_dir("ffskill_audition_");
        join_from_source(src, &c.source, &clip, meta, CRF, "ultrafast", &tmp, low);
        remove_temp_dir(&tmp);
        c.entry.insert(
            "clip_source".into(),
            json!(
                c.source
                    .iter()
                    .map(|(a, b)| json!([r3(*a), r3(*b)]))
                    .collect::<Vec<_>>()
            ),
        );
        if !dry {
            // a failed run leaves no part of the set it was writing
            st().temp_files.push(clip.clone());
            let r = probe(&clip, Role::Output);
            c.entry.insert("duration".into(), r["duration"].clone());
            c.entry.insert("audio".into(), json!(truthy(&r["audio"])));
        }
    }
    st().codec = codec;
    if !dry {
        let made: Vec<String> = cuts
            .iter()
            .map(|c| c.entry["clip"].as_str().unwrap().to_string())
            .collect();
        st().temp_files.retain(|p| !made.contains(p));
        let mut full = doc.clone();
        full.insert(
            "cuts".into(),
            json!(
                cuts.iter()
                    .map(|c| Value::Object(c.entry.clone()))
                    .collect::<Vec<_>>()
            ),
        );
        write_staged(index, &(crate::pretty(&Value::Object(full)) + "\n"));
        info(&format!(
            "wrote {} audition clip(s) and {index}",
            cuts.len()
        ));
    }
}
