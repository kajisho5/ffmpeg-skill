//! `ffmpeg-skill setup`: everything somebody needs who has only this one file. The program goes to a place
//! of its own and onto PATH, the skill to where each coding agent looks for it, and FFmpeg is fetched with
//! the system's package manager when it is missing. `--uninstall` takes all of it away again.

// opens and names files with the system's own means: a lock, a log, the program itself put in place
#![allow(clippy::disallowed_methods)]

use crate::make::listen;
use ffskill::args::Parsed;
use ffskill::state::{die, die_hint, st};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const NAME: &str = "ffmpeg-skill";
/// The skill as it is in the repository; what it says about finding the program is filled in on the way.
const SKILL: &str = include_str!("../skills/ffmpeg-skill/SKILL.md");
const FIND_IT: &str = "(or `npx -y ffmpeg-skill`)";
const LICENSE: &str = include_str!("../LICENSE");

fn var(n: &str) -> Option<PathBuf> {
    std::env::var_os(n)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn home() -> PathBuf {
    let name = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    var(name).unwrap_or_else(|| {
        die(format!(
            "{name} is not set, so it is not known where to put anything"
        ))
    })
}

/// Where the program itself lives once it is set up.
pub fn own_place() -> PathBuf {
    listen::own_folder()
        .join("bin")
        .join(ffskill::os::program(NAME))
}

/// Where one skill reaches several agents at once: (its option, its name). Each of them reads a user's
/// skills in ~/.agents/skills, by its own documentation (read 2026-12-25):
/// developers.openai.com/codex/skills, geminicli.com/docs/cli/skills, opencode.ai/docs/skills,
/// docs.github.com/en/copilot/concepts/agents/about-agent-skills, dev.meta.ai/docs/muse-code/extending
const SHARING: [(&str, &str); 5] = [
    ("codex", "Codex"),
    ("gemini", "Gemini CLI"),
    ("copilot", "GitHub Copilot"),
    ("opencode", "OpenCode"),
    ("muse", "Muse Code"),
];

/// The options that name an agent.
fn named(a: &Parsed) -> bool {
    ["claude", "cursor", "all"]
        .into_iter()
        .chain(SHARING.map(|(flag, _)| flag))
        .any(|f| a.flag(f))
}

/// Those that share ~/.agents/skills and are on this machine, by the folder each keeps its settings in.
fn sharing_here(home: &Path, config: &Path) -> Vec<&'static str> {
    let kept = [
        home.join(".codex"),
        home.join(".gemini"),
        home.join(".copilot"),
        config.join("opencode"),
        config.join("muse"),
    ];
    let here = SHARING.iter().zip(kept).filter(|(_, d)| d.is_dir());
    here.map(|((_, name), _)| *name).collect()
}

fn config() -> PathBuf {
    var("XDG_CONFIG_HOME").unwrap_or_else(|| home().join(".config"))
}

struct Target {
    agent: String,
    folder: PathBuf,
}

/// The agents named, or those this machine has; Claude Code when it has none.
fn targets(a: &Parsed) -> Vec<Target> {
    let home = home();
    let at = |agent: &str, parent: PathBuf| Target {
        agent: agent.into(),
        folder: parent.join("skills").join(NAME),
    };
    let mut out = vec![];
    if a.flag("project") {
        out.push(at("this project", PathBuf::from(".claude")));
    }
    if let Some(d) = a.str("dir") {
        out.push(Target {
            agent: "this folder".into(),
            folder: PathBuf::from(d).join(NAME),
        });
    }
    let own_claude = var("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude"));
    let named = named(a);
    let there = |n: &str| home.join(n).is_dir();
    let want = |f: &str, found: bool| {
        if named {
            a.flag(f) || a.flag("all")
        } else {
            out.is_empty() && found
        }
    };
    let (claude, cursor) = (
        want("claude", own_claude.is_dir()),
        want("cursor", there(".cursor")),
    );
    let here = sharing_here(&home, &config());
    let mut sharing: Vec<&str> = SHARING
        .iter()
        .filter(|(flag, name)| want(flag, here.contains(name)))
        .map(|(_, name)| *name)
        .collect();
    if sharing.is_empty() && !named && out.is_empty() && there(".agents") {
        sharing.push("Codex"); // somebody made the folder: it is read, whoever it was
    }
    let nobody = out.is_empty() && !(claude || cursor) && sharing.is_empty();
    if claude || nobody {
        out.push(at("Claude Code", own_claude));
    }
    if cursor {
        out.push(at("Cursor", home.join(".cursor")));
    }
    if !sharing.is_empty() {
        out.push(at(&sharing.join(", "), home.join(".agents")));
    }
    out
}

/// A folder of this skill, of any version: its SKILL.md says so.
fn is_ours(folder: &Path) -> bool {
    let text = std::fs::read_to_string(folder.join("SKILL.md")).unwrap_or_default();
    text.lines()
        .take(12)
        .any(|l| l.trim().strip_prefix("name:").map(str::trim) == Some(NAME))
}

