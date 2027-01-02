//! What was heard and seen in a file is kept, so changing a title or a style does not listen and
//! look again. One small JSON file per question, named after the file it is about (its path, size
//! and the moment it was last written) and after everything the answer depends on.

use crate::lock::Lock;
use crate::os::{private_folders, write_private};
use crate::py::sha256_hex;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// Answers nobody asked for again in this long are thrown away.
const KEPT: Duration = Duration::from_secs(30 * 24 * 3600);
/// What looks and what listens, boiled down to a number: an answer that another edition of it gave is not
/// taken. Nobody has to remember to count it up.
#[allow(long_running_const_eval)]
const EDITION: u64 = {
    let all: [&[u8]; 10] = [
        include_bytes!("see.rs"),
        include_bytes!("heard.rs"),
        include_bytes!("listen.rs"),
        include_bytes!("make/facts.rs"),
        include_bytes!("../crates/senses/src/faces.rs"),
        include_bytes!("../crates/senses/src/written.rs"),
        include_bytes!("../crates/senses/src/voice.rs"),
        include_bytes!("../crates/senses/src/whisper.rs"),
        include_bytes!("../crates/senses/src/mel.rs"),
        include_bytes!("../crates/editing/src/pace.rs"),
    ];
    let (mut sum, mut i) = (0xcbf2_9ce4_8422_2325u64, 0);
    while i < all.len() {
        let mut k = 0;
        while k < all[i].len() {
            sum = (sum ^ all[i][k] as u64).wrapping_mul(0x0100_0000_01b3);
            k += 1;
        }
        i += 1;
    }
    sum
};

pub struct Cache {
    folder: Option<PathBuf>,
    about: String,
}

/// This system's place for things a program can make again; None where nothing is to be kept.
pub fn folder() -> Option<PathBuf> {
    let var = |n: &str| {
        std::env::var_os(n)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if let Some(p) = var("FFMPEG_SKILL_CACHE") {
        let off = p
            .to_str()
            .is_some_and(|p| matches!(p.to_ascii_lowercase().as_str(), "0" | "off" | "none"));
        return (!off).then_some(p);
    }
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Caches"))
    } else {
        var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|h| h.join(".cache")))
    };
    Some(base?.join("ffmpeg-skill").join("senses"))
}

/// Up to so many bytes a file is known by what is in it. Captions, words, edits and logos are all smaller.
const SMALL: u64 = 4 << 20;

/// Which file it is, and in which state. A small one is known by its content. A larger one by its size, when it was
/// last written and, where the system keeps it, when it was last touched at all: a program can put the first two back
/// after it changed the file, and not the third.
pub fn identity(path: &str) -> Option<String> {
    let real = std::fs::canonicalize(path).ok()?;
    let m = std::fs::metadata(&real).ok()?;
    if m.is_file() && m.len() <= SMALL {
        let sum = sha256_hex(&std::fs::read(&real).ok()?);
        return Some(format!("{}|{sum}", real.display()));
    }
    let written = m
        .modified()
        .ok()?
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?;
    #[cfg(unix)]
    let touched = {
        use std::os::unix::fs::MetadataExt;
        format!("|{}.{}", m.ctime(), m.ctime_nsec())
    };
    #[cfg(not(unix))]
    let touched = "";
    Some(format!(
        "{}|{}|{}{touched}",
        real.display(),
        m.len(),
        written.as_nanos()
    ))
}

/// Files as they were found when a run first looked at them; one that was not there has no identity.
pub type Found = BTreeMap<String, Option<String>>;

/// What this run looked at so far; None while nobody wants to know.
static FOUND: Mutex<Option<Found>> = Mutex::new(None);

/// From now on every file is remembered that the run looks at: the words of a call do not name all of them.
pub fn watch() {
    *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = Some(Found::new());
}

/// The run is about to read this file, or to see that it is not there.
pub fn noticed(path: &str) {
    if let Some(found) = &mut *FOUND.lock().unwrap_or_else(|e| e.into_inner())
        && !found.contains_key(path)
    {
        found.insert(path.into(), identity(path));
    }
}

/// What it looked at, and nobody watches any longer.
pub fn found() -> Found {
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    found.take().unwrap_or_default()
}

