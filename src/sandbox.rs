//! FFmpeg shut in while it works: a clip made to break its decoder finds no other file, no network and no other
//! program. What a run may open is what its command names (inputs, the files of a concat list, letters, colour
//! tables), the system's libraries and letters, and, to write, its own output. Linux has this without anything
//! being installed (Landlock and seccomp); elsewhere FFmpeg runs as it always did, and `doctor` says so.

use crate::runner::{basename, dirname, realpath};
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;
use std::sync::{LazyLock, Mutex, MutexGuard};

pub const ENV: &str = "FFMPEG_SKILL_SANDBOX";

/// Files a command names in a way of its own (`prove` runs what somebody typed).
static MORE: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// What filter graphs name: as it is written there, and the file it is.
/// Where another tool planned the graph this one runs (render's one pass), what it named comes with it.
static NAMED: LazyLock<Mutex<BTreeMap<String, String>>> =
    LazyLock::new(|| Mutex::new(crate::stage::named()));

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A file every command from here on may read.
pub fn reads(path: &str) {
    held(&MORE).insert(crate::runner::abspath(path));
}

/// `written` stands for `path` in a filter graph: the command it is in may read that.
pub fn named(written: &str, path: &str) {
    held(&NAMED).insert(written.into(), crate::runner::abspath(path));
}

/// What is named so far, for the tool that runs a graph planned here.
pub fn names() -> BTreeMap<String, String> {
    held(&NAMED).clone()
}

/// What another tool named in the graph it planned.
pub fn take(names: &serde_json::Value) {
    held(&NAMED).extend(crate::stage::pairs(names));
}

/// The first FFmpeg can start before the call's own words are read: --json is looked for here.
fn stop(why: String) -> ! {
    if crate::args::argv()
        .iter()
        .any(|w| w == "--json" || w == "--json-brief")
    {
        crate::state::st().json = true;
    }
    crate::state::die(why)
}

/// Why no program can be shut in here; None where one can.
fn open_because() -> Option<String> {
    match std::env::var(ENV).unwrap_or_default().trim() {
        "off" => return Some(format!("{ENV}=off")),
        "" | "on" | "require" => {}
        other => stop(format!(
            "{ENV} is on, off or require (no FFmpeg without it), not {other:?}"
        )),
    }
    if crate::os::WINDOWS || cfg!(target_os = "macos") {
        return Some("not built for this system yet".into());
    }
    linux::missing().map(Into::into)
}

/// A run that is shut in, or not. An output that had to be there before the start is taken away again where nothing
/// was written into it: a file that is there says that something came out.
#[derive(Default)]
#[must_use]
pub struct Held {
    pub shut_in: bool,
    made: Vec<String>,
}

impl Held {
    /// Started by somebody who does not say when it has ended: what was made is left.
    pub fn stays(mut self) {
        self.made.clear();
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        for file in &self.made {
            if std::fs::metadata(file).is_ok_and(|m| m.len() == 0) {
                let _ = std::fs::remove_file(file);
            }
        }
    }
}

/// The same, by a [`Command`] that is ready but for its start, and writes no file of somebody's.
pub fn confined(mut program: Command) -> Command {
    let words = std::iter::once(program.get_program()).chain(program.get_args());
    let cmd: Vec<String> = words.map(|w| w.to_string_lossy().into_owned()).collect();
    confine(&mut program, &cmd, None).stays();
    program
}

/// Shut in the ffmpeg or ffprobe `program` is about to start with `cmd`, in `folder` where it does not work in ours.
/// What comes back is kept until it has ended.
pub fn confine(program: &mut Command, cmd: &[String], folder: Option<&str>) -> Held {
    let name = basename(&cmd[0]);
    let ours = name.starts_with("ffmpeg-skill")
        || std::path::Path::new(&cmd[0]) == crate::os::own_program().as_path();
    if ours || !(name.starts_with("ffmpeg") || name.starts_with("ffprobe")) {
        return Held::default(); // a tool of ours shuts in the ffmpeg it starts itself
    }
    let needed = || std::env::var(ENV).is_ok_and(|v| v.trim() == "require");
    let refuse = |why: &str| -> ! {
        stop(format!(
            "{ENV}=require, and FFmpeg cannot be shut in here: {why}"
        ))
    };
    let open = open_because()
        .or_else(|| on_the_card(cmd).then(|| "the graphics card is used".to_string()))
        .or_else(|| unfit(&cmd[0]));
    if let Some(why) = open {
        if needed() {
            refuse(&why);
        }
        return Held::default();
    }
    let mut paths = Paths::of(cmd, folder);
    let mut made = std::mem::take(&mut paths.made);
    let rules = linux::rules(&paths);
    if let Some(file) = linux::out_of_reach(&rules, &paths) {
        // a file system that hands out a new number at every look (9p: the drives of Windows under WSL)
        let why = format!("the file system {file} is on does not take it");
        if needed() {
            refuse(&why);
        }
        crate::state::note(format!("FFmpeg is not shut in: {why}"));
        made.clear();
        return Held::default();
    }
    linux::shut_in(program, rules);
    Held {
        shut_in: true,
        made,
    }
}

/// A word more where what ffmpeg says may come from being shut in.
pub fn refused(said: &str) -> &'static str {
    let held = ["Permission denied", "Operation not permitted"];
    if held.iter().any(|w| said.contains(w)) {
        "\nFFmpeg sees only the files of its own run here; FFMPEG_SKILL_SANDBOX=off starts it without that"
    } else {
        ""
    }
}

/// A command for the graphics card: its driver opens what no list names. Said by the codec and by options of their
/// own, never by a name or a title somebody gave.
fn on_the_card(cmd: &[String]) -> bool {
    const CODECS: [&str; 6] = ["nvenc", "cuvid", "vaapi", "_qsv", "_amf", "_vulkan"];
    const OPTIONS: [&str; 5] = [
        "-hwaccel",
        "-init_hw_device",
        "-filter_hw_device",
        "-vaapi_device",
        "-qsv_device",
    ];
    cmd.windows(2).any(|w| {
        let option = w[0].split(':').next().unwrap_or_default();
        let codec = ["-c", "-codec", "-vcodec"].contains(&option);
        OPTIONS.contains(&option) || codec && CODECS.iter().any(|c| w[1].contains(c))
    })
}

