//! What batch reads before an item runs (ffmpeg-skill's batch.py): the recipe and its refusals, the
//! files its glob matches (pathlib's glob, letters in either case), each item's output name, and
//! the parts of the cache key, which are the reference's own so one cache serves both.

use crate::brand::{close_match, type_name};
use crate::decision::truthy;
use crate::fitting::json_repr;
use crate::os::{
    HERE, SEP, isabs, path_join, path_key, path_name, path_parent, path_stem, path_suffix,
};
use crate::probe::MEDIA_EXT;
use crate::project::{brand_asset_files, input_files, repr60, under};
use crate::py::repr;
use crate::pyjson::{dumps_sorted_ascii, os_error, parse_json};
use crate::runner::{dirname, realpath};
use crate::stage::py_text;
use crate::stagecache::{file_key, sha1_hex};
use crate::state::{die, die_hint, note, st, warn};
use serde_json::{Value, json};
use std::path::Path;

pub const TOOL: &str = "batch";

const STRINGS: [&str; 5] = ["glob", "project", "output_dir", "suffix", "ext"];
const KEYS: [&str; 7] = [
    "glob",
    "project",
    "output_dir",
    "suffix",
    "ext",
    "clip_key",
    "steps",
];

/// check_recipe_types(recipe)
pub fn check_types(recipe: &Value) {
    let empty = serde_json::Map::new();
    for key in recipe.as_object().unwrap_or(&empty).keys() {
        if !KEYS.contains(&key.as_str()) {
            let mut valid = KEYS.to_vec();
            valid.sort();
            die(format!(
                "recipe: unknown key {}{}",
                repr(key),
                match close_match(key, &KEYS) {
                    Some(n) => format!(" (did you mean {}?)", repr(&n)),
                    None => format!(" (valid keys: {})", valid.join(", ")),
                }
            ));
        }
    }
    for key in STRINGS {
        let v = &recipe[key];
        if !v.is_null() && !v.is_string() {
            die(format!(
                "recipe \"{key}\" must be a string, got {} {}",
                type_name(v),
                repr60(v)
            ));
        }
    }
    for key in ["suffix", "ext"] {
        if recipe[key]
            .as_str()
            .is_some_and(|s| s.contains(['/', '\\', '\0']))
        {
            die(format!(
                "recipe \"{key}\" {} is a part of the output file name, not a path: it cannot hold a path separator -- set \"output_dir\" to choose the folder",
                json_repr(&recipe[key])
            ));
        }
    }
    if let Some(g) = recipe["glob"].as_str()
        && g.starts_with(['/', '\\'])
    {
        die(format!(
            "recipe \"glob\" {} is an absolute path: it matches names inside the batch folder, e.g. \"*.mp4\" or \"sub/*.mov\"",
            repr(g)
        ));
    }
    if clip_index(recipe).is_none() {
        die(format!(
            "recipe \"clip_key\" must be a clip index (0, 1, ...), got {}",
            repr60(&recipe["clip_key"])
        ));
    }
    let steps = &recipe["steps"];
    if !steps.is_null() && !steps.is_array() {
        die(format!(
            "recipe \"steps\" must be a list of steps, each [\"tool\", args...], got {}",
            type_name(steps)
        ));
    }
    for (i, step) in steps.as_array().into_iter().flatten().enumerate() {
        if !step.as_array().is_some_and(|s| !s.is_empty()) {
            die(format!(
                "recipe step {i} must be a list [\"tool\", args...], got {} {}",
                type_name(step),
                repr60(step)
            ));
        }
    }
}

/// int(recipe["clip_key"]) (None: 0), None for a value that is no index.
pub fn clip_index(recipe: &Value) -> Option<usize> {
    let n = match &recipe["clip_key"] {
        Value::Null => 0,
        Value::Number(n) if !n.is_f64() => n.as_i64()?,
        Value::String(s) => i64::try_from(crate::state::parse_py_int(s)?).ok()?,
        _ => return None,
    };
    if n > 10_000 {
        die(format!(
            "recipe.clip_key {n}: no project holds that many clips"
        ));
    }
    usize::try_from(n).ok()
}

pub fn has_project(recipe: &Value) -> bool {
    truthy(&recipe["project"])
}

pub fn steps(recipe: &Value) -> &[Value] {
    recipe["steps"].as_array().map_or(&[], Vec::as_slice)
}

