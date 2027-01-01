//! The lock beside an output while it is written: a second run that would write the same file is refused,
//! and what a killed run left behind is taken over.
//!
//! The lock is a file with the writer's process number in it. Its date says until when that run may take:
//! an hour after the date its time limit is over. A lock whose process is gone, that is past that time, or
//! that cannot be read is stale.

// opens and names files with the system's own means: a lock, a log, the program itself put in place
#![allow(clippy::disallowed_methods)]

use crate::os::{self, abspath, basename, dirname, path_join};
use crate::py::repr;
use crate::runner::child_limit;
use crate::stagecache::utc_text;
use crate::state::{record_fallback, refuse, st, warn};
use serde_json::{Value, json};
use std::fs::{File, OpenOptions, TryLockError, remove_file};
use std::io::{self, ErrorKind, Write};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

const HOUR: Duration = Duration::from_secs(3600);
/// Without a time limit: past any run, and short of 2038.
const UNLIMITED: f64 = 10.0 * 365.0 * 86400.0;
/// How long a run waits for another that is just taking a stale lock over.
const WAIT: Duration = Duration::from_secs(2);

/// The locks this run holds; what [`Lock`] stands for, kept where an exit that skips Drop finds it.
#[derive(Debug)]
pub struct Taken {
    path: String,
    /// Kept open: on Windows no other run can remove it then.
    file: File,
    until: SystemTime,
}

pub struct Lock(Option<String>);

/// A lock another run holds: (message, hint, details).
pub type Held = (String, String, Value);

struct Holder {
    pid: Option<i32>,
    alive: Option<bool>,
    deadline: Option<SystemTime>,
    why: &'static str,
    stale: bool,
    /// Why it was not taken over, when that failed.
    failed: Option<String>,
}

enum Over {
    Taken(File, SystemTime, Holder),
    /// No lock can be made here at all.
    Without(io::Error),
    Not(Holder),
}

impl Lock {
    pub fn take(output: &str) -> Lock {
        Lock::acquire(output).unwrap_or_else(|(msg, hint, details)| {
            refuse("input", "output_locked", msg, Some(hint), details)
        })
    }

    pub fn acquire(output: &str) -> Result<Lock, Held> {
        Lock::attempt(output, true)
    }

    /// The lock of a piece of work that several runs could do: None while another one is at it.
    pub fn if_free(name: &str) -> Option<Lock> {
        Lock::attempt(name, false).ok()
    }

