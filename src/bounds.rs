//! Where a run may read and write, and which files are its own (ffmpeg-skill's runner):
//! $FFMPEG_SKILL_ROOTS bounds every input and output; a step of a batch also writes inside the
//! batch's own directories only (_FFMPEG_SKILL_WRITE_ROOTS, one list per batch, outer first).
//! _FFMPEG_SKILL_OWNED names what the batch running this step delivered before, which the step may
//! replace while it is unchanged, and where the step reports what it wrote. And the record an
//! output check leaves, compared again right before the file is replaced (refuse_changed_output).

use crate::os::{DEVNULL, LIST_SEP, SEP, getcwd, isabs, normcase, path_join};
use crate::py::repr;
use crate::runner::{abspath, basename, dirname, realpath, temp_root};
use crate::stagecache::owned_identity;
use crate::state::{die, refuse, st};
use serde_json::{Map, Value, json};
use std::sync::{LazyLock, Mutex};

pub const ROOTS_ENV: &str = "FFMPEG_SKILL_ROOTS";
pub const WRITE_ROOTS_ENV: &str = "_FFMPEG_SKILL_WRITE_ROOTS";
pub const OWNED_ENV: &str = "_FFMPEG_SKILL_OWNED";

/// (resolved path, roots, entries) of a path that is not inside the allowed directories.
type Outside = (String, Vec<String>, Vec<String>);

fn under(real: &str, root: &str) -> bool {
    real == root || real.starts_with(&format!("{}{SEP}", root.trim_end_matches(SEP)))
}

fn is_stream(p: &str) -> bool {
    p == "-"
        || p == DEVNULL
        || p.strip_prefix("pipe:")
            .is_some_and(|d| d.chars().all(|c| c.is_ascii_digit()))
}

/// os.path.join(os.getcwd(), p), not normalised
pub fn as_file(p: &str) -> String {
    path_join(&getcwd(), p)
}

/// runner.outside_roots(path, what, entries)
pub fn outside_roots(path: &str, output: bool, entries: Option<Vec<String>>) -> Option<Outside> {
    let entries = match entries {
        Some(e) => e,
        None => {
            let raw = std::env::var(ROOTS_ENV).unwrap_or_default();
            if raw.trim().is_empty() {
                return None;
            }
            raw.split(LIST_SEP)
                .filter(|e| !e.trim().is_empty())
                .map(str::to_string)
                .collect()
        }
    };
    if is_stream(path) {
        return None;
    }
    let roots: Vec<String> = entries
        .iter()
        .filter(|e| isabs(e))
        .map(|e| normcase(&realpath(e)))
        .collect();
    let mut allowed = roots.clone();
    allowed.push(normcase(&realpath(&temp_root())));
    let mut names = vec![path.to_string()];
    if output {
        // what stands before each "..", the lexical form and the folder the name is in are where a
        // directory, a lock or a staging file goes, so each is held to the roots too
        let full = as_file(path).replace('/', &SEP.to_string());
        let or_root = |s: String| if s.is_empty() { SEP.to_string() } else { s };
        let parts: Vec<&str> = full.split(SEP).collect();
        names.push(or_root(dirname(&full)));
        if parts.contains(&"..") {
            for (i, part) in parts.iter().enumerate() {
                if *part == ".." {
                    names.push(or_root(parts[..i].join(&SEP.to_string())));
                }
            }
            names.push(abspath(&full));
        }
    }
    names
        .iter()
        .map(|n| normcase(&realpath(n)))
        .find(|real| !allowed.iter().any(|r| under(real, r)))
        .map(|real| (real, roots, entries))
}

/// The directories of every batch this process runs under, outer first. A value that does not read
/// allows nothing: the reference ends in a traceback there.
pub fn batch_groups() -> Vec<Vec<String>> {
    let raw = std::env::var(WRITE_ROOTS_ENV).unwrap_or_default();
    if raw.is_empty() {
        return vec![];
    }
    serde_json::from_str(&raw).unwrap_or_else(|_| {
        die(format!(
            "${WRITE_ROOTS_ENV} is not a list of lists of folders"
        ))
    })
}