/// Whether a step names {out}: check.py and probe.py do not.
pub fn step_writes(step: &Value) -> bool {
    step.as_array()
        .is_some_and(|s| s.iter().skip(1).any(|a| py_text(a).contains("{out}")))
}

/// A recipe that measures each file and writes none.
pub fn writes_nothing(recipe: &Value) -> bool {
    !has_project(recipe) && !steps(recipe).iter().any(step_writes)
}

/// Whether a step names where it writes itself, with a path that is not {out}.
pub fn names_output(step: &Value) -> bool {
    step.as_array().into_iter().flatten().skip(1).any(|t| {
        let t = py_text(t);
        t == "-o"
            || t == "--output"
            || t.starts_with("--output=")
            || (t.starts_with("-o") && t.chars().count() > 2)
    })
}

/// The extension of an item's intermediate files.
pub fn intermediate_ext(src: &str) -> String {
    let e = path_suffix(src);
    if [".wav", ".mp3", ".m4a", ".flac"].contains(&e.to_lowercase().as_str()) {
        e.trim_start_matches('.').into()
    } else {
        "mp4".into()
    }
}

pub fn final_path(src: &str, recipe: &Value, outdir: &str) -> String {
    let suffix = match recipe.get("suffix") {
        None => "_out".to_string(),
        Some(v) => py_text(v),
    };
    let ext = path_suffix(src);
    let named = recipe["ext"].as_str().filter(|e| !e.is_empty());
    let last = steps(recipe).last();
    let ext = match named {
        Some(e) => e.to_string(),
        // the last step writes nothing: what is delivered is an intermediate
        None if !has_project(recipe)
            && last.is_some_and(|s| !step_writes(s))
            && !writes_nothing(recipe) =>
        {
            intermediate_ext(src)
        }
        // containers that cannot hold what the steps re-encode to (x264/AAC): named .mp4
        None if [
            ".webm", ".mpg", ".mpeg", ".vob", ".flv", ".ogv", ".dv", ".y4m",
        ]
        .contains(&ext.to_lowercase().as_str()) =>
        {
            "mp4".into()
        }
        None => match ext.trim_start_matches('.') {
            "" => "mp4".into(),
            e => e.into(),
        },
    };
    path_join(outdir, &format!("{}{suffix}.{ext}", path_stem(src)))
}

// ---- the glob ----------------------------------------------------------------------------------

/// caseless_glob(pattern): every letter outside a [...] class in either case.
fn caseless(pattern: &str) -> String {
    let c: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let (mut in_class, mut first) = (false, 0);
    for (i, &ch) in c.iter().enumerate() {
        if in_class {
            out.push(ch);
            if ch == ']' && i > first {
                in_class = false;
            }
        } else if ch == '[' {
            first = if c.get(i + 1) == Some(&'!') {
                i + 2
            } else {
                i + 1
            };
            in_class = c.iter().skip(first + 1).any(|x| *x == ']');
            out.push_str(if in_class { "[" } else { "[[]" });
        } else if ch.is_alphabetic() && !ch.to_lowercase().eq(ch.to_uppercase()) {
            out.push('[');
            out.extend(ch.to_lowercase());
            out.extend(ch.to_uppercase());
            out.push(']');
        } else {
            out.push(ch);
        }
    }
    out
}

enum Piece {
    Star,
    Any,
    Char(char),
    /// negated, the ranges
    Set(bool, Vec<(char, char)>),
}

/// fnmatch.translate(pattern), as pieces.
fn pieces(pattern: &str) -> Vec<Piece> {
    let p: Vec<char> = pattern.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < p.len() {
        let c = p[i];
        i += 1;
        match c {
            '*' => out.push(Piece::Star),
            '?' => out.push(Piece::Any),
            '[' => {
                let mut j = i;
                if p.get(j) == Some(&'!') {
                    j += 1;
                }
                if p.get(j) == Some(&']') {
                    j += 1;
                }
                while j < p.len() && p[j] != ']' {
                    j += 1;
                }
                if j >= p.len() {
                    out.push(Piece::Char('['));
                    continue;
                }
                let negate = p[i] == '!';
                let set = &p[if negate { i + 1 } else { i }..j];
                i = j + 1;
                let mut ranges = vec![];
                let mut q = 0;
                while q < set.len() {
                    if q + 2 < set.len() && set[q + 1] == '-' {
                        // an empty range (z-a) matches nothing
                        ranges.push((set[q], set[q + 2]));
                        q += 3;
                    } else {
                        ranges.push((set[q], set[q]));
                        q += 1;
                    }
                }
                out.push(Piece::Set(negate, ranges));
            }
            c => out.push(Piece::Char(c)),
        }
    }
    out
}