fn is_empty(folder: &Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|mut d| d.next().is_none())
}

/// Nothing in the folder has the name of a file that setup writes: it is empty, or an uninstall left somebody's
/// own files in it, and those stay beside the skill.
fn has_room(folder: &Path) -> bool {
    folder.is_dir()
        && MANAGED
            .iter()
            .all(|n| folder.join(n).symlink_metadata().is_err())
}

/// Take a folder or a link away; what a link points to stays.
fn remove(p: &Path) -> io::Result<()> {
    match p.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        Ok(m) if m.is_symlink() => std::fs::remove_file(p).or_else(|_| std::fs::remove_dir(p)),
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(p),
        Ok(_) => std::fs::remove_file(p),
    }
}

const MANAGED: [&str; 2] = ["SKILL.md", "LICENSE"];

/// Only these two files belong to the distributor. A link is moved aside as a link, never followed,
/// and a directory of user data is not replaced.
fn replacements(folder: &Path) -> io::Result<Vec<&'static str>> {
    let mut found = vec![];
    // the link goes, and nothing in the folder it points to is touched
    if folder.is_symlink() {
        return Ok(found);
    }
    for name in MANAGED {
        match folder.join(name).symlink_metadata() {
            Ok(m) if m.is_dir() => {
                return Err(io::Error::other(format!("{name} is a folder, not a file")));
            }
            Ok(_) => found.push(name),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(found)
}

/// Move only the managed entries. The original directory, including any
/// user files and subdirectories, stays in place even during a failed update.
fn replace_skill(folder: &Path, stage: &Path, existing: &[&str]) -> io::Result<()> {
    let backup = stage.join("original");
    std::fs::create_dir(&backup)?;
    let mut saved = vec![];
    let mut installed = vec![];
    let change = (|| -> io::Result<()> {
        for &name in existing {
            std::fs::rename(folder.join(name), backup.join(name))?;
            saved.push(name);
        }
        for name in MANAGED {
            std::fs::rename(stage.join(name), folder.join(name))?;
            installed.push(name);
        }
        Ok(())
    })();
    if let Err(e) = change {
        let mut errors = vec![];
        for name in installed {
            if let Err(err) = std::fs::remove_file(folder.join(name)) {
                errors.push(format!("remove {name}: {err}"));
            }
        }
        for name in saved {
            if let Err(err) = std::fs::rename(backup.join(name), folder.join(name)) {
                errors.push(format!("restore {name}: {err}"));
            }
        }
        if !errors.is_empty() {
            return Err(io::Error::other(format!(
                "{e}; rollback failed: {}",
                errors.join(", ")
            )));
        }
        return Err(e);
    }
    Ok(())
}

/// What version 4 put beside its SKILL.md and nothing uses any more. It stays, since it may have been
/// changed by hand, and is named.
fn of_version_4(folder: &Path) -> Vec<&'static str> {
    let package = std::fs::read_to_string(folder.join("package.json")).unwrap_or_default();
    let package = serde_json::from_str::<Value>(&package).unwrap_or_default();
    if folder.is_symlink() || package["name"] != NAME {
        return vec![];
    }
    let old = ["scripts", "templates", "references", "docs", "mcp"];
    old.into_iter()
        .chain(["package.json"])
        .filter(|n| folder.join(n).exists())
        .collect()
}

/// An interrupted update may have moved the ownership marker out of
/// the live folder. Never guess which backup to restore or delete. Where both files are in place,
/// it only stopped before it cleaned up.
fn interrupted(folder: &Path) -> Option<PathBuf> {
    if MANAGED.iter().all(|n| folder.join(n).is_file()) {
        return None;
    }
    let parent = folder.parent()?;
    let prefix = format!("{NAME}.tmp-");
    std::fs::read_dir(parent).ok()?.flatten().find_map(|entry| {
        let name = entry.file_name();
        let pid = name.to_str()?.strip_prefix(&prefix)?;
        if pid.parse::<u32>().is_err() || !entry.file_type().ok()?.is_dir() {
            return None;
        }
        let backup = entry.path().join("original");
        (backup.is_dir() && !is_empty(&backup)).then_some(backup)
    })
}

/// What a stopped setup moved aside there, where it is no more than what `files` have: it can go.
pub fn clear_stages(files: &[Was]) {
    let has = |at: &Path, name: &std::ffi::OsStr| {
        let Ok(Some(thing)) = Thing::at(at) else {
            return false;
        };
        let same = |w: &Thing| w.same(&thing);
        (files.iter()).any(|w| w.0.file_name() == Some(name) && w.1.as_ref().is_some_and(same))
    };
    for folder in files.iter().filter_map(|w| w.0.parent()) {
        let beside = folder.parent().and_then(|p| std::fs::read_dir(p).ok());
        for stage in beside.into_iter().flatten().flatten() {
            let name = stage.file_name().to_string_lossy().into_owned();
            let id = name.strip_prefix(&format!("{NAME}.tmp-"));
            let Ok(aside) = std::fs::read_dir(stage.path().join("original")) else {
                continue;
            };
            let mut aside = aside.flatten();
            if id.is_some_and(|n| n.parse::<u32>().is_ok())
                && aside.all(|f| has(&f.path(), &f.file_name()))
            {
                let _ = std::fs::remove_dir_all(stage.path());
            }
        }
    }
}

