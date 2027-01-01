//! `ffmpeg-skill update`: the newest release in the place of the one `setup` put here, the program and the
//! instructions of every agent together, or nothing of it. The one before is kept for `--rollback`. By itself
//! it does this only for those who said `--auto on`.

// opens and names files with the system's own means: a lock, a log, the program itself put in place
#![allow(clippy::disallowed_methods)]

use crate::install::{agents_with_it, own_place, writes_outside};
use crate::make::listen::own_folder;
use crate::setup::fetch;
use ffskill::args::{Ty, Val, apply_common, common_of, opt, parse_opts, refused};
use ffskill::py::sha256_hex;
use ffskill::state::{die_hint, st};
use miniz_oxide::inflate::decompress_to_vec_with_limit;
use serde_json::{Value, json};
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

const RELEASES: &str = "https://github.com/kajisho5/ffmpeg-skill/releases";
/// Another place that is laid out like it. The tests have one in a folder.
const RELEASES_ENV: &str = "FFMPEG_SKILL_RELEASES";
/// Set for the run that an ordinary one started in the background.
const BY_ITSELF: &str = "FFMPEG_SKILL_UPDATES_ITSELF";
const DAY: u64 = 24 * 60 * 60;
/// No release is near it: more is not unpacked.
const LARGEST: usize = 400 << 20;

/// What went wrong, and what to do about it.
type Wrong = (String, String);
type Version = (u64, u64, u64);

fn var(n: &str) -> Option<String> {
    std::env::var(n).ok().filter(|v| !v.trim().is_empty())
}

fn releases() -> String {
    let other = var(RELEASES_ENV).filter(|v| v.starts_with("https://") || v.starts_with("file://"));
    other.unwrap_or_else(|| RELEASES.into())
}

/// The system a release calls this one; the program for Windows on x64 runs on ARM too.
fn system() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("linux-x64"),
        ("linux", "aarch64") => Some("linux-arm64"),
        ("macos", "x86_64") => Some("darwin-x64"),
        ("macos", "aarch64") => Some("darwin-arm64"),
        ("windows", _) => Some("win32-x64"),
        _ => None,
    }
}

/// 5.12.0, and nothing with a suffix: a trial release is not taken by anybody who did not ask for it.
fn version(text: &str) -> Option<Version> {
    let mut parts = text.split('.').map(|p| {
        let digits = !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
        digits.then(|| p.parse().ok()).flatten()
    });
    let all = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(all)
}

fn said((a, b, c): Version) -> String {
    format!("{a}.{b}.{c}")
}

/// The version a program says it is.
fn version_of(program: &Path) -> Option<Version> {
    let mut c = Command::new(program);
    let out = c.arg("--version").stdin(Stdio::null()).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    version(text.trim().strip_prefix("ffmpeg-skill ")?).filter(|_| out.status.success())
}

/// The newest version, and the name and the sum of its archive for this system, out of a release's SHA256SUMS:
/// one small file that says all three.
fn newest_in(sums: &str, system: &str) -> Option<(Version, String, String)> {
    sums.lines().find_map(|l| {
        let (sum, name) = l.split_once("  ")?;
        let inner = name.strip_prefix("ffmpeg-skill-")?;
        let inner = [".tar.gz", ".zip"]
            .iter()
            .find_map(|e| inner.strip_suffix(e))?;
        let v = version(inner.strip_suffix(system)?.strip_suffix('-')?)?;
        let right = sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit());
        right.then(|| (v, name.to_string(), sum.to_ascii_lowercase()))
    })
}

fn newest(work: &Path) -> Result<(Version, String, String), Wrong> {
    let Some(system) = system() else {
        return Err((
            "there is no release for this system".into(),
            "it can be built from source: https://github.com/kajisho5/ffmpeg-skill".into(),
        ));
    };
    let list = work.join("SHA256SUMS");
    fetch(&format!("{}/latest/download/SHA256SUMS", releases()), &list).map_err(|e| {
        (
            format!("it could not be asked which version is the newest: {e}"),
            "check the connection and try again; nothing was changed".to_string(),
        )
    })?;
    let text = std::fs::read_to_string(list).unwrap_or_default();
    newest_in(&text, system).ok_or((
        format!("the newest release has nothing for {system}"),
        format!("look at {RELEASES}/latest; nothing was changed"),
    ))
}