/// runner.outside_batch(path)
pub fn outside_batch(path: &str) -> Option<Outside> {
    batch_groups()
        .into_iter()
        .find_map(|group| outside_roots(path, true, Some(group)))
}

/// runner.refuse_outside_roots(path, what) as (error.reason, message, error.details), None when the
/// path is inside.
pub fn outside_refusal(path: &str, output: bool) -> Option<(&'static str, String, Value)> {
    if output && let Some((real, roots, _)) = outside_batch(path) {
        return Some((
            "output_outside_batch",
            format!(
                "output {} resolves to {}, outside the batch's own directories ({}); a recipe step writes beside its source ({{in}}.srt), to {{out}}, or under output_dir",
                repr(path),
                repr(&real),
                roots.join(&LIST_SEP.to_string())
            ),
            json!({"path": path, "resolved": real, "roots": roots}),
        ));
    }
    let (real, roots, entries) = outside_roots(path, output, None)?;
    let ignored: Vec<&String> = entries.iter().filter(|e| !isabs(e)).collect();
    Some((
        "path_outside_roots",
        format!(
            "{} {} resolves to {}, outside the directories {ROOTS_ENV} allows ({}); move the file under one of them or add its directory to the variable",
            if output { "output" } else { "input" },
            repr(path),
            repr(&real),
            if roots.is_empty() {
                "none".to_string()
            } else {
                roots.join(&LIST_SEP.to_string())
            }
        ),
        json!({"path": path, "resolved": real, "roots": roots, "ignored": ignored}),
    ))
}

fn refuse_outside(path: &str, output: bool) {
    if let Some((reason, msg, details)) = outside_refusal(path, output) {
        refuse("input", reason, msg, None, details);
    }
}

/// Every file a run reads comes by here first.
pub fn refuse_input_outside(path: &str) {
    refuse_outside(path, false);
    crate::cache::noticed(path);
}

/// May this be written? For one of several places where the next will do as well.
pub fn allowed(path: &str) -> bool {
    outside_refusal(path, true).is_none()
}

pub fn refuse_output_outside(path: &str) {
    refuse_outside(path, true)
}

// ---- files a batch delivered -------------------------------------------------------------------

static OWNED: LazyLock<Value> = LazyLock::new(|| {
    std::env::var(OWNED_ENV)
        .ok()
        .filter(|p| !p.is_empty())
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null)
});

#[derive(Default)]
struct Report {
    targets: Vec<String>,
    committed: Map<String, Value>,
}

static REPORT: LazyLock<Mutex<Report>> = LazyLock::new(Mutex::default);

/// runner.owned_replaceable(path): the batch running this step delivered it, and it is unchanged.
pub fn owned_replaceable(path: &str) -> bool {
    let real = realpath(path);
    let expected = &OWNED["replaceable"][&real];
    expected.is_object() && owned_identity(&real).as_ref() == Some(expected)
}

fn write_report(dir: &str, r: &Report) {
    let doc = json!({"targets": r.targets, "committed": r.committed});
    let _ = crate::files::whole_text(
        &path_join(dir, &format!("{}.json", std::process::id())),
        &crate::compact(&doc),
    );
}

/// runner.report_owned_targets(paths): the paths this step passed the output check for.
pub fn report_owned_targets(paths: &[String]) {
    let Some(dir) = OWNED["report"].as_str().filter(|d| !d.is_empty()) else {
        return;
    };
    let mut r = REPORT.lock().unwrap_or_else(|e| e.into_inner());
    for p in paths.iter().filter(|p| !p.is_empty()) {
        let real = realpath(p);
        if !r.targets.contains(&real) {
            r.targets.push(real);
        }
    }
    write_report(dir, &r);
}