/// A new, empty stage beside the skill. A process id comes back, so an interrupted setup can have left
/// the name this one would take: that folder is left alone and the next free number is used.
fn new_stage(parent: &Path) -> io::Result<PathBuf> {
    let mut id = std::process::id();
    loop {
        let stage = parent.join(format!("{NAME}.tmp-{id}"));
        match std::fs::create_dir(&stage) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => id = id.wrapping_add(1),
            made => return made.map(|()| stage),
        }
    }
}

/// The new folder in the place of a link, which comes back when that fails.
fn replace_link(folder: &Path, stage: &Path) -> io::Result<()> {
    let aside = new_stage(folder.parent().unwrap_or(Path::new(".")))?;
    let backup = aside.join("original");
    let link = backup.join(NAME);
    let change = std::fs::create_dir(&backup)
        .and_then(|()| std::fs::rename(folder, &link))
        .and_then(|()| {
            std::fs::rename(stage, folder).or_else(|e| {
                std::fs::rename(&link, folder).map_err(|back| {
                    io::Error::other(format!("{e}; the link is in {}: {back}", backup.display()))
                })?;
                Err(e)
            })
        });
    // a link that could not be put back stays where the message says
    if change.is_ok() || link.symlink_metadata().is_err() {
        remove(&aside)?;
    }
    change
}

fn put_skill(folder: &Path, text: &str) -> io::Result<()> {
    let existing = replacements(folder)?;
    let parent = folder.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let stage = new_stage(parent)?;
    let written = std::fs::write(stage.join("SKILL.md"), text)
        .and_then(|()| std::fs::write(stage.join("LICENSE"), LICENSE))
        .and_then(|()| {
            if folder.is_symlink() {
                replace_link(folder, &stage)
            } else if folder.exists() {
                replace_skill(folder, &stage, &existing)
            } else {
                std::fs::rename(&stage, folder)
            }
        });
    if let Err(e) = written {
        if !is_empty(&stage.join("original")) && stage.join("original").exists() {
            return Err(io::Error::other(format!(
                "{e}; recover the original files in {}",
                stage.display()
            )));
        }
        let _ = remove(&stage);
        return Err(e);
    }
    remove(&stage)
}

/// The skill's text for this machine: how the program is called when its name alone is not found.
fn skill_text(program: &Path) -> String {
    let path = program.to_string_lossy();
    let call = if path.contains(' ') {
        format!("\"{path}\"")
    } else {
        path.into()
    };
    SKILL.replacen(FIND_IT, &format!("(when it is not found: `{call}`)"), 1)
}

/// What was moved out of the way of its successor in a folder.
pub fn moved_aside(folder: &Path) -> Vec<PathBuf> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    all.filter(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        name.starts_with(&format!("{NAME}.old-"))
    })
    .map(|e| e.path())
    .collect()
}

/// Rename a program. On Windows somebody who looks at a file just written, as a virus scanner does, keeps it from that
/// for a moment (ERROR_SHARING_VIOLATION): waited for, not given up on.
pub fn renamed(from: &Path, to: &Path) -> io::Result<()> {
    let begun = std::time::Instant::now();
    loop {
        match std::fs::rename(from, to) {
            Err(e)
                if cfg!(windows)
                    && e.raw_os_error() == Some(32)
                    && begun.elapsed().as_secs() < 10 =>
            {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            done => return done,
        }
    }
}

/// Out of the way of its successor. What an earlier run had to leave there goes now that nobody runs it.
fn aside(program: &Path) -> io::Result<PathBuf> {
    let folder = program.parent().unwrap_or(Path::new("."));
    for old in moved_aside(folder) {
        let _ = std::fs::remove_file(old);
    }
    let old = folder.join(format!("{NAME}.old-{}.exe", std::process::id()));
    renamed(program, &old)?;
    Ok(old)
}

/// Copy the program `me` to `to`, also over one that is running.
fn put_program(me: &Path, to: &Path) -> io::Result<()> {
    let same = |a: &Path, b: &Path| matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b);
    if same(me, to) {
        return Ok(());
    }
    let folder = to.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)?;
    let new = folder.join(format!("{NAME}.new-{}", std::process::id()));
    std::fs::copy(me, &new)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755))?;
    }
    let put = renamed(&new, to).or_else(|_| {
        // Windows gives a running program another name, but does not replace it
        let old = aside(to)?;
        let put = renamed(&new, to);
        if put.is_err() {
            let _ = renamed(&old, to);
        }
        let _ = std::fs::remove_file(old);
        put
    });
    if put.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    put
}