/// Why this ffmpeg cannot be shut in. A script or a snap starts another program: which one, nobody but it knows.
/// One that brings libraries from a place of its own, and a script among the system's programs, is asked whether it
/// still answers.
fn unfit(exe: &str) -> Option<String> {
    use std::io::Read;
    static KNOWN: Mutex<BTreeMap<String, Option<String>>> = Mutex::new(BTreeMap::new());
    let real = realpath(exe);
    let mut known = held(&KNOWN);
    let found = known.entry(real.clone()).or_insert_with(|| {
        let another = Some(format!("{exe} starts another program"));
        let mut head = vec![];
        if let Ok(f) = std::fs::File::open(&real) {
            let _ = f.take(1 << 16).read_to_end(&mut head);
        }
        let systems = SYSTEM
            .iter()
            .any(|d| std::path::Path::new(&real).starts_with(d));
        let script = head.starts_with(b"#!");
        if real.starts_with("/snap/") || basename(&real) == "snap" || script && !systems {
            return another;
        }
        if !script && systems && !searches(&real, &head) {
            return None;
        }
        (!answers(exe)).then(|| format!("{exe} does not start when it is shut in"))
    });
    found.clone()
}

/// Does this program say itself where its libraries are (DT_RPATH, DT_RUNPATH)? Yes where nobody can tell.
fn searches(file: &str, head: &[u8]) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let number = |from: &[u8], at: usize, long: usize| -> Option<u64> {
        let mut whole = [0u8; 8];
        whole[..long].copy_from_slice(from.get(at..at + long)?);
        Some(u64::from_le_bytes(whole))
    };
    let read = || -> Option<bool> {
        if !head.starts_with(b"\x7fELF\x02\x01") {
            return None;
        }
        let (table, each, n) = (
            number(head, 32, 8)? as usize,
            number(head, 54, 2)? as usize,
            number(head, 56, 2)? as usize,
        );
        for at in (0..n).map(|i| table + i * each) {
            if number(head, at, 4)? != 2 {
                continue; // not PT_DYNAMIC
            }
            let (from, long) = (number(head, at + 8, 8)?, number(head, at + 32, 8)?);
            let mut f = std::fs::File::open(file).ok()?;
            f.seek(SeekFrom::Start(from)).ok()?;
            let mut all = vec![];
            f.take(long.min(1 << 16)).read_to_end(&mut all).ok()?;
            let entries = all.as_chunks::<16>().0.iter();
            let mut tags = entries.filter_map(|e| number(e, 0, 8));
            return Some(tags.any(|t| t == 15 || t == 29));
        }
        Some(false) // all it needs is in it
    };
    read().unwrap_or(true)
}

/// Does it still say its version when it is shut in?
fn answers(exe: &str) -> bool {
    use std::process::Stdio;
    let cmd = [exe.to_string(), "-version".into()];
    let mut program = Command::new(exe);
    linux::shut_in(&mut program, linux::rules(&Paths::of(&cmd, None)));
    let ran = program
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    ran.status().is_ok_and(|s| s.success())
}

/// Why the FFmpeg of this machine is not shut in; None where it is.
pub fn open_here() -> Option<String> {
    open_because().or_else(|| {
        ["ffmpeg", "ffprobe"]
            .iter()
            .find_map(|t| unfit(&crate::runner::which(t)?))
    })
}

/// What one run may open.
#[derive(Default, Debug)]
struct Paths {
    runs: BTreeSet<String>,
    reads: BTreeSet<String>,
    writes: BTreeSet<String>,
    /// Outputs that were made, empty, so that a right can be tied to them.
    made: Vec<String>,
}

const SYSTEM: [&str; 10] = [
    "/usr",
    "/lib",
    "/lib32",
    "/lib64",
    "/bin",
    "/nix/store",
    "/gnu/store",
    "/home/linuxbrew/.linuxbrew",
    "/run/current-system",
    "/etc/alternatives",
];
const SYSTEM_READS: [&str; 8] = [
    "/etc/ld.so.cache",
    "/etc/localtime",
    "/dev/urandom",
    "/dev/random",
    "/proc/cpuinfo",
    "/proc/stat",
    "/proc/meminfo",
    "/sys/devices/system", // how many processors, and where: encoders divide their work by it
];

impl Paths {
    fn of(cmd: &[String], folder: Option<&str>) -> Paths {
        let mut p = Paths::default();
        let at = |path: &str| {
            let path = path.strip_prefix("file:").unwrap_or(path);
            match folder {
                Some(d) => crate::os::path_join(d, path),
                None => crate::runner::abspath(path),
            }
        };
        p.runs.extend(SYSTEM.map(String::from));
        p.reads.extend(SYSTEM_READS.map(String::from));
        p.writes.insert(crate::os::DEVNULL.into());
        let exe = realpath(&cmd[0]);
        let home = dirname(&exe);
        let prefix = (basename(&home) == "bin").then(|| dirname(&home));
        if let Some(prefix) = &prefix {
            p.runs
                .extend(["lib", "lib64"].map(|l| crate::os::path_join(prefix, l)));
        }
        p.runs.insert(exe);
        let libraries = std::env::var("LD_LIBRARY_PATH").unwrap_or_default();
        p.runs.extend(
            libraries
                .split(':')
                .filter(|d| d.starts_with('/'))
                .map(String::from),
        );
        p.runs.extend(LIBRARIES.iter().cloned());
        p.reads.extend(held(&MORE).iter().cloned());
        p.reads.extend(held(&MORE).iter().flat_map(|d| linked(d)));
        // the graphs, also one so long that it is in a file (longfilter)
        let graph = |i: usize| {
            let file = cmd[i - 1].starts_with("-/filter")
                || cmd[i - 1].starts_with("-filter") && cmd[i - 1].contains("_script");
            let text = file.then(|| std::fs::read_to_string(at(&cmd[i])).ok());
            text.flatten().unwrap_or_else(|| cmd[i].clone())
        };
        let graphs: Vec<String> = (1..cmd.len()).map(graph).collect();
        for (written, path) in held(&NAMED).iter() {
            if graphs.iter().any(|g| g.contains(written.as_str())) {
                // a filter writes too, as the first pass of stabilize does: into a folder of the run's own
                p.writes.extend(crate::files::folder_of(path));
                p.reads.insert(path.clone());
                p.reads.extend(linked(path));
            }
        }
        if let Some(d) = folder {
            p.writes.insert(crate::runner::abspath(d));
        }
        let (mut format, n) = ("", cmd.len());
        for i in 1..n {
            let (before, word) = (cmd[i - 1].as_str(), cmd[i].as_str());
            if before == "-f" {
                format = word;
            }
            if before == "-i" {
                if format != "lavfi" {
                    p.input(&at(word), format == "concat");
                }
                format = "";
            } else if ["-passlogfile", "-hls_segment_filename"].contains(&before) {
                p.writes.insert(dirname(&at(word)));
            } else if i == n - 1
                && !word.starts_with('-')
                && basename(&cmd[0]).starts_with("ffmpeg")
            {
                let several = numbered(word) && !cmd.iter().any(|w| w == "-update")
                    || ["hls", "dash", "segment", "stream_segment"].contains(&format)
                    || [".m3u8", ".mpd"].iter().any(|e| word.ends_with(e));
                let replaces = cmd.iter().any(|w| w == "-y");
                p.output(&realpath(&at(word)), several || !replaces, word);
            } else if word.len() < 4096 && !word.starts_with('-') {
                let path = at(word);
                if std::path::Path::new(&path).is_file() {
                    // one run can write two files: each has a hidden name of its own by now
                    if basename(&path).contains(".ffskill-") {
                        p.writes.insert(path);
                    } else {
                        p.input(&path, false);
                    }
                }
            }
        }
        if graphs.iter().any(|g| writes_letters(g)) {
            let (reads, writes) = letters(prefix.as_deref());
            p.reads.extend(reads);
            p.writes.extend(writes);
        }
        p
    }