/// Answers about a sound track, by what it holds and when it begins: reading it takes a thousandth of the time
/// that listening takes.
fn by_sound(path: &str, track: &str) -> Option<Cache> {
    let map = format!("0:{track}");
    let mut cmd = vec![crate::runner::require_tool("ffmpeg")];
    let ask = [
        "-nostdin", "-v", "error", "-i", path, "-map", &map, "-c", "copy",
    ];
    cmd.extend(ask.map(String::from));
    cmd.extend(["-f", "hash", "-hash", "sha256", "-"].map(String::from));
    let ran = crate::runner::run_quiet(cmd);
    let sum = ran.stdout.trim().strip_prefix("SHA256=")?.to_string();
    let ask = [
        "-v",
        "error",
        "-select_streams",
        track,
        "-show_entries",
        "stream=codec_name,sample_rate,channels,start_time:format=start_time",
        "-of",
        "csv=p=0",
        path,
    ];
    let how = crate::runner::ffprobe_quiet(&ask).filter(|o| o.code == 0)?;
    (ran.code == 0).then(|| Cache::of(&format!("sound|{sum}|{}", how.stdout.trim())))
}

/// Whether somebody did that, and nothing found it out.
fn theirs(what: &str) -> bool {
    matches!(what, "edit" | "made" | "question")
}

impl Cache {
    /// Answers about something that is no file.
    pub fn of(about: &str) -> Cache {
        Cache {
            folder: folder(),
            about: about.into(),
        }
    }

    /// Answers about `path`. `use_it` false: nothing is read or written.
    pub fn about(path: &str, use_it: bool) -> Cache {
        match identity(path).filter(|_| use_it) {
            Some(about) => Cache {
                folder: folder(),
                about,
            },
            None => Cache {
                folder: None,
                about: String::new(),
            },
        }
    }

    /// Where that answer is kept.
    pub fn place(&self, what: &str, depends: &Value) -> Option<PathBuf> {
        // what somebody did is theirs in every version; what was found out is found out again by another
        match theirs(what) {
            true => self.place_of("theirs", what, depends),
            false => self.place_of(&EDITION.to_string(), what, depends),
        }
    }

    fn place_of(&self, edition: &str, what: &str, depends: &Value) -> Option<PathBuf> {
        let name = sha256_hex(format!("{edition}|{}|{what}|{depends}", self.about).as_bytes());
        Some(
            self.folder
                .as_ref()?
                .join(format!("{what}-{}.json", &name[..32])),
        )
    }

    pub fn get(&self, what: &str, depends: &Value) -> Option<Value> {
        let mut file = self.place(what, depends)?;
        if theirs(what) && !file.is_file() {
            // until 5.11 it was kept as what was found out is
            file = self.place_of(&EDITION.to_string(), what, depends)?;
        }
        let text = std::fs::read(&file).ok()?;
        let answer = serde_json::from_slice(&text).ok()?;
        // asked for again: it stays another while
        crate::files::dated(&file, SystemTime::now());
        Some(answer)
    }

    /// The answer that is kept, or else what `find` finds out, which is kept then; where it finds nothing out,
    /// nothing is kept, and the next one tries again. Several runs that ask at the same time find it out once:
    /// the first does, the others wait for it and have its answer.
    pub fn once(
        &self,
        what: &str,
        depends: &Value,
        waiting: impl FnOnce(),
        find: impl FnOnce() -> Option<Value>,
    ) -> Option<Value> {
        if let Some(kept) = self.get(what, depends) {
            return Some(kept);
        }
        let _turn = self.place(what, depends).and_then(|file| {
            private_folders(&file.parent()?.to_string_lossy()).ok()?;
            Lock::wait(&file.to_string_lossy(), || file.is_file(), waiting)
        });
        if let Some(kept) = self.get(what, depends) {
            return Some(kept);
        }
        let found = find()?;
        self.put(what, depends, &found);
        // the numbers as they are kept, so that the first run plans exactly as every later one
        Some(serde_json::from_str(&found.to_string()).unwrap_or(found))
    }

    /// `once` for what depends on nothing but a sound track. A copy of the file, one with another name, or one in
    /// which only the picture was changed sounds the same, and nobody has to listen to it again.
    pub fn once_heard(
        &self,
        (path, track): (&str, &str),
        what: &str,
        depends: &Value,
        waiting: impl FnOnce(),
        find: impl FnOnce() -> Option<Value>,
    ) -> Option<Value> {
        self.once(what, depends, waiting, || {
            let sound = self.folder.as_ref().and_then(|_| by_sound(path, track));
            if let Some(kept) = sound.as_ref().and_then(|s| s.get(what, depends)) {
                return Some(kept);
            }
            let found = find()?;
            if let Some(s) = sound {
                s.put(what, depends, &found);
            }
            Some(found)
        })
    }