/// Folders a program of one's own may go to; the first that is on PATH and can be written to is used.
fn path_folder() -> Option<PathBuf> {
    let on_path: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH")?).collect();
    let usual = if cfg!(windows) {
        vec![var("LOCALAPPDATA")?.join("Microsoft").join("WindowsApps")]
    } else {
        vec![
            home().join(".local/bin"),
            home().join("bin"),
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ]
    };
    usual
        .into_iter()
        .find(|d| on_path.contains(d) && d.is_dir() && ffskill::os::writable(&d.to_string_lossy()))
}

/// Make the name `ffmpeg-skill` known to every shell. Some(where), or None when nothing on PATH can take
/// it, or somebody else's program of that name is there.
fn put_on_path(program: &Path) -> Option<PathBuf> {
    let at = path_folder()?.join(ffskill::os::program(NAME));
    if at.symlink_metadata().is_ok() && !is_our_link(&at, program) {
        return None;
    }
    if std::fs::remove_file(&at).is_err() && at.exists() {
        // Windows keeps the file of a program that runs, but gives it another name
        aside(&at).ok()?;
    }
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(program, &at);
    #[cfg(not(unix))]
    let made =
        std::fs::hard_link(program, &at).or_else(|_| std::fs::copy(program, &at).map(|_| ()));
    made.ok().map(|()| at)
}

/// The name on PATH is one that was put there by `setup`.
fn is_our_link(at: &Path, program: &Path) -> bool {
    if cfg!(unix) {
        return std::fs::read_link(at).is_ok_and(|to| to == program);
    }
    // a copy or a hard link there: it answers as this program does
    Command::new(at)
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).starts_with(NAME))
}

/// What installs FFmpeg here, or why nothing does.
fn ffmpeg_command() -> Result<Vec<OsString>, String> {
    let has = |n: &str| ffskill::os::which(n);
    let line = |program: String, args: &[&str]| {
        let mut v = vec![OsString::from(program)];
        v.extend(args.iter().map(OsString::from));
        v
    };
    if cfg!(target_os = "macos") {
        return has("brew").map(|b| line(b, &["install", "ffmpeg"])).ok_or(
            "there is no Homebrew here (https://brew.sh); with it: brew install ffmpeg".into(),
        );
    }
    if cfg!(windows) {
        let args = [
            "install",
            "--id",
            "Gyan.FFmpeg",
            "-e",
            "--accept-source-agreements",
            "--accept-package-agreements",
        ];
        return has("winget").map(|w| line(w, &args)).ok_or(
            "there is no winget here; get FFmpeg 6.1 or newer from https://ffmpeg.org/download.html and put its bin folder on PATH".into(),
        );
    }
    let managers: [(&str, &[&str]); 3] = [
        ("apt-get", &["install", "-y", "ffmpeg"]),
        ("pacman", &["-S", "--noconfirm", "ffmpeg"]),
        ("apk", &["add", "ffmpeg"]),
    ];
    let Some((manager, args)) = managers.iter().find_map(|(m, args)| Some((has(m)?, *args))) else {
        return Err(
            "no package manager this knows is here; install FFmpeg 6.1 or newer with yours".into(),
        );
    };
    if ffskill::os::is_root() {
        return Ok(line(manager, args));
    }
    match has("sudo") {
        Some(sudo) => {
            let mut all = vec![manager.as_str()];
            all.extend(args);
            Ok(line(sudo, &all))
        }
        None => Err(format!("as root: {manager} {}", args.join(" "))),
    }
}

enum Ffmpeg {
    Here,
    /// It was just installed, and new terminals will find it; this one does not.
    NextTerminal,
    Missing(String),
    /// It is there and older than what is supported: what it says it is.
    Old(String),
}

/// A command as somebody would type it.
fn typed(c: &[OsString]) -> String {
    let name = |s: &OsString| {
        let p = Path::new(s);
        if p.is_absolute() {
            p.file_stem()
                .map_or(s.to_string_lossy(), |n| n.to_string_lossy())
        } else {
            s.to_string_lossy()
        }
        .into_owned()
    };
    c.iter().map(name).collect::<Vec<_>>().join(" ")
}

/// The command that gets FFmpeg onto this machine, or why there is none.
pub fn way_to_ffmpeg() -> Result<String, String> {
    ffmpeg_command().map(|c| typed(&c))
}