    /// Its own file, and no other beside it: a right is tied to what is there, so the file is made first.
    fn output(&mut self, path: &str, several: bool, word: &str) {
        let scheme = word.split_once(':').is_some_and(|(s, _)| {
            s != "file" && s.len() > 1 && s.chars().all(|c| c.is_ascii_alphanumeric())
        });
        if scheme && !std::path::Path::new(path).exists() {
            return; // pipe:1
        }
        if let Some(own) = crate::files::folder_of(path) {
            self.writes.insert(own);
        } else if several {
            self.writes.insert(dirname(path));
        } else if std::fs::metadata(path).is_ok_and(|m| !m.is_dir()) {
            self.writes.insert(path.into());
        } else if crate::files::empty(path).is_ok() {
            self.made.push(path.into());
            self.writes.insert(path.into());
        }
    }

    fn input(&mut self, path: &str, list: bool) {
        // pictures in a row, and a file that names others beside it
        let several = [".m3u8", ".mpd", ".idx"]
            .iter()
            .any(|e| path.to_lowercase().ends_with(e));
        if several || (!std::path::Path::new(path).exists() && path.contains(['%', '*', '?', '[']))
        {
            self.reads.insert(dirname(path));
        }
        self.reads.insert(path.into());
        if list && let Ok(text) = std::fs::read_to_string(path) {
            let folder = dirname(path);
            for line in text.lines() {
                if let Some(name) = line.trim_start().strip_prefix("file ") {
                    self.reads
                        .insert(crate::os::path_join(&folder, &unquoted(name.trim())));
                }
            }
        }
    }
}

/// The folders the system's loader looks in besides its own (/etc/ld.so.conf).
static LIBRARIES: LazyLock<Vec<String>> = LazyLock::new(|| {
    let (mut found, mut files) = (vec![], vec!["/etc/ld.so.conf".to_string()]);
    let mut i = 0;
    while i < files.len() && i < 200 {
        let text = std::fs::read_to_string(&files[i]).unwrap_or_default();
        for line in text
            .lines()
            .map(|l| l.split('#').next().unwrap_or("").trim())
        {
            if let Some(more) = line.strip_prefix("include ") {
                files.extend(beside(more.trim()));
            } else if line.starts_with('/') {
                found.push(line.to_string());
            }
        }
        i += 1;
    }
    found
});

/// The files of a `folder/*.conf`, or the one file that is named.
fn beside(pattern: &str) -> Vec<String> {
    let Some((folder, "*.conf")) = pattern.rsplit_once('/') else {
        return vec![pattern.into()];
    };
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    all.map(|e| crate::os::path_join(folder, &e.file_name().to_string_lossy()))
        .filter(|p| p.ends_with(".conf"))
        .collect()
}

type Letters = (BTreeSet<String>, BTreeSet<String>);

/// What fontconfig reads and writes for an ffmpeg under `prefix`: its files as they name each other, the folders of
/// letters they name, and what it keeps of them.
fn letters(prefix: Option<&str>) -> Letters {
    static KNOWN: Mutex<BTreeMap<String, Letters>> = Mutex::new(BTreeMap::new());
    let key = prefix.unwrap_or_default().to_string();
    held(&KNOWN)
        .entry(key)
        .or_insert_with(|| {
            let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
            let mut start = vec!["/etc/fonts/fonts.conf".to_string()];
            let under = |d: &str, n: &str| crate::os::path_join(d, n);
            start.extend(prefix.map(|p| under(p, "etc/fonts/fonts.conf")));
            start.extend(var("FONTCONFIG_PATH").map(|p| under(&p, "fonts.conf")));
            start.extend(var("FONTCONFIG_FILE"));
            fontconfig(start, &var)
        })
        .clone()
}

fn fontconfig(mut files: Vec<String>, var: &dyn Fn(&str) -> Option<String>) -> Letters {
    let join = crate::os::path_join;
    let home = var("HOME").unwrap_or_else(|| "/".into());
    let of = |name: &str, otherwise: &str| var(name).unwrap_or_else(|| join(&home, otherwise));
    let (mut reads, mut writes) = (BTreeSet::new(), BTreeSet::new());
    reads.extend([
        "/etc/fonts".into(),
        join(&of("XDG_DATA_HOME", ".local/share"), "fonts"),
        join(&home, ".fonts"),
    ]);
    writes.insert(join(&of("XDG_CACHE_HOME", ".cache"), "fontconfig"));
    let mut i = 0;
    while i < files.len() && i < 1000 {
        let file = crate::runner::abspath(&files[i]);
        i += 1;
        if files[..i - 1].contains(&files[i - 1]) {
            continue;
        }
        if std::path::Path::new(&file).is_dir() {
            files.extend(beside(&join(&file, "*.conf")));
            reads.insert(file);
            continue;
        }
        let Ok(mut text) = std::fs::read_to_string(&file) else {
            continue;
        };
        while let Some(from) = text.find("<!--") {
            let to = text[from..]
                .find("-->")
                .map_or(text.len(), |n| from + n + 3);
            text.replace_range(from..to, "");
        }
        let folder = dirname(&file);
        for (tag, base) in [
            ("dir", of("XDG_DATA_HOME", ".local/share")),
            ("cachedir", of("XDG_CACHE_HOME", ".cache")),
            ("include", of("XDG_CONFIG_HOME", ".config")),
        ] {
            for part in text.split(&format!("<{tag}")).skip(1) {
                let Some((said, rest)) = part.split_once('>') else {
                    continue;
                };
                let Some((path, _)) = rest.split_once("</") else {
                    continue;
                };
                if !(said.is_empty() || said.starts_with(char::is_whitespace)) {
                    continue; // another word that begins like it
                }
                let path = plain(path.trim());
                let full = match path.strip_prefix('~') {
                    Some(rest) => join(&home, rest.trim_start_matches('/')),
                    None if said.contains("xdg") => join(&base, &path),
                    None if tag == "include" || said.contains("relative") => join(&folder, &path),
                    None => crate::runner::abspath(&path),
                };
                match tag {
                    "dir" => drop(reads.insert(full)),
                    "cachedir" => drop(writes.insert(full)),
                    _ => files.push(full),
                }
            }
        }
        reads.insert(file);
    }
    let more: Vec<String> = reads.iter().flat_map(|d| linked(d)).collect();
    reads.extend(more);
    (reads, writes)
}