fn matches(name: &[char], pat: &[Piece]) -> bool {
    match pat.first() {
        None => name.is_empty(),
        Some(Piece::Star) => (0..=name.len()).any(|i| matches(&name[i..], &pat[1..])),
        Some(one) => {
            let Some(&c) = name.first() else {
                return false;
            };
            let hit = match one {
                Piece::Char(x) => *x == c,
                Piece::Set(negate, r) => {
                    let within = |c: char| r.iter().any(|(a, b)| *a <= c && c <= *b);
                    // names on Windows are the same in either case
                    let other = || c.to_lowercase().chain(c.to_uppercase()).any(within);
                    (within(c) || cfg!(windows) && other()) != *negate
                }
                _ => true,
            };
            hit && matches(&name[1..], &pat[1..])
        }
    }
}

fn entries(dir: &str) -> Vec<String> {
    match std::fs::read_dir(dir) {
        Ok(d) => d
            .flatten()
            .filter_map(|e| match e.file_name().into_string() {
                Ok(n) => Some(n),
                Err(n) => {
                    let shown = n.to_string_lossy();
                    note(format!("{shown}: left out, a name that is no text"));
                    None
                }
            })
            .collect(),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => vec![],
        Err(e) => die(format!("the folder cannot be read: {}", os_error(&e, dir))),
    }
}

/// The paths under `at` that match the pattern's parts; `**` alone is any number of folders.
fn select(at: &str, parts: &[&str]) -> Vec<String> {
    let Some((part, rest)) = parts.split_first() else {
        return vec![at.to_string()];
    };
    let is_dir = |p: &str| Path::new(p).is_dir();
    let child = |name: &str| path_join(at, name);
    let mut out = vec![];
    if part.is_empty() {
        return vec![at.to_string()];
    }
    if *part == "**" {
        fn dirs(at: &str, out: &mut Vec<String>) {
            out.push(at.to_string());
            for name in entries(at) {
                let p = path_join(at, &name);
                if std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir()) {
                    dirs(&p, out);
                }
            }
        }
        let mut starts = vec![];
        dirs(at, &mut starts);
        let mut seen = std::collections::HashSet::new();
        for d in starts {
            for p in select(&d, rest) {
                if seen.insert(p.clone()) {
                    out.push(p);
                }
            }
        }
    } else if part.contains(['*', '?', '[']) {
        let pat = pieces(part);
        for name in entries(at) {
            let p = child(&name);
            if (rest.is_empty() || is_dir(&p)) && matches(&name.chars().collect::<Vec<_>>(), &pat) {
                out.extend(select(&p, rest));
            }
        }
    } else {
        let p = child(part);
        let there = if rest.is_empty() {
            Path::new(&p).exists()
        } else {
            is_dir(&p)
        };
        if there {
            out.extend(select(&p, rest));
        }
    }
    out
}

/// The media files of `folder` the recipe's glob matches, stills and what is under `outdir` left
/// out, in the order of their path's parts.
/// Second: the names of the other files the glob matches, hidden ones aside.
pub fn scan(folder: &str, pattern: &str, outdir: &str) -> (Vec<String>, Vec<String>) {
    let glob = caseless(pattern);
    let mut parts: Vec<&str> = glob
        .split(|c| HERE.is_sep(c))
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    if parts.is_empty() {
        die(format!(
            "\"glob\" names no file: {}",
            crate::py::repr(pattern)
        ));
    }
    if glob.ends_with(|c| HERE.is_sep(c)) {
        parts.push("");
    }
    if parts.last() == Some(&"**") {
        parts.push("*"); // everything below, not the folders alone
    }
    if !Path::new(folder).is_dir() {
        return (vec![], vec![]);
    }
    let mut matched: Vec<String> = select(folder, &parts)
        .into_iter()
        .filter(|p| {
            Path::new(p).is_file()
                && !p.starts_with(&format!("{}{SEP}", outdir.trim_end_matches(SEP)))
        })
        .collect();
    matched.sort_by_key(|p| path_key(p));
    let (files, others): (Vec<String>, Vec<String>) = matched.into_iter().partition(|p| {
        let e = path_suffix(p).to_lowercase();
        MEDIA_EXT.contains(&e.as_str()) && ![".png", ".jpg", ".jpeg", ".webp"].contains(&e.as_str())
    });
    let left = others
        .iter()
        .map(|p| path_name(p))
        .filter(|n| !n.starts_with('.'))
        .collect();
    (files, left)
}