fn ffmpeg(a: &Parsed) -> Ffmpeg {
    // an old one is left as it is: it is not ours to replace
    let here = || {
        let parts = ffskill::runner::parts();
        if let Some(p) = parts.iter().find(|p| p.too_old) {
            return Some(Ffmpeg::Old(format!(
                "{} {}.{} is too old: 6.1 or newer is needed",
                p.name, p.version.0, p.version.1
            )));
        }
        parts
            .iter()
            .all(|p| p.path.is_some())
            .then_some(Ffmpeg::Here)
    };
    if let Some(found) = here() {
        return found;
    }
    let cmd = match ffmpeg_command() {
        Ok(c) => c,
        Err(why) => return Ffmpeg::Missing(why),
    };
    if a.flag("no_ffmpeg") {
        return Ffmpeg::Missing(typed(&cmd));
    }
    eprintln!("FFmpeg is missing; running: {}", typed(&cmd));
    // its own words go to stderr: stdout is the answer
    let ran = Command::new(&cmd[0])
        .args(&cmd[1..])
        .stdout(io::stderr())
        .status();
    match ran {
        Ok(s) if s.success() => here().unwrap_or(Ffmpeg::NextTerminal),
        Ok(s) => Ffmpeg::Missing(format!("{} ended with {s}", typed(&cmd))),
        Err(e) => Ffmpeg::Missing(format!("{} did not start: {e}", typed(&cmd))),
    }
}