    /// The lock of a file only this program reads. While another run holds it this one waits: None when
    /// `there` says that what the other was making is there. A run never waits for itself.
    pub fn wait(file: &str, there: impl Fn() -> bool, waiting: impl FnOnce()) -> Option<Lock> {
        let mut waiting = Some(waiting);
        loop {
            match Lock::attempt(file, false) {
                Ok(lock) => return (!there()).then_some(lock),
                Err(who) if who.2["pid"] == json!(std::process::id()) => return Some(Lock(None)),
                Err(_) => {}
            }
            if there() {
                return None;
            }
            if let Some(say) = waiting.take() {
                say();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn attempt(output: &str, say: bool) -> Result<Lock, Held> {
        if output == "-" || output.starts_with("pipe:") || output.starts_with('-') {
            return Ok(Lock(None));
        }
        let abs = abspath(output);
        let path = path_join(
            &dirname(&abs),
            &format!(
                ".{}.ffskill-lock",
                crate::files::hidden_stem(&basename(&abs))
            ),
        );
        let held = |file, until| {
            st().locks.push(Taken {
                path: path.clone(),
                file,
                until,
            });
            Ok(Lock(Some(path.clone())))
        };
        let making = Making::of(&path);
        match create(&path) {
            Ok((file, until)) => return held(file, until), // and only then is it not being made any more
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(_) if !say => return Ok(Lock(None)),
            Err(e) => return Ok(without(&path, &abs, &e)),
        }
        drop(making);
        let mut who = holder(&path);
        if who.stale {
            match take_over(&path, who) {
                Over::Taken(file, until, was) => {
                    if say {
                        say_taken(&path, &abs, &was);
                    }
                    return held(file, until);
                }
                Over::Without(_) if !say => return Ok(Lock(None)),
                Over::Without(e) => return Ok(without(&path, &abs, &e)),
                Over::Not(now) => who = now,
            }
        }
        Err(refusal(&path, &abs, &who))
    }
}

/// The locks that the threads of this run are making: one has its name before it is among `locks`, and would
/// pass for what a dead run left behind.
static MAKING: Mutex<Vec<String>> = Mutex::new(vec![]);

struct Making(String);

impl Making {
    fn of(path: &str) -> Making {
        Making::list().push(path.to_string());
        Making(path.to_string())
    }

    fn list() -> std::sync::MutexGuard<'static, Vec<String>> {
        MAKING.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        let mut all = Making::list();
        if let Some(i) = all.iter().position(|p| *p == self.0) {
            all.swap_remove(i);
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let mine = {
                let mut s = st();
                let at = s.locks.iter().position(|l| l.path == *p);
                at.map(|i| s.locks.remove(i))
            };
            if let Some(l) = mine {
                give_back(l);
            }
        }
    }
}

/// Remove the locks this run holds (before an exit that skips Drop).
pub fn release_locks() {
    let locks = std::mem::take(&mut st().locks);
    locks.into_iter().for_each(give_back);
}

/// Make the lock, with this run's number in it and dated: the file and its deadline; `AlreadyExists` when
/// another run's is there.
///
/// It is written under a name of its own and then linked to the lock's: a link fails when the name exists,
/// and nobody ever reads a lock that is still empty. Where there are no links (exFAT and FAT drives, some
/// network shares) it is made under its name at once.
fn create(path: &str) -> io::Result<(File, SystemTime)> {
    let limit = child_limit().unwrap_or(UNLIMITED);
    let until = SystemTime::now() + Duration::from_secs_f64(limit);
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let tmp = format!(
        "{path}.{}-{:x}.new",
        std::process::id(),
        now.map_or(0, |d| d.as_nanos())
    );
    let mut new = OpenOptions::new();
    new.write(true).create_new(true);
    let linked = new.open(&tmp).and_then(|mut f| {
        write(&mut f, until)?;
        os::name_lock(f, &tmp, path)
    });
    let _ = remove_file(&tmp);
    match linked {
        Ok(f) => Ok((f, until)),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(e),
        Err(_) => create_in_place(path, until).map(|f| (f, until)),
    }
}

fn create_in_place(path: &str, until: SystemTime) -> io::Result<File> {
    let mut f = os::held(OpenOptions::new().write(true).create_new(true)).open(path)?;
    os::keep_locked(&f); // before it has a number: without one it is not judged by who runs
    write(&mut f, until)?;
    Ok(f)
}

fn write(f: &mut File, until: SystemTime) -> io::Result<()> {
    write!(f, "{}", std::process::id())?;
    let _ = f.set_modified(until - HOUR);
    Ok(())
}

/// Who holds the lock, and whether it is stale.
fn holder(path: &str) -> Holder {
    let mut out = Holder {
        pid: None,
        alive: None,
        deadline: None,
        why: "unreadable",
        stale: true,
        failed: None,
    };
    let read = || -> Option<(i32, SystemTime)> {
        let text = std::fs::read(path).ok()?;
        let text = String::from_utf8_lossy(&text);
        let text = text.trim();
        let dated = std::fs::metadata(path).ok()?.modified().ok()?;
        let pid = if text.is_empty() {
            0
        } else {
            text.parse().ok()?
        };
        Some((pid, dated + HOUR))
    };
    let Some((pid, deadline)) = read() else {
        return out;
    };
    out.deadline = Some(deadline);
    out.pid = (pid > 0).then_some(pid);
    if pid > 0 && !crate::signals::alive(pid) {
        (out.alive, out.why) = (Some(false), "pid_dead");
        return out;
    }
    // the PID of this very run, which has no such lock: in a container every first program has the same one
    let own = u32::try_from(pid).is_ok_and(|p| p == std::process::id());
    let making = Making::list().iter().any(|p| p == path); // asked first: it ends after the lock is in the list
    if own && !making && !st().locks.iter().any(|l| l.path == path) && !os::kept_locked(path) {
        (out.alive, out.why) = (Some(false), "pid_dead");
        return out;
    }
    out.alive = (pid > 0).then_some(true);
    if SystemTime::now() > deadline {
        out.why = "past_deadline";
    } else {
        (out.why, out.stale) = ("held", false);
    }
    out
}

/// Take over a lock judged stale: judge it again where no other run can, remove it only if it still is,
/// and make this run's own before leaving.
fn take_over(path: &str, judged: Holder) -> Over {
    let _in = match Section::enter(path) {
        Entered::In(s) => s,
        Entered::Busy => {
            return Over::Not(Holder {
                stale: false,
                why: "takeover_in_progress",
                ..judged
            });
        }
        // nothing safe to fall back on, so the lock is left for a person to remove
        Entered::Never(e) => {
            return Over::Not(Holder {
                stale: false,
                why: "takeover_unavailable",
                failed: Some(e.to_string()),
                ..judged
            });
        }
    };
    let mut now = judged;
    if Path::new(path).symlink_metadata().is_ok() {
        now = holder(path);
        if !now.stale {
            return Over::Not(now);
        }
        match remove_file(path) {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                // Windows keeps a file that its holder has open
                (now.stale, now.failed) = (false, Some(e.to_string()));
                return Over::Not(now);
            }
            _ => {}
        }
    }
    match create(path) {
        Ok((file, until)) => Over::Taken(file, until, now),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Over::Not(holder(path)),
        Err(e) => Over::Without(e),
    }
}

/// Remove this run's own lock. Past its time limit another run may have taken it over, or be about to:
/// then that run's lock is left alone.
fn give_back(l: Taken) {
    let Taken { path, file, until } = l;
    if SystemTime::now() < until {
        drop(file); // closed first: Windows keeps an open file's name
        let _ = remove_file(path);
        return;
    }
    let section = match Section::enter(&path) {
        Entered::Busy => return,
        Entered::In(s) => Some(s),
        Entered::Never(_) => None,
    };
    if is_at(&file, &path) {
        drop(file);
        let _ = remove_file(path);
    }
    drop(section);
}

/// Where a stale lock is judged, removed and replaced: `<lock>.takeover`, held through the system's own
/// file lock, which ends with the process however that ends. The file means nothing by being there.
struct Section {
    path: String,
    file: Option<File>,
}

enum Entered {
    In(Section),
    /// Another run was in it all the while.
    Busy,
    /// There is no file lock on this drive.
    Never(io::Error),
}

impl Section {
    fn enter(lock: &str) -> Entered {
        let path = format!("{lock}.takeover");
        let until = Instant::now() + WAIT;
        loop {
            let mut open = OpenOptions::new();
            open.read(true).write(true).create(true).truncate(false);
            let file = match open.open(&path) {
                Ok(f) => f,
                Err(e) => return Entered::Never(e),
            };
            match file.try_lock() {
                Ok(()) if is_at(&file, &path) => {
                    return Entered::In(Section {
                        path,
                        file: Some(file),
                    });
                }
                Ok(()) => {} // its name was removed meanwhile: from the beginning
                Err(TryLockError::Error(e)) => return Entered::Never(e),
                Err(TryLockError::WouldBlock) if Instant::now() >= until => return Entered::Busy,
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }
}

impl Drop for Section {
    fn drop(&mut self) {
        if cfg!(windows) {
            self.file = None; // an open file cannot be removed there; one that another run has open stays
        }
        // elsewhere it goes while it is still locked: whoever opened it looks at its name again
        let _ = remove_file(&self.path);
    }
}

/// The open file is the one that has this name now.
fn is_at(file: &File, path: &str) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (file.metadata(), std::fs::metadata(path)) {
            (Ok(a), Ok(b)) => (a.dev(), a.ino()) == (b.dev(), b.ino()),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (file, path);
        true // no other run can remove a file that is open here
    }
}

fn details(path: &str, output: &str, who: &Holder) -> Value {
    let mut d = json!({"lock": path, "output": output, "pid": who.pid, "pid_alive": who.alive,
        "deadline": who.deadline.map(utc_text), "why": who.why});
    if let Some(e) = &who.failed {
        d["takeover_error"] = json!(e);
    }
    d
}

fn refusal(path: &str, output: &str, who: &Holder) -> Held {
    let name = repr(&basename(output));
    let (msg, hint) = if who.why == "takeover_unavailable" {
        (
            format!(
                "the lock on {name} ({path}) is stale, but it cannot be taken over safely here: this filesystem gives no OS file lock ({})",
                who.failed.as_deref().unwrap_or("")
            ),
            format!("if no other run is writing {name}, delete {path} and run again"),
        )
    } else {
        let number = who.pid.map_or("None".into(), |p| p.to_string());
        let by = who.pid.map_or(String::new(), |p| format!(", pid {p}"));
        (
            format!(
                "another run is writing {name} right now (lock {path}{by}); wait for it or choose a different --output/-o path"
            ),
            format!(
                "wait for that run, or choose another -o path; if pid {number} is not an ffmpeg-skill run, delete {path}"
            ),
        )
    };
    (msg, hint, details(path, output, who))
}

fn say_taken(path: &str, output: &str, was: &Holder) {
    let pid = was.pid.unwrap_or(0);
    let why = match was.why {
        "pid_dead" => format!("its pid {pid} no longer runs"),
        "past_deadline" => {
            format!("its holder (pid {pid}, still running) is past its own time limit")
        }
        _ => "it could not be read".into(),
    };
    let d = details(path, output, was);
    let d = d.as_object().cloned().unwrap_or_default();
    record_fallback(
        &format!("took over the stale output lock {path}: {why}"),
        "stale_lock_taken_over",
        d.iter().map(|(k, v)| (k.as_str(), v.clone())).collect(),
    );
}

/// A place that takes no lock: the run goes on, and says so.
fn without(path: &str, output: &str, e: &io::Error) -> Lock {
    warn(
        &format!(
            "could not create the output lock {path} ({e}); running without one, so a second run writing the same output at the same time would not be refused"
        ),
        "output_unlocked",
        vec![
            ("lock", json!(path)),
            ("output", json!(output)),
            ("error", json!(e.to_string())),
        ],
    );
    Lock(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> String {
        let d = std::env::temp_dir().join(format!("ffskill-lock-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.to_string_lossy().into_owned()
    }
    fn left_in(d: &str) -> usize {
        std::fs::read_dir(d).unwrap().count()
    }
    /// A process that has ended.
    fn gone() -> u32 {
        let me = std::env::current_exe().unwrap();
        let mut c = std::process::Command::new(me)
            .arg("--list")
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        c.wait().unwrap();
        c.id()
    }

    #[test]
    fn what_a_killed_run_left_is_taken_over_and_a_live_one_is_not() {
        let d = folder("stale");
        let out = format!("{d}/a.mp4");
        let lock = format!("{d}/.a.mp4.ffskill-lock");
        for left in [gone().to_string(), String::new(), "what".into()] {
            std::fs::write(&lock, &left).unwrap();
            if left.is_empty() {
                // without a number only its age tells
                let old = SystemTime::now() - 2 * HOUR;
                let f = OpenOptions::new().write(true).open(&lock).unwrap();
                f.set_modified(old).unwrap();
            }
            let held = Lock::acquire(&out).unwrap_or_else(|h| panic!("{left:?}: {}", h.0));
            assert_eq!(
                std::fs::read_to_string(&lock).unwrap(),
                std::process::id().to_string()
            );
            let (msg, _, more) = Lock::acquire(&out).err().unwrap();
            assert!(msg.contains("another run is writing 'a.mp4'"), "{msg}");
            assert_eq!(more["why"], "held");
            drop(held);
            assert_eq!(left_in(&d), 0, "{left:?}: nothing stays beside the output");
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn of_many_that_find_a_stale_lock_one_gets_it() {
        let d = folder("race");
        let path = format!("{d}/.b.mp4.ffskill-lock");
        let dead = gone().to_string();
        for _ in 0..20 {
            std::fs::write(&path, &dead).unwrap();
            let got: Vec<Over> = std::thread::scope(|s| {
                let all: Vec<_> = (0..6)
                    .map(|_| s.spawn(|| take_over(&path, holder(&path))))
                    .collect();
                all.into_iter().map(|t| t.join().unwrap()).collect()
            });
            let won = got.iter().filter(|o| matches!(o, Over::Taken(..))).count();
            assert_eq!(won, 1);
            drop(got);
            std::fs::remove_file(&path).unwrap();
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn who_looks_at_a_lock_never_takes_its_mark_away() {
        let d = folder("looked-at");
        let until = SystemTime::now() + HOUR;
        let done = std::sync::atomic::AtomicBool::new(false);
        let paths = [".f.mp4.ffskill-lock", ".g.mp4.ffskill-lock"].map(|n| format!("{d}/{n}"));
        std::thread::scope(|s| {
            for path in [&paths[0], &paths[0], &paths[1], &paths[1]] {
                let done = &done;
                s.spawn(move || {
                    while !done.load(std::sync::atomic::Ordering::Relaxed) {
                        os::kept_locked(path);
                    }
                });
            }
            let made = std::panic::catch_unwind(|| {
                for round in 0..300 {
                    for (path, linked) in [(&paths[0], true), (&paths[1], false)] {
                        let f = if linked {
                            create(path).map(|(f, _)| f)
                        } else {
                            create_in_place(path, until)
                        };
                        let f = f.unwrap_or_else(|e| panic!("round {round}, linked {linked}: {e}"));
                        assert!(os::kept_locked(path), "round {round}, linked {linked}");
                        drop(f);
                        while remove_file(path).is_err() {
                            std::thread::yield_now(); // on Windows one that looks has it open
                        }
                    }
                }
            });
            done.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Err(e) = made {
                std::panic::resume_unwind(e);
            }
        });
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_lock_that_another_thread_is_making_is_held() {
        let d = folder("making");
        let path = format!("{d}/.e.mp4.ffskill-lock");
        std::fs::write(&path, std::process::id().to_string()).unwrap();
        let making = Making::of(&path);
        assert!(!holder(&path).stale);
        drop(making);
        assert!(holder(&path).stale);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_drive_without_links_has_locks_too() {
        let d = folder("in-place");
        let path = format!("{d}/.c.mp4.ffskill-lock");
        let until = SystemTime::now() + HOUR;
        let f = create_in_place(&path, until).unwrap();
        assert!(!holder(&path).stale);
        let again = create_in_place(&path, until);
        assert_eq!(again.err().unwrap().kind(), ErrorKind::AlreadyExists);
        drop(f);
        std::fs::remove_dir_all(d).unwrap();
    }
}