    /// Keep an answer, for its owner alone: it says what somebody says in a video. A full disk or a folder
    /// nobody may write to is no reason to stop.
    pub fn put(&self, what: &str, depends: &Value, answer: &Value) {
        let Some(file) = self.place(what, depends) else {
            return;
        };
        let Some(folder) = file.parent() else {
            return;
        };
        if private_folders(&folder.to_string_lossy()).is_err() {
            return;
        }
        let part = file.with_extension(format!("{}.part", std::process::id()));
        if write_private(&part.to_string_lossy(), answer.to_string()).is_ok() {
            let _ = crate::files::put(&part.to_string_lossy(), &file.to_string_lossy());
        }
        let _ = std::fs::remove_file(&part);
        forget(folder);
    }
}

fn forget(folder: &Path) {
    let Ok(all) = std::fs::read_dir(folder) else {
        return;
    };
    for f in all.flatten() {
        let old = f
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > KEPT);
        if old && ours(&f.file_name().to_string_lossy()) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// Encoded stretches of video on a shelf: each under a name that says all it depends on.
pub struct Shelf {
    folder: String,
    /// It is the cache's own, where others look too.
    kept: bool,
}

impl Shelf {
    /// Longer than this nobody comes back to a video, and more than this nobody wants to find on his disk.
    const DAYS: u64 = 7;
    const MOST: u64 = 1 << 30;

    /// `keep` false, or no cache at all: they lie in `work` and go with it.
    pub fn new(keep: bool, work: &str) -> Shelf {
        let own = folder().filter(|_| keep);
        let own = own.map(|f| f.to_string_lossy().to_string());
        match own.filter(|f| private_folders(f).is_ok()) {
            Some(folder) => Shelf { folder, kept: true },
            None => Shelf {
                folder: work.into(),
                kept: false,
            },
        }
    }

    /// Where the film lies that `cmd` makes out of `source` and the films in `parts`. It is another one when the
    /// command is, when the source was written to since, when a film holds something else or ffmpeg is a new one.
    pub fn name(&self, cmd: &[String], source: &str, parts: &[&str]) -> Option<String> {
        let mut all = format!("{}|{}", identity(cmd.first()?)?, identity(source)?);
        for word in &cmd[1..] {
            all.push('\u{1f}');
            match parts.iter().find(|p| *p == word) {
                Some(p) => all += &sha256_hex(&std::fs::read(p).ok()?),
                None => all += word,
            }
        }
        let name = &sha256_hex(all.as_bytes())[..32];
        Some(format!("{}/piece-{name}.mp4", self.folder))
    }

    /// Whether the film `name` is there, after `make` was asked for it where it was not. Several runs that want
    /// the same one make it once.
    pub fn once(&self, name: &str, make: impl FnOnce(&str) -> bool) -> bool {
        let there = || Path::new(name).is_file();
        let took = |name: &str| {
            // asked for again: it stays another while
            crate::files::dated(Path::new(name), SystemTime::now());
            true
        };
        if there() {
            return took(name);
        }
        let _turn = Lock::wait(name, there, || {});
        if there() {
            return took(name);
        }
        let stem = name.trim_end_matches(".mp4");
        let part = format!("{stem}.{}.part", std::process::id());
        let made = make(&part) && crate::files::put(&part, name).is_ok();
        if !made {
            let _ = std::fs::remove_file(&part);
        }
        made
    }

    /// Throw away what nobody asked for in days, and the oldest where it is too much.
    pub fn tidy(&self) {
        if !self.kept {
            return;
        }
        let Ok(all) = std::fs::read_dir(&self.folder) else {
            return;
        };
        let mut films: Vec<(SystemTime, u64, PathBuf)> = all
            .flatten()
            .filter(|f| {
                let name = f.file_name().to_string_lossy().to_string();
                name.starts_with("piece-") && ours(&name)
            })
            .filter_map(|f| {
                let m = f.metadata().ok()?;
                Some((m.modified().ok()?, m.len(), f.path()))
            })
            .collect();
        films.sort_by_key(|f| std::cmp::Reverse(f.0));
        let mut sum = 0;
        for (when, size, path) in films {
            sum += size;
            let old = when
                .elapsed()
                .is_ok_and(|a| a.as_secs() > Self::DAYS * 24 * 3600);
            // what a run that was stopped left half made
            let half = path.extension().is_some_and(|e| e == "part")
                && when.elapsed().is_ok_and(|a| a.as_secs() > 3600);
            if old || half || sum > Self::MOST {
                let _ = std::fs::remove_file(path);
            }
        }
    }
}

/// A name this cache gives: what it is, a dash, 32 digits. Somebody may have named a folder of his own.
fn ours(name: &str) -> bool {
    let whole = [".json", ".mp4"].iter().find_map(|e| name.strip_suffix(e));
    let whole = whole.or_else(|| {
        let (name, id) = name.strip_suffix(".part")?.rsplit_once('.')?;
        id.bytes().all(|b| b.is_ascii_digit()).then_some(name)
    });
    whole
        .and_then(|n| n.rsplit_once('-'))
        .is_some_and(|(what, sum)| {
            let word = !what.is_empty() && what.bytes().all(|b| b.is_ascii_lowercase());
            word && sum.len() == 32 && sum.bytes().all(|b| b.is_ascii_hexdigit())
        })
}

/// Numbers kept with as many digits as they mean.
pub fn short(v: f64) -> Value {
    json!((v * 1000.0).round() / 1000.0)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn what_was_heard_is_for_its_owner_alone() {
        let at = std::env::temp_dir().join(format!("ffskill-kept-{}", std::process::id()));
        let kept = Cache {
            folder: Some(at.join("ffmpeg-skill/senses")),
            about: "a clip".into(),
        };
        kept.put("words", &json!(1), &json!(["hello"]));
        assert_eq!(kept.get("words", &json!(1)), Some(json!(["hello"])));
        let file = kept.place("words", &json!(1)).unwrap();
        for p in [file.as_path(), file.parent().unwrap(), &at] {
            let mode = std::fs::metadata(p).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "{}", p.display());
        }
        std::fs::remove_dir_all(&at).unwrap();
    }
}