/// The agents that have the skill on this machine, and those whose copy is another version's.
pub fn installed() -> (Vec<String>, Vec<String>) {
    let own = var("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home().join(".claude"));
    let text = skill_text(&own_place());
    let mut sharing = sharing_here(&home(), &config());
    if sharing.is_empty() {
        sharing.push("Codex");
    }
    [("Claude Code", own), ("Cursor", home().join(".cursor"))]
        .into_iter()
        .chain(sharing.into_iter().map(|n| (n, home().join(".agents"))))
        .map(|(agent, d)| (agent.to_string(), d.join("skills").join(NAME)))
        .filter(|(_, d)| is_ours(d))
        .fold((vec![], vec![]), |mut all, (agent, d)| {
            let same = std::fs::read_to_string(d.join("SKILL.md")).is_ok_and(|t| t == text);
            if same { &mut all.0 } else { &mut all.1 }.push(agent);
            all
        })
}

/// Where only some folders may be touched, a home folder and the system's own programs are not among them.
pub fn writes_outside(command: &str) {
    let limit = std::env::var(ffskill::bounds::ROOTS_ENV).unwrap_or_default();
    if !limit.trim().is_empty() && !st().dry_run {
        die_hint(
            format!(
                "{command} puts files outside the folders {} allows",
                ffskill::bounds::ROOTS_ENV
            ),
            format!("run ffmpeg-skill {command} yourself, in a terminal, without that variable"),
        );
    }
}

/// Where the skill is from `setup`: who reads it there, and the folder. `named` are those that were given with --dir.
/// A link belongs to whoever made it.
pub fn agents_with_it(named: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let usual = [
        ("Claude Code", var("CLAUDE_CONFIG_DIR")),
        ("Claude Code", Some(home().join(".claude"))),
        ("Cursor", Some(home().join(".cursor"))),
        (
            "the agents that read ~/.agents/skills",
            Some(home().join(".agents")),
        ),
    ];
    let usual = usual.into_iter().filter_map(|(who, d)| {
        let d = d?.join("skills").join(NAME);
        Some((who.to_string(), d))
    });
    let named = named.iter().map(|d| (d.display().to_string(), d.clone()));
    let mut seen = vec![];
    usual
        .chain(named)
        .filter(|(_, d)| is_ours(d) && !d.is_symlink())
        .filter(|(_, d)| {
            let real = std::fs::canonicalize(d).unwrap_or_else(|_| d.clone());
            let new = !seen.contains(&real);
            seen.push(real);
            new
        })
        .collect()
}

/// The files `setup` writes into such a folder.
pub fn files_of(folder: &Path) -> [PathBuf; 2] {
    MANAGED.map(|n| folder.join(n))
}

/// A file: where it is, and what is there, or that there is none.
pub type Was = (PathBuf, Option<Thing>);

#[derive(Clone, Debug, PartialEq)]
pub enum Thing {
    /// What is in it and who may read it.
    File(Vec<u8>, std::fs::Permissions),
    /// A link, and where it leads.
    Link(PathBuf),
}

impl Thing {
    /// What is at a path now.
    pub fn at(p: &Path) -> io::Result<Option<Thing>> {
        let read = || -> io::Result<Thing> {
            if p.symlink_metadata()?.is_symlink() {
                return Ok(Thing::Link(std::fs::read_link(p)?));
            }
            Ok(Thing::File(
                std::fs::read(p)?,
                std::fs::metadata(p)?.permissions(),
            ))
        };
        match read() {
            Ok(thing) => Ok(Some(thing)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The same, whoever may read it.
    fn same(&self, other: &Thing) -> bool {
        match (self, other) {
            (Thing::File(a, _), Thing::File(b, _)) => a == b,
            _ => self == other,
        }
    }

    /// Put it where nothing is.
    pub fn put(&self, at: &Path) -> io::Result<()> {
        match self {
            Thing::File(text, who) => ffskill::os::write_private(&at.to_string_lossy(), text)
                .and_then(|()| std::fs::set_permissions(at, who.clone())),
            Thing::Link(to) => ffskill::os::link_to(to, at),
        }
    }
}

/// The program and the files as they were: `kept` is a copy of the one.
pub fn as_before(kept: &Path, files: &[Was]) -> io::Result<()> {
    let same = std::fs::read(own_place()).ok() == std::fs::read(kept).ok();
    let mut all = if same {
        Ok(())
    } else {
        put_program(kept, &own_place())
    };
    for (at, was) in files {
        let same = match (Thing::at(at), was) {
            (Ok(Some(now)), Some(was)) => now.same(was),
            (Ok(None), None) => true,
            _ => false,
        };
        if same {
            continue;
        }
        let put = match was {
            None => std::fs::remove_file(at),
            Some(was) => {
                let new = at.with_extension(format!("new-{}", std::process::id()));
                let put = was.put(&new).and_then(|()| std::fs::rename(&new, at));
                put.inspect_err(|_| {
                    let _ = std::fs::remove_file(&new);
                })
            }
        };
        all = all.and(put);
    }
    // a second name of the same file, on Windows, is the one that was put there last
    if !same && !cfg!(unix) {
        let program = own_place();
        let named = path_folder().map(|d| d.join(ffskill::os::program(NAME)));
        if let Some(at) = named.filter(|at| is_our_link(at, &program))
            && put_on_path(&program).is_none()
        {
            let why = format!("{} is another version's", at.display());
            all = all.and(Err(io::Error::other(why)));
        }
    }
    all
}

pub fn run(a: &Parsed) {
    writes_outside("setup");
    // an update that was stopped is not undone meanwhile
    let _still = crate::update::sets_up();
    let all = targets(a);
    for t in &all {
        if let Some(backup) = interrupted(&t.folder) {
            die_hint(
                format!(
                    "a previous setup may be unfinished for {}",
                    t.folder.display()
                ),
                format!(
                    "when no setup is running, check the original files in {}. Restore missing files, move the backup somewhere safe, then retry",
                    backup.display()
                ),
            );
        }
    }
    if let Some(t) = all
        .iter()
        .find(|t| t.folder.exists() && !is_ours(&t.folder) && !has_room(&t.folder))
    {
        die_hint(
            format!(
                "{} is there and is not this skill: it was left as it is",
                t.folder.display()
            ),
            "--dir FOLDER puts the skill somewhere else",
        );
    }
    if a.flag("uninstall") {
        return uninstall(a, &all);
    }
    // Check every destination before updating the program or any agent.
    let replace: Vec<_> = all
        .iter()
        .map(|t| {
            replacements(&t.folder).unwrap_or_else(|e| die(format!("{}: {e}", t.folder.display())))
        })
        .collect();
    let links: Vec<bool> = all.iter().map(|t| t.folder.is_symlink()).collect();
    let old: Vec<_> = all.iter().map(|t| of_version_4(&t.folder)).collect();
    let program = own_place();
    let say = |lines: &[String], doc: Value| {
        if st().json {
            println!("{doc}");
        } else {
            lines.iter().for_each(|l| println!("{l}"));
        }
    };
    let places = |t: &[Target]| -> Vec<Value> {
        t.iter()
            .enumerate()
            .map(|(i, t)| {
                let mut doc = json!({"agent":t.agent,"folder":t.folder});
                if st().dry_run && !replace[i].is_empty() {
                    doc["replace"] = json!(replace[i]);
                }
                if links[i] {
                    doc["replaces_link"] = json!(true);
                }
                if !old[i].is_empty() {
                    doc["left_from_version_4"] = json!(old[i]);
                }
                doc
            })
            .collect()
    };
    if st().dry_run {
        let mut lines: Vec<String> = all
            .iter()
            .map(|t| {
                format!(
                    "would put the skill for {} in {}",
                    t.agent,
                    t.folder.display()
                )
            })
            .collect();
        for (t, files) in all.iter().zip(&replace) {
            if !files.is_empty() {
                lines.push(format!(
                    "would replace {} in {}; other files stay",
                    files.join(", "),
                    t.folder.display()
                ));
            }
        }
        for t in all.iter().zip(&links).filter(|(_, link)| **link) {
            lines.push(format!(
                "would put a folder in place of the link {}; what it points to stays",
                t.0.folder.display()
            ));
        }
        lines.push(format!("would put the program in {}", program.display()));
        let missing = ["ffmpeg", "ffprobe"]
            .iter()
            .any(|n| ffskill::os::which(n).is_none());
        if missing {
            lines.push(match ffmpeg_command() {
                Ok(c) if !a.flag("no_ffmpeg") => format!(
                    "would run {}",
                    c.iter()
                        .map(|s| s.to_string_lossy())
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
                Ok(_) => "FFmpeg is missing and would not be installed".into(),
                Err(why) => format!("FFmpeg is missing: {why}"),
            });
        }
        return say(
            &lines,
            json!({"status": "completed", "dry_run": true, "skills": places(&all), "program": program, "ffmpeg_missing": missing}),
        );
    }
    if let Err(e) = std::env::current_exe().and_then(|me| put_program(&me, &program)) {
        die(format!(
            "the program could not be put in {}: {e}",
            program.display()
        ));
    }
    let on_path = put_on_path(&program);
    let text = skill_text(&program);
    let mut lines = vec![];
    for t in &all {
        if let Err(e) = put_skill(&t.folder, &text) {
            die(format!(
                "the skill could not be put in {}: {e}",
                t.folder.display()
            ));
        }
        lines.push(format!(
            "{}: the skill is in {}",
            t.agent,
            t.folder.display()
        ));
    }
    for (t, files) in all.iter().zip(&old).filter(|(_, f)| !f.is_empty()) {
        lines.push(format!(
            "! left from version 4 in {} and used no more: {}; delete them unless you changed them",
            t.folder.display(),
            files.join(", ")
        ));
    }
    if let Some(d) = a.str("dir") {
        crate::update::remember(&PathBuf::from(d).join(NAME));
    }
    lines.push(match &on_path {
        Some(at) => format!("program: {NAME}, by {}", at.display()),
        None => format!(
            "program: {} (the skill knows; to type {NAME} yourself, add that folder to PATH)",
            program.display()
        ),
    });
    let got = ffmpeg(a);
    let ready = matches!(got, Ffmpeg::Here);
    match &got {
        Ffmpeg::Here => {}
        Ffmpeg::NextTerminal => {
            lines.push("FFmpeg is installed; open a new terminal so that it is found".into())
        }
        Ffmpeg::Old(why) => lines.push(format!(
            "! {why}. On {}:\n{}",
            ffskill::os::SYSTEM,
            ffskill::os::UPGRADE_HINT
        )),
        Ffmpeg::Missing(why) => lines.push(format!(
            "! FFmpeg is still missing, and nothing works without it -> {why}"
        )),
    }
    if ready {
        lines.push(String::new());
        lines.push("Done. Ask your agent for something like: make this video vertical and put captions on it.".into());
        lines.push(format!("Later, for a new version: {NAME} update (or by itself, once a day: {NAME} update --auto on)"));
        if listen::model(None).is_none() {
            lines.push(format!(
                "For captions from what is said, once: {NAME} setup speech (250 MB)"
            ));
        }
    }
    let state = match got {
        Ffmpeg::Here => "present",
        Ffmpeg::NextTerminal => "new_terminal",
        Ffmpeg::Old(_) => "unsupported",
        Ffmpeg::Missing(_) => "missing",
    };
    say(
        &lines,
        json!({"status": "completed", "skills": places(&all), "program": program, "on_path": on_path, "ffmpeg": state}),
    );
    if matches!(state, "missing" | "unsupported") {
        std::process::exit(1);
    }
}

fn uninstall(a: &Parsed, all: &[Target]) {
    let mut gone = vec![];
    let mut take = |p: &Path| {
        if p.symlink_metadata().is_err() {
            return;
        }
        if !st().dry_run
            && let Err(e) = remove(p)
        {
            die(format!("{} could not be removed: {e}", p.display()));
        }
        gone.push(p.to_path_buf());
    };
    // who else loses it: the folder in ~/.agents is read by more than the one that was named
    let shared = home().join(".agents").join("skills").join(NAME);
    let mut too = vec![];
    if named(a)
        && !a.flag("all")
        && shared.symlink_metadata().is_ok()
        && all.iter().any(|t| t.folder == shared)
    {
        too = sharing_here(&home(), &config());
        too.retain(|name| !SHARING.iter().any(|(f, n)| n == name && a.flag(f)));
    }
    // what setup wrote goes, and the folder with it unless something else is in it
    let mut stays = vec![];
    for t in all {
        let folder = &t.folder;
        let others: Vec<String> = match std::fs::read_dir(folder) {
            Ok(d) if !folder.is_symlink() => d
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !MANAGED.contains(&n.as_str()))
                .collect(),
            _ => vec![],
        };
        if others.is_empty() {
            take(folder);
        } else {
            MANAGED.iter().for_each(|n| take(&folder.join(n)));
            stays.push((folder.clone(), others));
        }
    }
    // named agents: the others keep using the program
    let everything = (a.flag("all") || !named(a)) && !a.flag("project") && a.str("dir").is_none();
    if everything {
        let program = own_place();
        if let Some(at) = path_folder().map(|d| d.join(ffskill::os::program(NAME)))
            && is_our_link(&at, &program)
        {
            take(&at);
        }
        take(&program);
        crate::update::leftovers().iter().for_each(|p| take(p));
        // one that still runs cannot go, and is nothing to stop for
        let folders = [own_place().parent().map(PathBuf::from), path_folder()];
        for old in folders.iter().flatten().flat_map(|d| moved_aside(d)) {
            if !st().dry_run {
                let _ = std::fs::remove_file(old);
            }
        }
        // A caller-selected model root can be shared with unrelated programs.
        // Only the default application directory belongs to setup.
        if var("FFMPEG_SKILL_MODELS").is_none() {
            take(&listen::own_folder().join("models"));
        }
        if !st().dry_run {
            // what is empty now goes too
            let own = listen::own_folder();
            let _ = std::fs::remove_dir(own.join("bin"));
            let _ = std::fs::remove_dir(own);
        }
    }
    if st().json {
        println!(
            "{}",
            json!({"status": "completed", "dry_run": st().dry_run, "removed": gone, "also_read_by": too, "left": stays.iter().map(|s| &s.0).collect::<Vec<_>>()})
        );
    } else if gone.is_empty() {
        println!("there was nothing to remove");
    } else {
        let word = if st().dry_run {
            "would remove"
        } else {
            "removed"
        };
        gone.iter().for_each(|p| println!("{word} {}", p.display()));
        for (folder, files) in &mut stays {
            files.sort();
            println!(
                "not from setup, so left in {}: {}",
                folder.display(),
                files.join(", ")
            );
        }
        if !too.is_empty() {
            println!("{} read the skill there too", too.join(", "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_skill_says_where_the_program_is() {
        assert_eq!(SKILL.matches(FIND_IT).count(), 1);
        let t = skill_text(Path::new("/home/a b/bin/ffmpeg-skill"));
        assert!(t.contains("(when it is not found: `\"/home/a b/bin/ffmpeg-skill\"`)"));
        assert!(!t.contains("npx"));
    }

    #[test]
    fn the_agents_that_share_a_folder_are_known_by_their_own() {
        let d = std::env::temp_dir().join(format!("ffskill-agents-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let config = d.join("settings");
        assert!(sharing_here(&d, &config).is_empty());
        std::fs::create_dir_all(config.join("muse")).unwrap();
        std::fs::create_dir_all(d.join(".gemini")).unwrap();
        assert_eq!(sharing_here(&d, &config), ["Gemini CLI", "Muse Code"]);
        for f in [
            d.join(".codex"),
            d.join(".copilot"),
            config.join("opencode"),
        ] {
            std::fs::create_dir_all(f).unwrap();
        }
        assert_eq!(sharing_here(&d, &config), SHARING.map(|(_, name)| name));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_skill_replaces_its_older_self_and_nothing_else() {
        let d = std::env::temp_dir().join(format!("ffskill-setup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let folder = d.join(NAME);
        std::fs::create_dir_all(folder.join("scripts")).unwrap();
        assert!(!is_ours(&folder) && !is_empty(&folder));
        std::fs::write(
            folder.join("SKILL.md"),
            format!("---\nname: {NAME}\n---\nold"),
        )
        .unwrap();
        assert!(is_ours(&folder));
        put_skill(&folder, "new").unwrap();
        assert_eq!(
            std::fs::read_to_string(folder.join("SKILL.md")).unwrap(),
            "new"
        );
        assert!(folder.join("scripts").is_dir());
        // Missing staged LICENSE after installing SKILL.md forces rollback.
        let stage = d.join("incomplete");
        std::fs::create_dir(&stage).unwrap();
        std::fs::write(stage.join("SKILL.md"), "partial").unwrap();
        assert!(replace_skill(&folder, &stage, &MANAGED).is_err());
        assert_eq!(
            std::fs::read_to_string(folder.join("SKILL.md")).unwrap(),
            "new"
        );
        assert_eq!(
            std::fs::read_to_string(folder.join("LICENSE")).unwrap(),
            LICENSE
        );
        std::fs::remove_dir_all(stage).unwrap();
        assert_eq!(
            std::fs::read_dir(&d).unwrap().count(),
            1,
            "nothing stays beside it"
        );
        // A setup stopped while it staged leaves the name this process would take.
        let stopped = d.join(format!("{NAME}.tmp-{}", std::process::id()));
        std::fs::create_dir(&stopped).unwrap();
        std::fs::write(stopped.join("SKILL.md"), "stopped").unwrap();
        assert!(interrupted(&folder).is_none());
        put_skill(&folder, "newer").unwrap();
        assert_eq!(
            std::fs::read_to_string(folder.join("SKILL.md")).unwrap(),
            "newer"
        );
        assert_eq!(
            std::fs::read_to_string(stopped.join("SKILL.md")).unwrap(),
            "stopped"
        );
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        std::fs::remove_dir_all(&stopped).unwrap();
        // Where the new folder cannot take the link's place, the link is there again.
        #[cfg(unix)]
        {
            let link = d.join("other").join(NAME);
            std::fs::create_dir(d.join("other")).unwrap();
            std::os::unix::fs::symlink(&folder, &link).unwrap();
            assert!(replace_link(&link, &d.join("not there")).is_err());
            assert_eq!(std::fs::read_link(&link).unwrap(), folder);
            assert_eq!(std::fs::read_dir(d.join("other")).unwrap().count(), 1);
        }
        std::fs::remove_dir_all(d).unwrap();
    }
}