// ---- the cache key -----------------------------------------------------------------------------

/// side_input_file(value): the file an argument reads; `FILE:SUFFIX` is FILE when that is one.
fn side_input_file(value: &str) -> String {
    if !Path::new(value).is_file()
        && let Some((head, _)) = value.rsplit_once(':')
        && !head.is_empty()
        && Path::new(head).is_file()
    {
        return head.into();
    }
    value.into()
}

fn ident(path: &str) -> String {
    if !Path::new(path).is_file() {
        return "-".into();
    }
    file_key(path).unwrap_or_else(|_| "-".into())
}

/// A side input's part of a key: `name`, its content, and for a brand file its logo and font.
fn add_side_input(h: &mut String, name: &str, path: &str, step: &[Value], j: usize) {
    let key = ident(path);
    h.push_str(&format!("{name}\0{key}\0"));
    let arg = py_text(&step[j]);
    if key != "-" && (arg.starts_with("--brand=") || (j > 0 && py_text(&step[j - 1]) == "--brand"))
    {
        for (k, asset) in brand_asset_files(path) {
            h.push_str(&format!("brand:{k}\0{asset}\0{}\0", ident(&asset)));
        }
    }
}

fn value_of(arg: &str) -> &str {
    match arg.split_once('=') {
        Some((_, v)) if arg.starts_with('-') => v,
        _ => arg,
    }
}

/// side_inputs_key(recipe): the files the steps name besides {in} and {out}.
pub fn side_inputs_key(recipe: &Value) -> String {
    let mut h = String::new();
    for step in steps(recipe).iter().filter_map(Value::as_array) {
        for (j, arg) in step.iter().enumerate().skip(1) {
            let Some(arg) = arg.as_str().filter(|a| !a.contains('{')) else {
                continue;
            };
            let value = value_of(arg);
            if !value.is_empty() && !value.starts_with('-') {
                add_side_input(&mut h, value, &side_input_file(value), step, j);
            }
        }
    }
    sha1_hex(h.as_bytes())[..8].to_string()
}

/// item_side_inputs_key(recipe, src): the side inputs named through {in}, or why one cannot be
/// resolved before the item runs.
pub fn item_side_inputs_key(recipe: &Value, src: &str) -> Result<String, Value> {
    let (mut h, mut named) = (String::new(), false);
    for (i, step) in steps(recipe).iter().enumerate() {
        let Some(step) = step.as_array() else {
            continue;
        };
        for (j, arg) in step.iter().enumerate().skip(1) {
            let Some(arg) = arg
                .as_str()
                .filter(|a| a.contains("{in}") && !a.contains("{out}"))
            else {
                continue;
            };
            let value = value_of(arg);
            if value == "{in}" || !value.contains("{in}") {
                continue;
            }
            if i > 0 {
                return Err(
                    json!({"reason": "side_input_unresolved", "step": i, "argument": arg,
                    "message": format!("step {i} names {}, a file derived from an intermediate that does not exist before the item runs, so the cache cannot key it; the item always runs", repr(arg))}),
                );
            }
            named = true;
            let path = crate::py::path_str(&side_input_file(&value.replace("{in}", src)));
            add_side_input(&mut h, &path, &path, step, j);
        }
    }
    Ok(if named {
        sha1_hex(h.as_bytes())[..8].to_string()
    } else {
        String::new()
    })
}

/// recipe_key(recipe): the recipe, and for a project recipe the project's text and the files it names.
pub fn recipe_key(recipe: &Value) -> String {
    let mut content = String::new();
    if has_project(recipe) {
        let path = py_text(&recipe["project"]);
        match std::fs::read(&path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                content = format!("{text}\0{}", project_files_key(recipe, &path, &text));
            }
            Err(e) => {
                let said = st()
                    .warnings
                    .iter()
                    .any(|w| w["code"] == "recipe_project_unreadable" && w["path"] == path);
                if !said {
                    let e = os_error(&e, &path);
                    warn(
                        &format!(
                            "recipe.project {path} could not be read ({e}); the cache key covers the recipe only"
                        ),
                        "recipe_project_unreadable",
                        vec![("path", json!(path)), ("error", json!(e))],
                    );
                }
            }
        }
    }
    // another version may make another file of the same recipe
    let whole = format!(
        "{}\0{}\0{content}",
        crate::VERSION,
        dumps_sorted_ascii(recipe)
    );
    sha1_hex(whole.as_bytes())[..12].to_string()
}