/// Text of an XML file with its references as the letters they stand for: `&apos;`, `&#39;`, `&#x27;`.
fn plain(text: &str) -> String {
    let mut parts = text.split('&');
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let letter = part.split_once(';').and_then(|(name, rest)| {
            let number = match name.strip_prefix('#') {
                Some(n) => match n.strip_prefix('x') {
                    Some(hex) => u32::from_str_radix(hex, 16).ok(),
                    None => n.parse().ok(),
                },
                None => None,
            };
            let letter = match name {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                _ => char::from_u32(number?)?,
            };
            Some((letter, rest))
        });
        match letter {
            Some((letter, rest)) => {
                out.push(letter);
                out.push_str(rest);
            }
            None => {
                out.push('&');
                out.push_str(part);
            }
        }
    }
    out
}

/// Whether ffmpeg makes more than one file of this name: pictures by number, `%d` or `%03d`. A name that only has a % in
/// it is one file, and so is every name that is hidden until the file is whole (runner::one_file).
fn numbered(word: &str) -> bool {
    let name = basename(word);
    !name.contains(".ffskill-")
        && name.split('%').skip(1).any(|rest| {
            rest.trim_start_matches(|c: char| c.is_ascii_digit())
                .starts_with('d')
        })
}

/// Whether a filter of this graph writes letters, also under a name of its own (`subtitles@one=`).
fn writes_letters(graph: &str) -> bool {
    ["ass", "subtitles", "drawtext"].iter().any(|f| {
        graph.match_indices(f).any(|(i, _)| {
            let before = graph[..i].chars().next_back();
            !before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
                && graph[i + f.len()..].starts_with(['=', '@'])
        })
    })
}

/// The links in a folder of letters, where it is one: a right is tied to where a file is, not to where a link stands.
fn linked(folder: &str) -> Vec<String> {
    let (mut out, mut folders) = (vec![], vec![folder.to_string()]);
    while let Some(d) = folders.pop().filter(|_| out.len() < 10_000) {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let path = e.path().to_string_lossy().into_owned();
            match e.file_type() {
                Ok(t) if t.is_dir() => folders.push(path),
                Ok(t) if t.is_symlink() && (e.path().is_file() || e.path().is_dir()) => {
                    out.push(path)
                }
                _ => {}
            }
        }
    }
    out
}