/// runner.report_committed(path): what `path` is right after this step wrote it.
fn report_committed(path: &str) {
    let Some(dir) = OWNED["report"].as_str().filter(|d| !d.is_empty()) else {
        return;
    };
    let real = realpath(path);
    let mut r = REPORT.lock().unwrap_or_else(|e| e.into_inner());
    if r.targets.contains(&real)
        && let Some(id) = owned_identity(&real)
    {
        r.committed.insert(real, id);
        write_report(dir, &r);
    }
}

// ---- an output that changed since it was checked -----------------------------------------------

/// What was at a path: None when nothing, else (owned_identity, is a symlink).
pub type Found = Option<(Option<Value>, bool)>;

fn parent_of(path: &str) -> String {
    realpath(&dirname(&abspath(path)))
}

fn key_of(path: &str) -> String {
    let full = abspath(path);
    let d = realpath(&dirname(&full));
    path_join(&d, &basename(&full))
}

fn found_at(path: &str) -> Found {
    let m = std::fs::symlink_metadata(path).ok()?;
    Some((owned_identity(path), m.is_symlink()))
}

fn record(path: &str, state: Found) {
    let entry = (parent_of(path), state);
    let key = key_of(path);
    let known: Vec<String> = {
        let mut s = st();
        s.checked.insert(key.clone(), entry.clone());
        s.checked.insert(abspath(path), entry.clone());
        s.checked
            .iter()
            .filter(|(k, v)| **k != key && v.0 == entry.0)
            .map(|(k, _)| k.clone())
            .collect()
    };
    for named in known {
        if key_of(&named) == key {
            st().checked.insert(named, entry.clone());
        }
    }
}

/// refuse_existing_outputs()'s record of what its decision was about.
pub fn record_checked(path: &str, exists: bool) {
    record(path, if exists { found_at(path) } else { None });
}

/// runner._remember_output(): `path` is this run's own, with the identity it has now.
pub fn remember(path: &str) {
    let real = realpath(path);
    st().written.insert(real);
    record(path, found_at(path));
    report_committed(path);
}

/// Whether what is at `path` is what this run last saw or wrote there.
pub fn is_as_left(path: &str) -> bool {
    let known = st().checked.get(&key_of(path)).cloned();
    known.is_none_or(|(_, then)| found_at(path) == then)
}

/// runner.refuse_changed_output(path, cleanup): under the output's lock, right before `path` is
/// replaced: refused when it is not what the output check decided about. `tmp`: removed then.
pub fn refuse_changed_output(path: &str, tmp: Option<&str>) {
    if path.is_empty() || path.starts_with('-') || path.starts_with("pipe:") || st().overwrite {
        return;
    }
    let named = abspath(path);
    let recorded = {
        let key = key_of(path);
        let s = st();
        s.checked.get(&named).or(s.checked.get(&key)).cloned()
    };
    let Some((parent_then, expected)) = recorded else {
        return;
    };
    let (parent_now, now) = (parent_of(path), found_at(path));
    if now == expected && parent_now == parent_then {
        return;
    }
    if let Some(t) = tmp {
        let _ = std::fs::remove_file(t);
    }
    let why = if parent_now != parent_then {
        format!(
            "is now in another directory ({}, checked in {}): a directory link on its path was changed during the run",
            repr(&parent_now),
            repr(&parent_then)
        )
    } else if expected.is_none() {
        "did not exist when the run checked it and another process created it during the run".into()
    } else if now.is_none() {
        "was removed or replaced by something that is not a regular file during the run".into()
    } else {
        "changed during the run (another process wrote or replaced it after the output check)"
            .into()
    };
    let shown = |f: &Found| match f {
        None => Value::Null,
        Some((id, link)) => json!([id, link]),
    };
    refuse(
        "input",
        "output_exists",
        format!(
            "refusing to replace {}: it {why}; the new output was not put there. Pass --overwrite to replace it anyway, or choose another -o path",
            repr(path)
        ),
        Some("pass --overwrite, or choose another -o path".into()),
        json!({"outputs": [{"path": path, "resolved": realpath(path), "changed_during_run": true,
            "expected": shown(&expected), "found": shown(&now)}]}),
    );
}