fn project_files_key(recipe: &Value, path: &str, text: &str) -> String {
    let Ok(mut proj) = parse_json(text) else {
        return String::new();
    };
    if !proj.is_object() {
        return String::new();
    }
    // the clip every item replaces with itself is no input of any item
    let idx = clip_index(recipe).unwrap_or(0);
    if let Some(Value::Object(clip)) = proj
        .get_mut("clips")
        .and_then(Value::as_array_mut)
        .and_then(|c| c.get_mut(idx))
    {
        clip.insert("src".into(), Value::Null);
    }
    let base = path_parent(&realpath(path));
    let mut names = input_files(&proj, &|p| under(&base, p));
    names.sort();
    names.dedup();
    let mut h = String::new();
    for n in names {
        h.push_str(&format!("{n}\0{}\0", ident(&n)));
    }
    sha1_hex(h.as_bytes())
}

/// The recipe file as read_json() reads it, its project's path made absolute against it.
pub fn read(path: &str) -> Value {
    let mut recipe = match crate::pyjson::read_json(path) {
        Ok(v) => v,
        Err(e) => die(format!("cannot read recipe: {e}")),
    };
    if !recipe.is_object() {
        die("cannot read recipe: not a JSON object");
    }
    check_types(&recipe);
    let dir = dirname(&realpath(path));
    if has_project(&recipe) {
        let p = py_text(&recipe["project"]);
        if !isabs(&p) {
            recipe["project"] = json!(under(&dir, &p));
        }
    }
    for step in recipe["steps"].as_array_mut().into_iter().flatten() {
        for word in step.as_array_mut().into_iter().flatten().skip(1) {
            if let Some(found) = word.as_str().and_then(|w| beside(w, &dir)) {
                *word = json!(found);
            }
        }
    }
    recipe
}

/// A file a step names (`logo.png`, `--logo=logo.png`, `subs.srt:en`) as the one beside the recipe,
/// wherever the batch is started from; None where the word names no file there.
fn beside(word: &str, dir: &str) -> Option<String> {
    let (option, value) = match word.split_once('=') {
        Some((o, v)) if o.starts_with("--") => (&word[..=o.len()], v),
        _ => ("", word),
    };
    if value.is_empty() || value.starts_with('-') || value.contains('{') || isabs(value) {
        return None;
    }
    let file = value.rsplit_once(':').map_or(value, |(head, _)| head);
    let is_in = |base: &str| {
        let is = |v: &str| !v.is_empty() && Path::new(&under(base, v)).is_file();
        is(value) || is(file)
    };
    if is_in(dir) {
        return Some(format!("{option}{}", under(dir, value)));
    }
    let here = std::env::current_dir().unwrap_or_default();
    if is_in(&here.to_string_lossy()) {
        die_hint(
            format!(
                "recipe: {value} is not beside the recipe, in {dir}; what a recipe names is read from there"
            ),
            format!(
                "put the file beside the recipe, or name it whole: {}",
                under(&here.to_string_lossy(), value)
            ),
        );
    }
    None
}

/// An item's output fields for its row.
pub fn row_output(src: &str, recipe: &Value, outdir: &str) -> Value {
    let mut row = json!({"file": src, "output": final_path(src, recipe, outdir)});
    if writes_nothing(recipe) {
        row["written"] = json!(false);
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(pat: &str, name: &str) -> bool {
        matches(&name.chars().collect::<Vec<_>>(), &pieces(&caseless(pat)))
    }

    #[test]
    fn names_match_in_either_case() {
        assert!(hit("*.mp4", "GOPR.MP4"));
        assert!(hit("[ab]?.mp4", "a1.mp4") && hit("[ab]?.mp4", "A1.mp4") == cfg!(windows));
        assert!(hit("[!]x", "[!]X") && hit("[]a].mp4", "].mp4"));
        assert!(!hit("[z-a].mp4", "b.mp4") && hit("[!a].mp4", "b.mp4"));
    }
}