/// A name of a concat list without its quotes: '...' as it stands, and \ before one letter outside them.
fn unquoted(name: &str) -> String {
    let (mut out, mut inside, mut letters) = (String::new(), false, name.chars());
    while let Some(c) = letters.next() {
        match c {
            '\'' => inside = !inside,
            '\\' if !inside => out.extend(letters.next()),
            c => out.push(c),
        }
    }
    out
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod linux {
    use super::Paths;
    use std::ffi::{CString, c_char, c_int, c_long, c_ulong, c_void};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::process::CommandExt;
    use std::sync::LazyLock;

    unsafe extern "C" {
        fn syscall(number: c_long, ...) -> c_long;
        fn open(path: *const c_char, flags: c_int, ...) -> c_int;
        fn prctl(option: c_int, ...) -> c_int;
        fn close(fd: c_int) -> c_int;
        fn getpid() -> c_int;
    }

    const O_PATH: c_int = 0o10_000_000;
    const O_CLOEXEC: c_int = 0o2_000_000;
    const CREATE_RULESET: c_long = 444;
    const ADD_RULE: c_long = 445;
    const RESTRICT_SELF: c_long = 446;

    // linux/landlock.h
    const EXECUTE: u64 = 1;
    const WRITE_FILE: u64 = 1 << 1;
    const READ_FILE: u64 = 1 << 2;
    const READ_DIR: u64 = 1 << 3;
    const TRUNCATE: u64 = 1 << 14;
    const OF_A_FILE: u64 = EXECUTE | WRITE_FILE | READ_FILE | TRUNCATE;

    #[repr(C)]
    struct Ruleset {
        files: u64,
        ports: u64,
        scoped: u64,
    }
    #[repr(C, packed)]
    struct Beneath {
        allowed: u64,
        folder: c_int,
    }

    // linux/filter.h, linux/seccomp.h
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Step {
        code: u16,
        yes: u8,
        no: u8,
        k: u32,
    }
    #[repr(C)]
    struct Program {
        length: u16,
        steps: *const Step,
    }

    /// Calls no run has a use for: another program (its memory, a signal to it, its turn at the disk), what all programs of
    /// a user share (SysV and POSIX messages, memory and semaphores, keys), the machine itself, where it runs as root
    /// (its clock, its name, its kernel), the network, and what Landlock holds back on no kernel or only on a newer one (the rights, owner and times of a file, emptying one by its name).
    #[cfg(target_arch = "x86_64")]
    mod call {
        pub const MACHINE: u32 = 0xC000_003E;
        /// socket, ptrace, process_vm_readv, process_vm_writev, io_uring_setup; kill, tkill, pidfd_send_signal,
        /// rt_sigqueueinfo, rt_tgsigqueueinfo; truncate; chmod, fchmod, fchmodat, fchmodat2, chown, fchown, lchown,
        /// fchownat; setxattr and its two kin, removexattr and its two; utime, utimes, futimesat, utimensat;
        /// setxattrat, removexattrat, file_setattr; ioprio_set; shmget, shmat, shmctl, semget, semop, semctl, semtimedop,
        /// msgget, msgsnd, msgrcv, msgctl, mq_open, mq_unlink; add_key, request_key, keyctl; reboot, kexec_load, kexec_file_load, init_module, finit_module, delete_module, settimeofday, clock_settime, adjtimex, clock_adjtime, sethostname, setdomainname,
        /// swapon, swapoff, acct, quotactl, quotactl_fd, bpf, perf_event_open, open_by_handle_at, vhangup, iopl, ioperm, syslog
        pub const REFUSED: [u32; 73] = [
            41, 101, 310, 311, 425, 62, 200, 424, 129, 297, 76, 90, 91, 268, 452, 92, 93, 94, 260,
            188, 189, 190, 197, 198, 199, 132, 235, 261, 280, 463, 466, 469, 251, 29, 30, 31, 64,
            65, 66, 220, 68, 69, 70, 71, 240, 241, 248, 249, 250, 169, 246, 320, 175, 313, 176,
            164, 227, 159, 305, 170, 171, 167, 168, 163, 179, 443, 321, 298, 304, 153, 172, 173,
            103,
        ];
        /// tgkill, prlimit64, sched_setparam, sched_setscheduler, sched_setaffinity, sched_setattr
        pub const ON_ITSELF: [u32; 6] = [234, 302, 142, 144, 203, 314];
        pub const SETPRIORITY: u32 = 141;
        pub const IOCTL: u32 = 16;
        pub const FCNTL: u32 = 72;
        /// open and openat, and where the flags of each stand
        pub const OPENS: [(u32, u32); 2] = [(2, 24), (257, 32)];
    }
    #[cfg(target_arch = "aarch64")]
    mod call {
        pub const MACHINE: u32 = 0xC000_00B7;
        pub const REFUSED: [u32; 65] = [
            198, 117, 270, 271, 425, 129, 130, 424, 138, 240, 45, 52, 53, 452, 55, 54, 5, 6, 7, 14,
            15, 16, 88, 463, 466, 469, 30, 194, 196, 195, 190, 193, 191, 192, 186, 189, 188, 187,
            180, 181, 217, 218, 219, 142, 104, 294, 105, 273, 106, 170, 112, 171, 266, 161, 162,
            224, 225, 89, 60, 443, 280, 241, 265, 58, 116,
        ];
        pub const ON_ITSELF: [u32; 6] = [131, 261, 118, 119, 122, 274];
        pub const SETPRIORITY: u32 = 140;
        pub const IOCTL: u32 = 29;
        pub const FCNTL: u32 = 25;
        pub const OPENS: [(u32, u32); 1] = [(56, 32)];
    }
    const OPENAT2: u32 = 437;

    const LOAD: u16 = 0x20;
    const AND: u16 = 0x54;
    const EQUAL: u16 = 0x15;
    const AT_LEAST: u16 = 0x35;
    const ANSWER: u16 = 0x06;
    const ALLOW: u32 = 0x7FFF_0000;
    const NOT_PERMITTED: u32 = 0x0005_0001;
    const NOT_THERE: u32 = 0x0005_0026; // as on a kernel that has no such call
    const EMPTIES: u32 = 0o1000; // O_TRUNC
    /// What may be asked of a device or a file by ioctl, and nothing else: others type into the terminal, or change the
    /// marks and times of a file that is only open to read. TCGETS, TCGETS2, TIOCGWINSZ, FIONREAD, FIONBIO, FIONCLEX,
    /// FIOCLEX.
    const MAY_ASK: [u32; 7] = [0x5401, 0x802C_542A, 0x5413, 0x541B, 0x5421, 0x5450, 0x5451];
    /// F_SETOWN and F_SETOWN_EX name another program that gets the signals of a file.
    const MAY_NOT_ASK: [u32; 2] = [8, 15];

    /// The filter of the calls, and the step in it that has to hold the number of the process that runs it.
    fn calls() -> (Vec<Step>, usize) {
        let step = |code: u16, yes: u8, no: u8, k: u32| Step { code, yes, no, k };
        let refuse = step(ANSWER, 0, 0, NOT_PERMITTED);
        let allow = step(ANSWER, 0, 0, ALLOW);
        let mut all = vec![
            step(LOAD, 0, 0, 4), // which machine's numbers
            step(EQUAL, 1, 0, call::MACHINE),
            refuse,
            step(LOAD, 0, 0, 0),               // which call
            step(AT_LEAST, 0, 1, 0x4000_0000), // x32's numbers
            refuse,
        ];
        for number in call::REFUSED {
            all.extend([step(EQUAL, 0, 1, number), refuse]);
        }
        all.extend([
            step(EQUAL, 0, 1, OPENAT2), // its flags stand in memory, where no filter looks
            step(ANSWER, 0, 0, NOT_THERE),
        ]);
        // emptied while it is opened to read, or for neither: older kernels see no writing in that
        for (number, flags) in call::OPENS {
            all.extend([
                step(EQUAL, 0, 6, number),
                step(LOAD, 0, 0, flags),
                step(AND, 0, 0, EMPTIES | 3),
                step(EQUAL, 1, 0, EMPTIES),
                step(EQUAL, 0, 1, EMPTIES | 3),
                refuse,
                allow,
            ]);
        }
        for (number, asked, then, otherwise) in [
            (call::IOCTL, &MAY_ASK[..], allow, refuse),
            (call::FCNTL, &MAY_NOT_ASK[..], refuse, allow),
        ] {
            let n = asked.len() as u8;
            all.extend([step(EQUAL, 0, n + 3, number), step(LOAD, 0, 0, 24)]);
            all.extend((0..n).map(|i| step(EQUAL, n - i, 0, asked[i as usize])));
            all.extend([otherwise, then]);
        }
        // nice() is about oneself; the others are a group's or all of a user's
        all.extend([
            step(EQUAL, 0, 6, call::SETPRIORITY),
            step(LOAD, 0, 0, 16),
            step(EQUAL, 0, 2, 0),
            step(LOAD, 0, 0, 24),
            step(EQUAL, 1, 0, 0),
            refuse,
            allow,
        ]);
        // on itself, by 0 or its own number: abort() is a signal to oneself
        let n = call::ON_ITSELF.len() as u8;
        all.extend((0..n).map(|i| step(EQUAL, n - i, 0, call::ON_ITSELF[i as usize])));
        all.extend([
            allow,
            step(LOAD, 0, 0, 16),
            step(EQUAL, 2, 0, 0),
            step(EQUAL, 1, 0, 0),
            refuse,
            allow,
        ]);
        let own = all.len() - 3;
        (all, own)
    }

    /// What this kernel's Landlock can do; 0 where it has none.
    fn version() -> i64 {
        // SAFETY: asks for a number, and no memory is handed over
        unsafe { syscall(CREATE_RULESET, std::ptr::null::<c_void>(), 0usize, 1u32) }.max(0)
    }

    /// Every way to open or change a file that the kernel can hold back.
    fn all(version: i64) -> u64 {
        let refer = if version >= 2 { 1 << 13 } else { 0 };
        let truncate = if version >= 3 { TRUNCATE } else { 0 };
        ((1 << 13) - 1) | refer | truncate
    }

    fn ruleset(version: i64) -> Option<OwnedFd> {
        let rules = Ruleset {
            files: all(version),
            ports: 0,
            // abstract sockets and signals to programs outside
            scoped: if version >= 6 { 3 } else { 0 },
        };
        let size: usize = match version {
            ..=3 => 8,
            4 | 5 => 16,
            _ => 24,
        };
        // SAFETY: `rules` lives through the call and is at least `size` bytes; the number that comes back is ours
        unsafe {
            let fd = syscall(CREATE_RULESET, &rules as *const Ruleset, size, 0u32);
            (fd >= 0).then(|| OwnedFd::from_raw_fd(fd as c_int))
        }
    }

    /// /proc/self is this process only once it is there. System calls only, as below.
    fn let_itself_be_read(rules: c_int) {
        // SAFETY: the name ends in a zero, `rule` lives through the call, and the number opened here is closed here
        unsafe {
            let at = open(c"/proc/self".as_ptr(), O_PATH | O_CLOEXEC);
            if at >= 0 {
                let rule = Beneath {
                    allowed: READ_FILE | READ_DIR,
                    folder: at,
                };
                syscall(ADD_RULE, rules, 1u32, &rule as *const Beneath, 0u32);
                close(at);
            }
        }
    }

    /// Only system calls: this runs between fork and exec.
    fn enter(rules: c_int, (steps, own): &mut (Vec<Step>, usize)) -> std::io::Result<()> {
        // SAFETY: asks for a number
        steps[*own].k = unsafe { getpid() } as u32;
        let program = Program {
            length: steps.len() as u16,
            steps: steps.as_ptr(),
        };
        const NO_NEW_PRIVS: c_int = 38;
        const SECCOMP: c_int = 22;
        let (one, zero, filter): (c_ulong, c_ulong, c_ulong) = (1, 0, 2);
        // SAFETY: three system calls about this thread alone; `program` and its steps live through them
        unsafe {
            if prctl(NO_NEW_PRIVS, one, zero, zero, zero) != 0
                || syscall(RESTRICT_SELF, rules, 0u32) != 0
                || prctl(SECCOMP, filter, &program as *const Program, zero, zero) != 0
            {
                return Err(std::io::Error::last_os_error());
            }
        }
        Ok(())
    }

    /// What this kernel lacks, found out once by shutting in a thread that ends with it.
    pub fn missing() -> Option<&'static str> {
        static MISSING: LazyLock<Option<&str>> = LazyLock::new(|| {
            let Some(rules) = ruleset(version()).filter(|_| version() > 0) else {
                return Some(
                    "this Linux has no Landlock (5.13 and later, where it is not turned off)",
                );
            };
            let held =
                std::thread::spawn(move || enter(rules.as_raw_fd(), &mut calls()).is_ok()).join();
            (!held.unwrap_or(false)).then_some("this Linux does not let a program give up rights")
        });
        *MISSING
    }

    /// What `paths` may open, as the kernel keeps it.
    pub fn rules(paths: &Paths) -> OwnedFd {
        let version = version();
        let rules = ruleset(version).expect("missing() made one");
        let all = all(version);
        let allow = |path: &str, rights: u64| {
            let Ok(name) = CString::new(path) else { return };
            // SAFETY: `name` ends in a zero; the number that comes back is ours alone
            let at = unsafe {
                let fd = open(name.as_ptr(), O_PATH | O_CLOEXEC);
                if fd < 0 {
                    return; // what is not there needs no right
                }
                OwnedFd::from_raw_fd(fd)
            };
            let folder = std::path::Path::new(path).is_dir();
            let rule = Beneath {
                allowed: rights & all & if folder { u64::MAX } else { OF_A_FILE },
                folder: at.as_raw_fd(),
            };
            // SAFETY: `rule` and both numbers live through the call
            unsafe {
                syscall(
                    ADD_RULE,
                    rules.as_raw_fd(),
                    1u32,
                    &rule as *const Beneath,
                    0u32,
                )
            };
        };
        paths
            .runs
            .iter()
            .for_each(|p| allow(p, READ_FILE | READ_DIR | EXECUTE));
        paths
            .reads
            .iter()
            .for_each(|p| allow(p, READ_FILE | READ_DIR));
        paths.writes.iter().for_each(|p| allow(p, all & !EXECUTE));
        rules
    }

    /// A file that is open to us and, for all its right, not to somebody who is shut in.
    pub fn out_of_reach(rules: &OwnedFd, paths: &Paths) -> Option<String> {
        const WRITE: c_int = 1;
        let plain = |p: &&String| std::fs::metadata(p).is_ok_and(|m| m.is_file());
        let read = paths.reads.iter().filter(|p| !p.starts_with("/proc/"));
        let asked: Vec<(CString, c_int)> = read
            .filter(plain)
            .map(|p| (p, 0))
            .chain(paths.writes.iter().filter(plain).map(|p| (p, WRITE)))
            .filter_map(|(p, how)| Some((CString::new(p.as_str()).ok()?, how)))
            .collect();
        // SAFETY: the name ends in a zero, and the number opened here is closed here
        let opens = |(name, how): &(CString, c_int)| unsafe {
            let fd = open(name.as_ptr(), how | O_CLOEXEC);
            fd >= 0 && close(fd) == 0
        };
        let asked: Vec<_> = asked.into_iter().filter(opens).collect();
        let fd = rules.as_raw_fd();
        let tried = std::thread::spawn(move || {
            enter(fd, &mut calls()).ok()?;
            asked.into_iter().find(|a| !opens(a))
        });
        let (name, _) = tried.join().ok().flatten()?;
        Some(name.to_string_lossy().into_owned())
    }

    pub fn shut_in(program: &mut std::process::Command, rules: OwnedFd) {
        let mut steps = calls();
        // SAFETY: both make system calls only, which are allowed between fork and exec
        unsafe {
            program.pre_exec(move || {
                let_itself_be_read(rules.as_raw_fd());
                enter(rules.as_raw_fd(), &mut steps)
            })
        };
    }
}