#[cfg(test)]
mod kept {
    use super::*;

    #[test]
    fn only_its_own_files_are_thrown_away() {
        let sum = "0123456789abcdef0123456789abcdef";
        assert!(ours(&format!("heard-{sum}.json")));
        assert!(ours(&format!("seen-{sum}.4711.part")));
        assert!(ours(&format!("piece-{sum}.mp4")));
        for other in [
            "notes.json",
            "my-notes.json",
            "2024-01-01.json",
            "talk.part",
        ] {
            assert!(!ours(other), "{other}");
        }
        assert!(!ours(&format!("{sum}.json")) && !ours(&format!("Heard-{sum}.json")));
    }

    #[test]
    fn what_failed_is_not_kept_and_is_tried_again() {
        let folder = std::env::temp_dir().join(format!("ffskill-cache-{}", std::process::id()));
        let c = Cache {
            folder: Some(folder.clone()),
            about: "a file".into(),
        };
        let on = json!({"from": 0});
        assert_eq!(c.once("seen", &on, || {}, || None), None);
        assert_eq!(
            c.once("seen", &on, || {}, || Some(json!(1))),
            Some(json!(1))
        );
        // kept now: nobody looks again
        assert_eq!(
            c.once("seen", &on, || {}, || Some(json!(2))),
            Some(json!(1))
        );
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn an_edit_of_the_version_before_is_still_there() {
        let folder = std::env::temp_dir().join(format!("ffskill-edits-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let c = Cache {
            folder: Some(folder.clone()),
            about: "a film".into(),
        };
        let old = EDITION.to_string();
        for what in ["edit", "made", "question"] {
            let file = c.place_of(&old, what, &Value::Null).unwrap();
            write_private(&file.to_string_lossy(), "1").unwrap();
            assert_eq!(c.get(what, &Value::Null), Some(json!(1)), "{what}");
            // what is done now counts
            c.put(what, &Value::Null, &json!(2));
            assert_eq!(c.get(what, &Value::Null), Some(json!(2)), "{what}");
        }
        let _ = std::fs::remove_dir_all(folder);
    }
}