/// The one file `name` of an archive a release is made of (.tar.gz or .zip). Nothing else of it is written anywhere.
fn taken_out(archive: &[u8], name: &str) -> Option<Vec<u8>> {
    let number = |at: usize, n: usize| -> Option<usize> {
        let bytes = archive.get(at..at + n)?;
        Some(bytes.iter().rev().fold(0, |all, b| all << 8 | *b as usize))
    };
    if archive.starts_with(b"PK\x03\x04") {
        let mut at = 0;
        while archive.get(at..at + 4)? == b"PK\x03\x04" {
            let (how, packed) = (number(at + 8, 2)?, number(at + 18, 4)?);
            let (named, more) = (number(at + 26, 2)?, number(at + 28, 2)?);
            let body = at + 30 + named + more;
            let data = archive.get(body..body + packed)?;
            if archive.get(at + 30..at + 30 + named)? == name.as_bytes() {
                return match how {
                    0 => Some(data.to_vec()),
                    8 => decompress_to_vec_with_limit(data, LARGEST).ok(),
                    _ => None,
                };
            }
            at = body + packed;
        }
        return None;
    }
    if !archive.starts_with(b"\x1f\x8b\x08") {
        return None;
    }
    // gzip: ten bytes, then what its flags name, then the packed data
    let flags = *archive.get(3)?;
    let mut at = 10;
    if flags & 4 != 0 {
        at += 2 + number(at, 2)?;
    }
    for text in [8, 16] {
        if flags & text != 0 {
            at += archive.get(at..)?.iter().position(|b| *b == 0)? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let tar = decompress_to_vec_with_limit(archive.get(at..)?, LARGEST).ok()?;
    let mut at = 0;
    while let Some(head) = tar.get(at..at + 512) {
        let text = |r: std::ops::Range<usize>| {
            let field = head[r].split(|b| *b == 0).next().unwrap_or_default();
            String::from_utf8_lossy(field).trim().to_string()
        };
        let size = usize::from_str_radix(&text(124..136), 8).ok()?;
        if text(0..100) == name && matches!(head[156], 0 | b'0') {
            return tar.get(at + 512..at + 512 + size).map(<[u8]>::to_vec);
        }
        at += 512 + size.div_ceil(512) * 512;
    }
    None
}

/// The program of that release, in `work`: as it was published, and it runs here.
fn fetched(work: &Path, v: Version, archive: &str, sum: &str) -> Result<PathBuf, Wrong> {
    let as_it_was = |what: String| (what, "nothing was changed; try again later".to_string());
    let packed = work.join(archive);
    let from = format!("{}/download/v{}/{archive}", releases(), said(v));
    fetch(&from, &packed).map_err(|e| as_it_was(format!("{archive} could not be fetched: {e}")))?;
    let bytes = std::fs::read(&packed).unwrap_or_default();
    if sha256_hex(&bytes) != sum {
        return Err(as_it_was(format!(
            "{archive} did not arrive as it was published"
        )));
    }
    let name = ffskill::os::program("ffmpeg-skill");
    let program = taken_out(&bytes, &name)
        .ok_or_else(|| as_it_was(format!("there is no {name} in {archive}")))?;
    let new = work.join("new").join(&name);
    let put =
        std::fs::create_dir_all(work.join("new")).and_then(|()| std::fs::write(&new, program));
    put.and_then(|()| executable(&new))
        .map_err(|e| as_it_was(format!("{} cannot be written: {e}", new.display())))?;
    if version_of(&new) != Some(v) {
        return Err(as_it_was(format!("{} does not run here", said(v))));
    }
    Ok(new)
}

fn executable(p: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755))?;
    }
    let _ = p;
    Ok(())
}

/// A folder for this run alone, gone when it ends.
struct Work(PathBuf);