#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
mod linux {
    pub fn missing() -> Option<&'static str> {
        Some("not built for this system yet")
    }
    pub struct Rules;
    pub fn rules(_: &super::Paths) -> Rules {
        Rules
    }
    pub fn out_of_reach(_: &Rules, _: &super::Paths) -> Option<String> {
        None
    }
    pub fn shut_in(_: &mut std::process::Command, _: Rules) {}
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn words(all: &[&str]) -> Vec<String> {
        all.iter().map(|w| w.to_string()).collect()
    }

    /// What a broken-in ffmpeg would do: `more` is added behind the back of what shut it in.
    fn ran(named: &[&str], more: &[&str]) -> (bool, String) {
        let exe = crate::runner::which("ffmpeg").unwrap();
        let mut cmd = words(&[&exe, "-v", "error", "-nostdin", "-y"]);
        cmd.extend(words(named));
        let mut program = Command::new(&exe);
        let _held = confine(&mut program, &cmd, None);
        let out = program.args(&cmd[1..]).args(more).output().unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stderr).into(),
        )
    }

    #[test]
    fn a_broken_in_ffmpeg_finds_nothing_else() {
        if open_here().is_some() {
            return; // this machine cannot, and `doctor` says so
        }
        // not a folder of the run's own: that one is open to every filter
        let folder = std::env::temp_dir().join(format!("ffs-sandbox-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let folder = folder.to_string_lossy().into_owned();
        let at = |n: &str| crate::os::path_join(&folder, n);
        let (clip, out, secret, list) = (
            at("it's.wav"),
            at("out.wav"),
            at("secret.wav"),
            at("list.txt"),
        );
        let made = ["-f", "lavfi", "-i", "sine=d=0.2"];
        for f in [&clip, &secret, &out] {
            let (ok, said) = ran(&[&made[..], &[f]].concat(), &[]);
            assert!(ok, "{said}");
        }
        let before = std::fs::read(&secret).unwrap();
        crate::files::own_text(&list, format!("file '{}'\n", clip.replace('\'', "'\\''")));

        // what a run is for
        let plain = ["-i", &clip, &out];
        assert!(ran(&plain, &[]).0);
        let (ok, said) = ran(&["-f", "concat", "-safe", "0", "-i", &list, &out], &[]);
        assert!(ok, "{said}");

        // and what it is not: reading, writing, and the network
        let (ok, said) = ran(&plain, &["-i", &secret, "-map", "1", "-f", "null", "-"]);
        assert!(!ok && said.contains("Permission denied"), "{said}");
        let (ok, said) = ran(&plain, &[&secret]);
        assert!(!ok && said.contains("Permission denied"), "{said}");
        assert_eq!(std::fs::read(&secret).unwrap(), before);
        let (ok, said) = ran(&plain, &["-i", "tcp://127.0.0.1:9", "-f", "null", "-"]);
        assert!(!ok && said.contains("Operation not permitted"), "{said}");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn names_of_a_list_lose_their_quotes() {
        assert_eq!(unquoted(r"'/a/it'\''s.mp4'"), "/a/it's.mp4");
        assert_eq!(unquoted(r"a\ b.mp4"), "a b.mp4");
    }

    #[test]
    fn a_card_is_known_by_its_codec_not_by_a_name() {
        let card = |w: &[&str]| on_the_card(&words(w));
        assert!(card(&["ffmpeg", "-c:v", "h264_nvenc", "o.mp4"]));
        assert!(card(&[
            "ffmpeg", "-hwaccel", "cuda", "-i", "a.mp4", "o.mp4"
        ]));
        assert!(!card(&["ffmpeg", "-i", "clip_nvenc.mp4", "o.mp4"]));
        let titled = ["ffmpeg", "-metadata", "title=h264_nvenc", "x_qsv.mp4"];
        assert!(!card(&titled));
    }

    #[test]
    fn a_right_to_write_is_for_the_output_and_none_beside_it() {
        let folder = std::env::temp_dir().join(format!("ffs-beside-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let at = |n: &str| realpath(&folder.join(n).to_string_lossy());
        let of = |last: &str| Paths::of(&words(&["ffmpeg", "-y", "-i", &at("in.mp4"), last]), None);
        let p = of(&at("new.mp4"));
        assert!(
            p.writes.contains(&at("new.mp4")) && !p.writes.contains(&at("")[..]),
            "{p:?}"
        );
        assert_eq!(p.made, [at("new.mp4")]);
        // nothing came out: nothing is there
        drop(Held {
            shut_in: true,
            made: p.made,
        });
        assert!(!std::path::Path::new(&at("new.mp4")).exists());
        for (last, writes) in [
            ("pipe:1".into(), false),
            (at("%03d.png"), true),
            (at("a.m3u8"), true),
            (at("100%.mp4"), false),
            (at("100%.png"), false),
            (at(".take%03d.ffskill-1.mp4"), false), // one file under its hidden name, whatever it is called
        ] {
            let p = of(&last);
            assert_eq!(
                p.writes.contains(at("").trim_end_matches('/')),
                writes,
                "{p:?}"
            );
            assert_eq!(p.made.is_empty(), writes || last == "pipe:1", "{p:?}");
            assert!(!p.writes.contains(&crate::runner::abspath(".")));
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_file_of_one_graph_is_not_open_to_the_next_command() {
        let (table, other) = ("/somewhere/it's.cube", "/somewhere/other.txt");
        let written = crate::decision::escape_filter_path(table);
        crate::decision::escape_filter_path(other);
        let graph = format!("lut3d=file={written}:interp=tetrahedral");
        let with = Paths::of(&words(&["ffmpeg", "-vf", &graph, "-"]), None);
        assert!(with.reads.contains(table) && !with.reads.contains(other));
        assert!(
            !Paths::of(&words(&["ffmpeg", "-i", "b.mp4", "-"]), None)
                .reads
                .contains(table)
        );
        // and the same for a graph that is in a file, letters included
        let file = std::env::temp_dir().join(format!("ffs-graph-{}.txt", std::process::id()));
        crate::files::own(&file.to_string_lossy(), format!("{graph},ass=filename=x")).unwrap();
        for option in [
            "-/filter_complex",
            "-filter_complex_script",
            "-filter_script:v",
        ] {
            let p = Paths::of(
                &words(&["ffmpeg", option, &file.to_string_lossy(), "-"]),
                None,
            );
            assert!(
                p.reads.contains(table) && p.reads.contains("/etc/fonts"),
                "{option}: {p:?}"
            );
        }
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn a_filter_that_writes_letters_is_known_with_a_name_of_its_own() {
        for (graph, writes) in [
            ("[0:v]subtitles@one=a.srt[v]", true),
            ("ass=a.ass", true),
            ("scale=2:2,drawtext@t=text=a", true),
            ("aresample=async=1,compass=1", false),
            ("scale=2:2", false),
        ] {
            let p = Paths::of(&words(&["ffmpeg", "-vf", graph, "-"]), None);
            assert_eq!(p.reads.contains("/etc/fonts"), writes, "{graph}");
        }
    }

    #[test]
    fn a_link_in_any_folder_of_letters_is_followed() {
        let home = std::env::temp_dir().join(format!("ffs-links-{}", std::process::id()));
        let at = |n: &str| home.join(n).to_string_lossy().into_owned();
        for d in ["letters/more", "elsewhere"] {
            std::fs::create_dir_all(at(d)).unwrap();
        }
        crate::files::own(&at("elsewhere/a.ttf"), "a").unwrap();
        std::os::unix::fs::symlink(at("elsewhere/a.ttf"), at("letters/more/a.ttf")).unwrap();
        std::os::unix::fs::symlink(at("nowhere"), at("letters/b.ttf")).unwrap();
        crate::files::own(&at("fonts.conf"), format!("<dir>{}</dir>", at("letters"))).unwrap();
        let (reads, _) = fontconfig(vec![at("fonts.conf")], &|_| None);
        assert!(reads.contains(&at("letters/more/a.ttf")) && !reads.contains(&at("letters/b.ttf")));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn the_folders_of_letters_are_those_fontconfig_names() {
        let home = std::env::temp_dir().join(format!("ffs-fonts-{}", std::process::id()));
        let at = |n: &str| home.join(n).to_string_lossy().into_owned();
        std::fs::create_dir_all(at("etc/conf.d")).unwrap();
        let own = |n: &str, t: &str| crate::files::own(&at(n), t).unwrap();
        own(
            "etc/fonts.conf",
            "<!-- <dir>/not/this</dir> --><dir>/opt/f &amp; g</dir><dir>/opt/it&apos;s &#x3042;&#65;&amp;lt;</dir><dir prefix=\"xdg\">mine</dir>\
             <include ignore_missing=\"yes\">conf.d</include><cachedir>~/kept</cachedir>",
        );
        own(
            "etc/conf.d/5.conf",
            "<dir>~/MyFonts</dir><include prefix=\"xdg\">no/such</include>",
        );
        own("etc/conf.d/notes.txt", "<dir>/not/that</dir>");
        let var = |n: &str| (n == "HOME").then(|| at("")[..at("").len() - 1].to_string());
        let (reads, writes) = fontconfig(vec![at("etc/fonts.conf")], &var);
        for d in [
            "/opt/f & g",
            "/opt/it's あA&lt;",
            &at(".local/share/mine"),
            &at("MyFonts"),
            &at("etc/conf.d/5.conf"),
        ] {
            assert!(reads.contains(d), "{d}: {reads:?}");
        }
        assert!(writes.contains(&at("kept")) && !reads.iter().any(|r| r.starts_with("/not/")));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn what_landlock_does_not_hold_back_is_refused_as_a_call() {
        if open_because().is_some() {
            return;
        }
        let file = std::env::temp_dir().join(format!("ffs-calls-{}.bin", std::process::id()));
        let name = file.to_string_lossy().into_owned();
        crate::files::own(&name, "what is there").unwrap();
        // python makes the calls: it is shut in with a right to read the file, as an input is
        let Some(python) = crate::runner::which("python3") else {
            return;
        };
        let more = r#"
import ctypes, errno, fcntl, os, resource, signal, sys
f, p, libc, (pipe, _) = sys.argv[1], os.getppid(), ctypes.CDLL(None, use_errno=True), os.pipe()
def of_all(name, *what):
    if getattr(libc, name)(*what) < 0 and ctypes.get_errno() == errno.EPERM:
        raise OSError
def asked(what, file=pipe):
    try:
        fcntl.ioctl(file, what, bytes(8))
    except OSError as e:
        if e.errno == errno.EPERM:
            raise
for name, call in (("read", lambda: os.close(os.open(f, 0))), ("truncate", lambda: os.truncate(f, 0)),
                   ("empty", lambda: os.open(f, os.O_RDONLY | os.O_TRUNC)), ("neither", lambda: os.open(f, 3 | os.O_TRUNC)),
                   ("write", lambda: os.open(f, 1)), ("chmod", lambda: os.chmod(f, 0)), ("times", lambda: os.utime(f, (1, 1))),
                   ("kill", lambda: os.kill(p, 0)), ("own", lambda: signal.raise_signal(signal.SIGCHLD)),
                   ("limit", lambda: resource.prlimit(p, resource.RLIMIT_CORE)),
                   ("set limit", lambda: resource.prlimit(p, resource.RLIMIT_CORE, resource.getrlimit(resource.RLIMIT_CORE))),
                   ("own limit", lambda: resource.setrlimit(resource.RLIMIT_CORE, resource.getrlimit(resource.RLIMIT_CORE))),
                   ("nice", lambda: os.setpriority(os.PRIO_PROCESS, p, os.getpriority(os.PRIO_PROCESS, p))),
                   ("user's nice", lambda: os.setpriority(os.PRIO_USER, 0, os.getpriority(os.PRIO_USER, 0))),
                   ("own nice", lambda: os.nice(0)),
                   ("processors", lambda: os.sched_setaffinity(p, os.sched_getaffinity(p))),
                   ("own processors", lambda: os.sched_setaffinity(0, os.sched_getaffinity(0))),
                   ("signal by a pipe", lambda: fcntl.fcntl(pipe, fcntl.F_SETOWN, p)),
                   ("typing", lambda: asked(0x5412)), ("marks", lambda: asked(0x40086602, os.open(f, 0))),
                   ("sealed", lambda: asked(0x40806685, os.open(f, 0))), ("how much waits", lambda: asked(0x541B)), ("shared memory", lambda: of_all("shmget", 0, 4096, 0)),
                   ("keys", lambda: of_all("syscall", KEYCTL, 0, -4, 0)),
                   ("machine", lambda: of_all("sethostname", None, 1 << 20)), ("kernel", lambda: of_all("syscall", BPF, -1, 0, 0))):
    try:
        call()
        print(name, "yes")
    except OSError:
        print(name, "no")
"#;
        let (keyctl, bpf) = if cfg!(target_arch = "x86_64") {
            ("250", "321")
        } else {
            ("219", "280")
        };
        let more = &more.replace("KEYCTL", keyctl).replace("BPF", bpf);
        let mut paths = Paths::of(&words(&["ffmpeg", "-i", &name, "-"]), None);
        paths.runs.insert(realpath(&python));
        paths.runs.insert(dirname(&dirname(&realpath(&python))));
        // with no right to write, and with one: an older kernel ties no right to the emptying
        for write in ["no", "yes"] {
            if write == "yes" {
                paths.writes.insert(name.clone());
            }
            let mut program = Command::new(&python);
            linux::shut_in(&mut program, linux::rules(&paths));
            let out = program.args(["-I", "-c", more, &name]).output().unwrap();
            let said = String::from_utf8_lossy(&out.stdout).replace('\n', ";");
            let expected = format!(
                "read yes;truncate no;empty no;neither no;write {write};chmod no;times no;kill no;own yes;\
                 limit no;set limit no;own limit yes;nice no;user's nice no;own nice yes;processors no;own processors yes;\
                 signal by a pipe no;typing no;marks no;sealed no;how much waits yes;shared memory no;keys no;machine no;kernel no;"
            );
            assert_eq!(said, expected, "{}", String::from_utf8_lossy(&out.stderr));
        }
        assert_eq!(std::fs::read(&name).unwrap(), b"what is there");
        // a right that does not hold is found out before the start
        assert_eq!(linux::out_of_reach(&linux::rules(&paths), &paths), None);
        let none = linux::rules(&Paths::default());
        assert!(linux::out_of_reach(&none, &paths).is_some());
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn an_ffmpeg_with_libraries_of_its_own_is_asked_first() {
        let sh = realpath("/bin/sh");
        let head = std::fs::read(&sh).unwrap();
        assert!(!searches(&sh, &head[..head.len().min(1 << 16)]));
        assert!(searches(&sh, b"no program"));
    }
}
