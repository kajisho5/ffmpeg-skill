//! The same call once more. An agent whose shell lost patience asks again, and what it asked for may be
//! finished, or nearly. While the first run is at it the second waits; when everything is as the first run left
//! it, the answer is the same and nothing is done twice.

use ffskill::cache::{self, Cache};
use ffskill::lock::Lock;
use ffskill::os::private_folders;
use ffskill::py::sha256_hex;
use ffskill::state::st;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Mutex;

/// The call this run answers, and what it was asked with.
static CALL: Mutex<Option<Call>> = Mutex::new(None);

struct Call {
    cache: Cache,
}

const WHAT: &str = "done";

/// Files a call names: words that are one, and `in.mp4` of `in.mp4@5-12`.
fn named(words: &[String]) -> Vec<String> {
    let mut all = vec![];
    for w in words {
        // --music=song.mp3 is a word too
        let value = w.split_once('=').map_or(w.as_str(), |v| v.1);
        let part = value.rsplit_once('@').map_or(value, |v| v.0);
        for one in [w.as_str(), value, part] {
            if Path::new(one).is_file() && !all.iter().any(|a| a == one) {
                all.push(one.to_string());
            }
        }
    }
    all
}

/// Everything beside the words that decides what comes out.
fn around(name: &str) -> Value {
    let mut set: Vec<(String, String)> = std::env::vars()
        .filter(|(k, _)| k.starts_with("FFMPEG_SKILL_") && k != "FFMPEG_SKILL_USAGE_LOG")
        .collect();
    set.sort();
    let ffmpeg = ffskill::runner::require_tool("ffmpeg");
    let me = std::env::current_exe().ok();
    json!([
        name,
        env!("CARGO_PKG_VERSION"),
        me.and_then(|p| cache::identity(&p.to_string_lossy())),
        cache::identity(&ffmpeg),
        ffskill::listen::model(None).map(|m| m.1.to_string_lossy().into_owned()),
        set,
        std::env::current_dir().ok(),
    ])
}

/// Before the work begins: when this very call was answered already and nothing changed since, it is answered
/// again, and the run is over.
pub fn begin(name: &str, words: &[String]) {
    let writes = words.iter().any(|w| w == "-o" || w == "--output") || name == "make";
    let looks = ["--dry-run", "--help", "-h", "--page-server"];
    if !writes || words.iter().any(|w| looks.contains(&w.as_str())) {
        return;
    }
    let Some(folder) = cache::folder() else {
        return;
    };
    let call = json!([around(name), words]).to_string();
    let cache = Cache::of(&sha256_hex(call.as_bytes()));
    // no word but the option itself begins like it: a value that does is written behind a =
    let fresh = words
        .iter()
        .any(|w| w.len() > 5 && "--no-cache".starts_with(w.as_str()));
    let answer = || {
        let kept = (!fresh).then(|| cache.get(WHAT, &Value::Null)).flatten();
        kept.filter(as_it_was)
    };
    if private_folders(&folder.to_string_lossy()).is_err() {
        return;
    }
    let waiting = || ffskill::state::info("the same call is running already: waiting for it");
    if let Some(file) = cache.place(WHAT, &Value::Null) {
        // held to the end of the run
        let turn = Lock::wait(&file.to_string_lossy(), || answer().is_some(), waiting);
        std::mem::forget(turn);
    }
    if let Some(a) = answer() {
        let said = |k: &str| a[k].as_str().unwrap_or("").to_string();
        match serde_json::from_str::<Value>(&said("out")) {
            Ok(Value::Object(mut doc)) => {
                doc.insert("made_before".into(), json!(true));
                println!("{}", Value::Object(doc));
            }
            _ => println!("{}", said("out")),
        }
        if !said("err").is_empty() {
            eprintln!("{}", said("err"));
        }
        if !st().json && !words.iter().any(|w| w == "--json") {
            eprintln!(
                "made by this same call before, and nothing has changed since: it was not made again"
            );
        }
        ffskill::state::leave();
    }
    if fresh {
        return;
    }
    cache::watch();
    for f in named(words) {
        cache::noticed(&f);
    }
    *CALL.lock().unwrap_or_else(|e| e.into_inner()) = Some(Call { cache });
}

/// Every file of that call is the one it was.
fn as_it_was(a: &Value) -> bool {
    let files = a["files"].as_array().into_iter().flatten();
    let mut n = 0;
    let same = files
        .inspect(|_| n += 1)
        .all(|f| cache::identity(f[0].as_str().unwrap_or("")).as_deref() == f[1].as_str());
    same && n > 0
}

/// Give the answer of this run, and keep it for the same call. `made`: the files it wrote.
pub fn told(out: &str, err: &str, made: &[String]) {
    println!("{out}");
    if !err.is_empty() {
        eprintln!("{err}");
    }
    let call = CALL.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some(call) = call.filter(|_| !st().dry_run) else {
        return;
    };
    let written: Vec<(String, Option<String>)> = made
        .iter()
        .map(|f| (f.clone(), cache::identity(f)))
        .collect();
    if written.iter().any(|f| f.1.is_none()) {
        return;
    }
    // What was read. A file that is written now is no longer the one it was; what the run made for itself goes with
    // it: that lies in its own folders, or is gone already.
    let mut own: Vec<String> = st().temp_dirs.clone();
    own.extend(cache::folder().map(|f| f.to_string_lossy().into_owned()));
    let read = cache::found().into_iter().filter(|(f, was)| {
        let gone = was.is_some() && !Path::new(f).exists();
        !gone && !made.contains(f) && !own.iter().any(|d| Path::new(f).starts_with(d))
    });
    let files: Vec<Value> = read.chain(written).map(|(f, i)| json!([f, i])).collect();
    call.cache.put(
        WHAT,
        &Value::Null,
        &json!({"out": out, "err": err, "files": files}),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_files_of_a_call_are_found_in_its_words() {
        let d = std::env::temp_dir().join(format!("ffskill-again-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let at = |n: &str| d.join(n).to_string_lossy().into_owned();
        for n in ["a.mp4", "s.mp3", "x@y.mp4"] {
            ffskill::files::own(&at(n), n).unwrap();
        }
        let words = [
            format!("{}@1-2", at("a.mp4")),
            format!("--music={}", at("s.mp3")),
            at("x@y.mp4"),
            "--frame".into(),
            "9:16".into(),
            at("gone.mp4"),
        ];
        assert_eq!(named(&words), [at("a.mp4"), at("s.mp3"), at("x@y.mp4")]);
        let files = json!([[at("a.mp4"), cache::identity(&at("a.mp4"))]]);
        assert!(as_it_was(&json!({"files": files})));
        ffskill::files::own(&at("a.mp4"), "another film").unwrap();
        assert!(!as_it_was(&json!({"files": files})));
        assert!(!as_it_was(&json!({"files": []})));
        let _ = std::fs::remove_dir_all(d);
    }
}