impl Work {
    fn new() -> Result<Work, Wrong> {
        let d = own_folder().join(format!("update-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).map_err(|e| {
            (
                format!("{} cannot be made: {e}", d.display()),
                "nothing was changed".to_string(),
            )
        })?;
        Ok(Work(d))
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn lock_file(name: &str) -> Option<File> {
    let mut o = std::fs::OpenOptions::new();
    let o = o.create(true).truncate(false).write(true);
    // beside the program: where `setup` put none there is nothing to keep still
    o.open(own_folder().join("bin").join(name)).ok()
}

/// Held by every run of the program for as long as it works: it starts itself again for single steps, and all of them
/// are to be of one version. Who comes while one is being replaced waits for that second, and is the new one.
pub fn in_use() -> Option<File> {
    let file = lock_file("in-use")?;
    match file.try_lock_shared() {
        Ok(()) => Some(file),
        Err(TryLockError::Error(_)) => None,
        Err(TryLockError::WouldBlock) => {
            file.lock_shared().ok()?;
            drop(file);
            let mut again = Command::new(ffskill::os::own_program());
            again.args(std::env::args_os().skip(1));
            #[cfg(unix)]
            let _ = std::os::unix::process::CommandExt::exec(&mut again);
            #[cfg(not(unix))]
            if let Ok(ended) = again.status() {
                std::process::exit(ended.code().unwrap_or(1));
            }
            None
        }
    }
}

/// Nobody works with the program while this is held. One that came by itself waits long, and not once it was told off.
fn nobody_works(alone: bool) -> Result<Option<File>, Wrong> {
    let wait = Duration::from_secs(if alone { 30 * 60 } else { 5 });
    let unwanted = || alone && known()["auto"] != true;
    let Some(file) = lock_file("in-use") else {
        return Ok(None);
    };
    let begun = Instant::now();
    loop {
        match file.try_lock() {
            _ if unwanted() => {
                return Err((
                    "updates by themselves were ended".into(),
                    "nothing was changed".into(),
                ));
            }
            Ok(()) => return Ok(Some(file)),
            Err(TryLockError::Error(_)) => return Ok(None), // a file system without locks
            Err(TryLockError::WouldBlock) if begun.elapsed() < wait => {
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(TryLockError::WouldBlock) => {
                return Err((
                    "ffmpeg-skill is working on something, so it was not replaced".into(),
                    "run it again when that is finished".into(),
                ));
            }
        }
    }
}

/// What `setup` wrote, as it is now.
fn as_it_is(agents: &[(&str, &str, PathBuf)]) -> Vec<Option<Vec<u8>>> {
    let files = agents.iter().flat_map(|a| {
        ["SKILL.md", "LICENSE"]
            .iter()
            .map(|n| a.2.join(n))
            .collect::<Vec<_>>()
    });
    std::iter::once(own_place())
        .chain(files)
        .map(|p| std::fs::read(p).ok())
        .collect()
}

/// Let `program` put itself and its instructions where the other version's are. Only it knows its own instructions.
fn place(program: &Path, agents: &[(&str, &str, PathBuf)], work: &Path) -> Result<(), String> {
    let mut c = Command::new(program);
    c.args(["setup", "--no-ffmpeg", "--json"]);
    if agents.is_empty() {
        // the program alone: what it writes for an agent goes with this run's folder
        c.arg("--dir").arg(work.join("nobody"));
    }
    c.args(agents.iter().map(|a| a.1));
    let ran = c.stdin(Stdio::null()).output().map_err(|e| e.to_string())?;
    let said: Value = serde_json::from_slice(&ran.stdout).unwrap_or_default();
    // it ends with 1 where FFmpeg is missing, and has done everything here all the same
    if said["status"] == "completed" && version_of(&own_place()) == version_of(program) {
        return Ok(());
    }
    let why = said["error"]["message"].as_str().map(String::from);
    Err(why.unwrap_or_else(|| {
        let text = String::from_utf8_lossy(&ran.stderr).into_owned();
        text.lines().next().unwrap_or("it did not say why").into()
    }))
}

fn before() -> PathBuf {
    own_folder()
        .join("before")
        .join(ffskill::os::program("ffmpeg-skill"))
}

/// `new` in the place of what is here, which is kept; all of it, or everything stays as it was.
fn switch(new: &Path, work: &Path, alone: bool) -> Result<Vec<&'static str>, Wrong> {
    let _still = nobody_works(alone)?;
    let agents = agents_with_it();
    let was = as_it_is(&agents);
    let old = work.join("old");
    let kept = old.join(ffskill::os::program("ffmpeg-skill"));
    let copied = std::fs::create_dir_all(&old).and_then(|()| std::fs::copy(own_place(), &kept));
    copied.and_then(|_| executable(&kept)).map_err(|e| {
        (
            format!("the version that is here could not be kept: {e}"),
            "nothing was changed".to_string(),
        )
    })?;
    if let Err(why) = place(new, &agents, work) {
        let back = as_it_is(&agents) == was
            || (place(&kept, &agents, work).is_ok() && as_it_is(&agents) == was);
        return Err((
            format!("the new version could not be put in place: {why}"),
            if back {
                "everything is as it was before".into()
            } else {
                "not everything could be put back. `npx -y ffmpeg-skill@latest setup` writes all of it again".into()
            },
        ));
    }
    let put = std::fs::create_dir_all(before().parent().unwrap_or(Path::new(".")))
        .and_then(|()| std::fs::rename(&kept, before()));
    if let Err(e) = put {
        eprintln!("warning: the version before could not be kept for --rollback: {e}");
    }
    Ok(agents.into_iter().map(|a| a.0).collect())
}

fn notes() -> PathBuf {
    own_folder().join("update.json")
}

/// What is known from one run to the next: `auto`, `next` (when to look again), `skip` (a version that was rolled back),
/// `tell` (what happened by itself and was not said yet).
fn known() -> Value {
    let text = std::fs::read_to_string(notes()).unwrap_or_default();
    serde_json::from_str(&text)
        .ok()
        .filter(Value::is_object)
        .unwrap_or(json!({}))
}

fn note(changes: &[(&str, Value)]) -> std::io::Result<()> {
    let mut all = known();
    for (name, v) in changes {
        all[*name] = v.clone();
    }
    let new = notes().with_extension(format!("{}.part", std::process::id()));
    std::fs::write(&new, format!("{all}\n"))?;
    std::fs::rename(&new, notes()).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.map_or(0, |d| d.as_secs())
}

/// An ordinary run begins. Where somebody asked for it, a look for a newer version starts once a day, beside the
/// work and never in its way; and what the last one did is said once.
pub fn by_itself(speaks: bool) {
    let all = known();
    if speaks && let Some(what) = all["tell"].as_str() {
        eprintln!("note: {what}");
        let _ = note(&[("tell", Value::Null)]);
    }
    let limited = var(ffskill::bounds::ROOTS_ENV).is_some() || var("CI").is_some();
    if all["auto"] != true || limited || all["next"].as_u64().is_some_and(|t| now() < t) {
        return;
    }
    // an hour for one that fails or is stopped: without a connection no run is held up by asking
    if note(&[("next", json!(now() + 3600))]).is_err() {
        return;
    }
    let mut c = Command::new(ffskill::os::own_program());
    c.arg("update").env(BY_ITSELF, "1");
    c.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    ffskill::os::stays_behind(&mut c);
    let _ = c.spawn();
}

/// What to say, and the same as a document.
type Answer = (Vec<String>, Value);

fn rollback(here: Option<Version>) -> Result<Answer, Wrong> {
    let to = before();
    let Some(v) = version_of(&to) else {
        return Err((
            "there is no version before this one to go back to".into(),
            "one is kept with each `ffmpeg-skill update`".into(),
        ));
    };
    let work = Work::new()?;
    let agents = switch(&to, &work.0, false)?;
    // the one that did not suit is not taken again by itself
    let skip = here.filter(|h| *h > v).map(said);
    let _ = note(&[("skip", json!(skip)), ("tell", Value::Null)]);
    let mut lines = vec![format!("ffmpeg-skill {} is here again", said(v))];
    lines.extend(told(&agents));
    if v < (5, 12, 0) {
        lines.push(
            "it has no `update` yet: `npx -y ffmpeg-skill@latest setup` brings the newest".into(),
        );
    } else if let Some(h) = here {
        lines.push(format!(
            "`ffmpeg-skill update --rollback` once more goes to {}",
            said(h)
        ));
    }
    Ok((
        lines,
        json!({"from": here.map(said), "version": said(v), "updated": true, "agents": agents}),
    ))
}

fn told(agents: &[&str]) -> Option<String> {
    (!agents.is_empty()).then(|| {
        format!(
            "with its instructions for {}; an agent that is open reads them in its next conversation",
            agents.join(", ")
        )
    })
}

fn take(here: Option<Version>, look_only: bool, alone: bool) -> Result<Answer, Wrong> {
    let work = Work::new()?;
    let (v, archive, sum) = newest(&work.0)?;
    let doc = |updated: bool| json!({"from": here.map(said), "version": here.map(said), "newest": said(v), "updated": updated});
    let old = here.map_or("a version that does not run".into(), said);
    if here.is_some_and(|h| h >= v) {
        let line = format!("ffmpeg-skill {old} is the newest");
        return Ok((vec![line], doc(false)));
    }
    if look_only {
        let lines = vec![
            format!("there is ffmpeg-skill {}, and here is {old}", said(v)),
            format!("what is new: {RELEASES}/tag/v{}", said(v)),
            "`ffmpeg-skill update` brings it".into(),
        ];
        return Ok((lines, doc(false)));
    }
    if alone && known()["skip"] == json!(said(v)) {
        return Ok((vec![], doc(false)));
    }
    let new = fetched(&work.0, v, &archive, &sum)?;
    let agents = switch(&new, &work.0, alone)?;
    let _ = note(&[("skip", Value::Null)]);
    let mut lines = vec![format!("ffmpeg-skill {old} -> {}", said(v))];
    lines.extend(told(&agents));
    lines.push(format!("what is new: {RELEASES}/tag/v{}", said(v)));
    lines.push("`ffmpeg-skill update --rollback` goes back".into());
    let mut doc = doc(true);
    doc["version"] = json!(said(v));
    doc["agents"] = json!(agents);
    Ok((lines, doc))
}

fn auto(on: bool, here: Option<Version>) -> Result<Answer, Wrong> {
    if on && here.is_none_or(|h| h < (5, 12, 0)) {
        return Err((
            "the version that is here cannot update itself yet".into(),
            "run `ffmpeg-skill update` first".into(),
        ));
    }
    note(&[("auto", json!(on)), ("next", Value::Null)]).map_err(|e| {
        (
            format!("{} cannot be written: {e}", notes().display()),
            "nothing was changed".to_string(),
        )
    })?;
    let line = if on {
        "on: once a day, when ffmpeg-skill is used, it looks for a new version and takes it when no edit is running; `ffmpeg-skill update --auto off` ends that"
    } else {
        "off: a new version comes only with `ffmpeg-skill update`"
    };
    Ok((vec![line.into()], json!({"auto": on})))
}

pub fn main() {
    const TOOL: &str = "update";
    let flag =
        |name: &'static str, dest, help| opt(&[name], dest, Ty::Flag, help, Val::Bool(false));
    let mut opts = vec![
        flag(
            "--check",
            "check",
            "only say whether there is a newer version",
        ),
        flag(
            "--rollback",
            "rollback",
            "go back to the version before the last update",
        ),
        opt(
            &["--auto"],
            "auto",
            Ty::Str,
            "on: look once a day, when ffmpeg-skill is used, and take a new version by itself (off unless you say on)",
            Val::None,
        ),
    ];
    opts.extend(common_of(&["json"], 18));
    let mut a = parse_opts(TOOL, &opts, false, &[]);
    apply_common(TOOL, &opts, &mut a);
    let alone = var(BY_ITSELF).is_some();
    let wish = a.str("auto");
    let asked = [a.flag("check"), a.flag("rollback"), wish.is_some()];
    if asked.iter().filter(|x| **x).count() > 1 {
        die_hint(
            "--check, --rollback and --auto are three different calls",
            "ffmpeg-skill update --check",
        );
    }
    if let Some(w) = &wish
        && !["on", "off"].contains(&&**w)
    {
        refused(
            &format!("--auto does not know {w:?}"),
            &["write: ffmpeg-skill update --auto on (or off)".into()],
            None,
        );
    }
    if !a.flag("check") {
        writes_outside("update");
    }
    let program = own_place();
    if !program.is_file() {
        die_hint(
            "setup has put no ffmpeg-skill here that could be updated",
            "`npx -y ffmpeg-skill@latest setup` puts the newest here; installed with npm: `npm install -g ffmpeg-skill@latest`; a plugin is updated by the agent it belongs to",
        );
    }
    let here = version_of(&program);
    let only = lock_file("updating");
    let busy = only
        .as_ref()
        .is_some_and(|f| matches!(f.try_lock(), Err(TryLockError::WouldBlock)));
    let did = if let Some(w) = wish {
        auto(w == "on", here)
    } else if busy && !a.flag("check") {
        Err((
            "another update is running".to_string(),
            "wait for it, then `ffmpeg-skill update --check`".to_string(),
        ))
    } else if a.flag("rollback") {
        rollback(here)
    } else {
        take(here, a.flag("check"), alone)
    };
    match did {
        Err((why, hint)) => die_hint(why, hint),
        Ok((_, doc)) if alone => {
            let mut all = vec![("next", json!(now() + DAY))];
            if doc["updated"] == true {
                let text = |n: &str| doc[n].as_str().unwrap_or("?").to_string();
                all.push((
                    "tell",
                    json!(format!(
                        "ffmpeg-skill updated itself, {} -> {} ({RELEASES}/tag/v{}); `ffmpeg-skill update --rollback` goes back",
                        text("from"), text("version"), text("version")
                    )),
                ));
            }
            let _ = note(&all);
        }
        Ok((_, mut doc)) if st().json => {
            doc["status"] = json!("completed");
            println!("{doc}");
        }
        Ok((lines, _)) => lines.iter().for_each(|l| println!("{l}")),
    }
}

/// What is gone with `setup --uninstall`, beside the program itself.
pub fn leftovers() -> Vec<PathBuf> {
    let own = own_folder();
    let bin = own.join("bin");
    vec![
        own.join("before"),
        notes(),
        bin.join("in-use"),
        bin.join("updating"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_finished_version_is_one() {
        assert_eq!(version("5.12.0"), Some((5, 12, 0)));
        assert!(version("5.12.10") > version("5.12.9") && version("5.2.0") < version("5.12.0"));
        for no in [
            "5.12",
            "5.12.0-rc1",
            "5.12.0.1",
            "v5.12.0",
            "5..0",
            "+5.1.0",
            "",
        ] {
            assert_eq!(version(no), None, "{no}");
        }
    }

    #[test]
    fn a_release_says_its_version_and_its_sum_at_once() {
        let sum = "AB".repeat(32);
        let list = format!(
            "{sum}  ffmpeg-skill-5.13.0-linux-x64.tar.gz\n{sum}  ffmpeg-skill-5.13.0-win32-x64.zip\n\
             short  ffmpeg-skill-5.13.0-darwin-x64.tar.gz\n{sum}  ffmpeg-skill-5.13.0-rc1-darwin-arm64.tar.gz\n"
        );
        let (v, name, s) = newest_in(&list, "win32-x64").unwrap();
        assert_eq!(
            (v, name.as_str()),
            ((5, 13, 0), "ffmpeg-skill-5.13.0-win32-x64.zip")
        );
        assert_eq!(s, sum.to_lowercase());
        for none in ["linux-arm64", "darwin-x64", "darwin-arm64", "x64"] {
            assert_eq!(newest_in(&list, none), None, "{none}");
        }
    }

    #[test]
    fn what_is_no_archive_gives_nothing() {
        for bad in [
            &b""[..],
            b"PK\x03\x04",
            b"\x1f\x8b\x08\x08",
            b"<html>",
            &[0x1f, 0x8b, 8, 8, 0, 0, 0, 0, 0, 0, 1, 1],
        ] {
            assert_eq!(taken_out(bad, "ffmpeg-skill"), None);
        }
    }
}
