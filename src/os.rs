//! What differs between Linux, macOS and Windows, in one place: files (identity, access, private
//! temporary files, a text file's line ends), where programs are found, how a child ends, the
//! words that name the system, the path rules (`path`) and the fonts of a system without
//! fontconfig (`font`). The rest of the code calls these; it asks for `WINDOWS` only where the
//! Python version itself branches (a concat list's line, the font libass draws with).
//!
//! Everything here is std: the few calls it lacks (access(), a file's id and its 8.3 name on
//! Windows) are declared where they are used.

// opens and names files with the system's own means: a lock, a log, the program itself put in place
#![allow(clippy::disallowed_methods)]

mod font;
mod path;

pub use font::{short_path, windows_font};
pub use path::*;
use std::fs::{Metadata, OpenOptions};
use std::path::Path;

pub const WINDOWS: bool = cfg!(windows);
pub const MACOS: bool = cfg!(target_os = "macos");

/// platform.system()
pub const SYSTEM: &str = if WINDOWS {
    "Windows"
} else if MACOS {
    "Darwin"
} else {
    "Linux"
};

/// os.sep
pub const SEP: char = if WINDOWS { '\\' } else { '/' };
/// os.devnull
pub const DEVNULL: &str = if WINDOWS { "nul" } else { "/dev/null" };
/// os.pathsep
pub const LIST_SEP: char = if WINDOWS { ';' } else { ':' };

/// How resolve_font() finds a file here (font_used.via).
pub const FONT_VIA: &str = if WINDOWS { "windows_fonts" } else { "fc-match" };

/// runner.LONG_FILTER_CHARS: a filter graph longer than this goes to ffmpeg in a file.
pub const LONG_FILTER_CHARS: usize = if WINDOWS { 8000 } else { 100_000 };

// ---- files -------------------------------------------------------------------------------------

/// st_mtime_ns
pub fn mtime_ns(m: &Metadata) -> i128 {
    match m.modified() {
        Ok(t) => match t.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => d.as_nanos() as i128,
            Err(e) => -(e.duration().as_nanos() as i128),
        },
        Err(_) => 0,
    }
}

/// (st_dev, st_ino): the file itself, whatever name it is reached by.
#[cfg(unix)]
pub fn file_id(p: &str) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    // the types differ per system
    #[allow(clippy::unnecessary_cast)]
    std::fs::metadata(p)
        .ok()
        .map(|m| (m.dev() as u64, m.ino() as u64))
}

#[cfg(windows)]
pub fn file_id(p: &str) -> Option<(u64, u64)> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000; // a folder opens too
    let f = OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(p)
        .ok()?;
    let mut info = win::FileInformation::default();
    // SAFETY: the handle is open for the call and `info` is a writable BY_HANDLE_FILE_INFORMATION
    if unsafe { win::GetFileInformationByHandle(f.as_raw_handle(), &mut info) } == 0 {
        return None;
    }
    let ino = (info.index_high as u64) << 32 | info.index_low as u64;
    Some((info.volume as u64, ino))
}

/// Two paths name one file: the same resolved path, or the same file by its identity (a hard
/// link; another case of the name where the volume ignores case).
pub fn same_file(a: &str, b: &str) -> bool {
    realpath(a) == realpath(b) || file_id(a).is_some_and(|x| file_id(b) == Some(x))
}

/// os.access(p, os.R_OK)
#[cfg(unix)]
pub fn readable(p: &str) -> bool {
    access(p, 4)
}

/// os.access(p, os.W_OK)
#[cfg(unix)]
pub fn writable(p: &str) -> bool {
    access(p, 2)
}

/// A regular file this user may run.
#[cfg(unix)]
fn runs(p: &str) -> bool {
    Path::new(p).is_file() && access(p, 1)
}

#[cfg(unix)]
fn access(p: &str, mode: i32) -> bool {
    unsafe extern "C" {
        fn access(path: *const std::os::raw::c_char, mode: i32) -> i32;
    }
    // SAFETY: a NUL-terminated string that outlives the call
    std::ffi::CString::new(p).is_ok_and(|c| unsafe { access(c.as_ptr(), mode) } == 0)
}

/// Whether this runs as root.
pub fn is_root() -> bool {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn geteuid() -> u32;
        }
        // SAFETY: it takes nothing and cannot fail
        unsafe { geteuid() == 0 }
    }
    #[cfg(not(unix))]
    false
}

// Windows's os.access() reads the attributes alone: what exists can be read, and written unless it
// is a read-only file.
#[cfg(windows)]
pub fn readable(p: &str) -> bool {
    Path::new(p).exists()
}

#[cfg(windows)]
pub fn writable(p: &str) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_dir() || !m.permissions().readonly())
}

#[cfg(windows)]
fn runs(p: &str) -> bool {
    Path::new(p).is_file()
}

/// O_NOFOLLOW: the number is the system's own, and on Linux the processor's.
#[cfg(unix)]
const O_NOFOLLOW: i32 = if cfg!(any(target_os = "linux", target_os = "android")) {
    if cfg!(any(
        target_arch = "arm",
        target_arch = "aarch64",
        target_arch = "powerpc",
        target_arch = "powerpc64"
    )) {
        0o100000
    } else {
        0o400000
    }
} else {
    0x100 // macOS and the BSDs
};

/// Open flags of a file this run makes: `mode` where files have one, and no link followed at the
/// name where the system can refuse one (Windows cannot).
pub fn new_file(o: &mut OpenOptions, mode: u32, follow: bool) -> &mut OpenOptions {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(mode);
        if !follow {
            o.custom_flags(O_NOFOLLOW);
        }
    }
    #[cfg(not(unix))]
    let _ = (mode, follow);
    o
}

/// open(path, "a") of a log; without `follow` a link at the name is refused.
pub fn open_log(path: &str, follow: bool) -> std::io::Result<std::fs::File> {
    let mut o = OpenOptions::new();
    new_file(o.append(true).create(true), 0o666, follow);
    #[cfg(windows)]
    if !follow {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000; // the link itself, not its target
        let f = o.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path)?;
        if f.metadata()?.is_symlink() {
            return Err(std::io::Error::other(format!("{path} is a symbolic link")));
        }
        return Ok(f);
    }
    o.open(path)
}

/// An output lock's file: on Windows no other run can remove it while this one has it open.
pub fn held(o: &mut OpenOptions) -> &mut OpenOptions {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(1 | 2); // FILE_SHARE_READ and _WRITE, not std's _DELETE
    }
    o
}

/// Mark an output lock's file as in use, through the system's own lock on it, which ends with the process however
/// that ends. On Windows such a lock would keep others from reading who holds it.
pub fn keep_locked(file: &std::fs::File) {
    // one that is just looking, see `kept_locked`, has its own lock on it for a moment
    #[cfg(unix)]
    for _ in 0..1000 {
        match file.try_lock() {
            Err(std::fs::TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            _ => break,
        }
    }
    #[cfg(not(unix))]
    let _ = file;
}

/// Give the written lock `tmp` the name `path`, which must be free, and have it open and marked as in use. Where
/// the system can, it is marked before it has the name: nobody ever sees it without.
pub fn name_lock(file: std::fs::File, tmp: &str, path: &str) -> std::io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        keep_locked(&file);
        std::fs::hard_link(tmp, path)?;
        Ok(file)
    }
    #[cfg(not(unix))]
    {
        drop(file); // Windows links and removes only a closed file
        std::fs::hard_link(tmp, path)?;
        const SHARING_VIOLATION: i32 = 32; // one that is just looking has it open, see `kept_locked`
        for _ in 0..1000 {
            match held(OpenOptions::new().write(true)).open(path) {
                Err(e) if e.raw_os_error() == Some(SHARING_VIOLATION) => {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                other => return other,
            }
        }
        held(OpenOptions::new().write(true)).open(path)
    }
}

/// Whether a process that is still there marked it so; also where the system cannot tell.
pub fn kept_locked(path: &str) -> bool {
    // shared: several that look at once do not take one another for the one that has it
    #[cfg(unix)]
    let free = std::fs::File::open(path).is_ok_and(|f| f.try_lock_shared().is_ok());
    // a lock's file is open without leave to delete it, see `held`: who asks for that is refused
    #[cfg(windows)]
    let free = {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE: u32 = 0x0001_0000;
        let mut asks = OpenOptions::new();
        asks.access_mode(DELETE).share_mode(1 | 2 | 4);
        asks.open(path).is_ok()
    };
    #[cfg(not(any(unix, windows)))]
    let free = {
        let _ = path;
        false
    };
    !free
}

/// os.mkdir(path, 0o700)
pub fn make_private_dir(path: &str) -> std::io::Result<()> {
    #[allow(unused_mut)]
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(path)
}

/// A side file in the run's private directory, 0600, its line ends as they are.
pub fn write_private(path: &str, text: impl AsRef<[u8]>) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = OpenOptions::new();
    o.write(true).create(true).truncate(true);
    let mut f = new_file(&mut o, 0o600, false).open(path)?;
    f.write_all(text.as_ref())
}

/// A link at `at` that leads to the file `to`.
pub fn link_to(to: &std::path::Path, at: &std::path::Path) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::os::unix::fs::symlink(to, at);
    #[cfg(windows)]
    return std::os::windows::fs::symlink_file(to, at);
}

/// The folders to a path that are not there yet, for nobody else to look into.
pub fn private_folders(path: &str) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(path)
}

/// What Python's text mode writes for `text`: its line ends are the system's.
pub fn text_mode(text: &str) -> String {
    if WINDOWS {
        text.replace('\n', "\r\n")
    } else {
        text.to_string()
    }
}

/// A line put to the end of a file of the user's own, made where it is missing, for nobody else to read.
pub fn append_private(path: &str, line: &str) -> std::io::Result<()> {
    use std::io::Write;
    private_folders(&dirname(path))?;
    let mut o = OpenOptions::new();
    let mut f = new_file(o.append(true).create(true), 0o600, true).open(path)?;
    f.write_all(line.as_bytes())
}

/// The eight random characters of a name tempfile makes.
pub fn temp_name() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static MADE: AtomicU64 = AtomicU64::new(0);
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789_";
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
        ^ ((std::process::id() as u64) << 32)
        ^ (MADE.fetch_add(1, Ordering::Relaxed) << 16);
    (0..8)
        .map(|_| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            CHARS[((seed >> 33) % CHARS.len() as u64) as usize] as char
        })
        .collect()
}

/// tempfile.mkstemp(prefix, suffix) in the temp directory: the path of an empty 0600 file.
pub fn mkstemp(prefix: &str, suffix: &str) -> std::io::Result<String> {
    let root = temp_root();
    loop {
        let path = path_join(&root, &format!("{prefix}{}{suffix}", temp_name()));
        let mut o = OpenOptions::new();
        match new_file(o.write(true).create_new(true), 0o600, false).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
}

/// tempfile.mkdtemp(prefix=..., dir=...): a new private directory, the caller's to remove.
pub fn mkdtemp(dir: &str, prefix: &str) -> std::io::Result<String> {
    loop {
        let path = path_join(dir, &format!("{prefix}{}", temp_name()));
        match make_private_dir(&path) {
            Ok(()) => {
                crate::files::own_folder(&path);
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
}

/// tempfile.gettempdir()
pub fn temp_root() -> String {
    let mut dirs: Vec<String> = ["TMPDIR", "TEMP", "TMP"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .collect();
    if WINDOWS {
        if let Ok(home) = std::env::var("USERPROFILE") {
            dirs.push(path_join(&home, "AppData\\Local\\Temp"));
        }
        if let Ok(root) = std::env::var("SYSTEMROOT") {
            dirs.push(path_join(&root, "Temp"));
        }
        dirs.extend(["c:\\temp", "c:\\tmp", "\\temp", "\\tmp"].map(String::from));
    } else {
        dirs.extend(["/tmp", "/var/tmp", "/usr/tmp"].map(String::from));
    }
    dirs.into_iter()
        .filter(|d| !d.is_empty())
        .map(|d| abspath(&d))
        .find(|d| Path::new(d).is_dir() && writable(d))
        .unwrap_or_else(getcwd)
}

/// str() of the OSError Python's open() raises for this error. On Windows open() goes through the
/// C runtime, whose errno and words are not the system's own.
pub fn open_error(e: &std::io::Error) -> Option<(i32, String)> {
    let n = e.raw_os_error()?;
    if WINDOWS {
        let (n, words) = match n {
            2 | 3 | 15 | 53 | 67 | 161 => (2, "No such file or directory"),
            4 => (24, "Too many open files"),
            5 | 16 | 19..=36 | 65 | 108 | 158 => (13, "Permission denied"),
            80 | 183 => (17, "File exists"),
            112 => (28, "No space left on device"),
            _ => (22, "Invalid argument"),
        };
        return Some((n, words.into()));
    }
    let text = e.to_string();
    let words = text.split(" (os error").next().unwrap_or(&text);
    Some((n, words.to_string()))
}

/// e.strerror of the OSError Python's open() raises for this error.
pub fn strerror(e: &std::io::Error) -> String {
    open_error(e).map_or_else(|| e.to_string(), |x| x.1)
}

/// str(e), the path aside, of the OSError an os.* call raises for this error: `[WinError 2] The
/// system cannot find the file specified` on Windows, `[Errno 2] No such file or directory` off it.
pub fn call_error(e: &std::io::Error) -> Option<String> {
    let n = e.raw_os_error()?;
    let text = e.to_string();
    let words = text.split(" (os error").next().unwrap_or(&text);
    Some(if WINDOWS {
        format!("[WinError {n}] {}", words.trim_end_matches(['.', ' ']))
    } else {
        format!("[Errno {n}] {words}")
    })
}

// ---- programs ----------------------------------------------------------------------------------

/// Where `name` is in the directory `dir`, with the extensions Windows runs a program by.
fn in_dir(dir: &str, name: &str) -> Option<String> {
    let exts: Vec<String> = if WINDOWS && HERE.ext(name).is_empty() {
        std::env::var("PATHEXT")
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| ".COM;.EXE;.BAT;.CMD".into())
            .split(LIST_SEP)
            .filter(|e| !e.is_empty())
            .map(String::from)
            .collect()
    } else {
        vec![String::new()]
    };
    exts.iter()
        .map(|e| path_join(dir, &format!("{name}{e}")))
        .find(|p| runs(p))
}

/// The absolute path of `name` on PATH (runner.safe_which), or None. The working directory is
/// never searched, unless PATH names it as an absolute entry.
fn on_path(name: &str) -> Option<String> {
    let path = std::env::var("PATH").ok()?;
    let entries: Vec<&str> = path.split(LIST_SEP).filter(|d| isabs(d)).collect();
    if WINDOWS {
        // Python's shutil.which() looks in the working directory first there, and safe_which()
        // keeps that answer when PATH names the directory
        let real = |d: &str| realpath(d).to_lowercase();
        let here = getcwd();
        if let Some(hit) = in_dir(&here, name)
            && entries.iter().any(|d| real(d) == real(&here))
        {
            return Some(hit);
        }
    }
    entries.iter().find_map(|d| in_dir(d, name))
}

/// runner._homebrew_full_build(): on macOS, `ffmpeg-full`'s own binary for a `path` that is
/// Homebrew's lean `ffmpeg` formula, which has no drawtext, subtitles or zscale.
fn homebrew_full(path: &str, name: &str) -> Option<String> {
    let real = realpath(path);
    let (prefix, rest) = real.split_once("/Cellar/")?;
    let formula = rest.split('/').next().unwrap_or("");
    let lean = formula == "ffmpeg"
        || formula
            .strip_prefix("ffmpeg@")
            .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()));
    let full = format!("{prefix}/opt/ffmpeg-full/bin/{name}");
    (lean && runs(&full)).then_some(full)
}

/// The program a tool runs for `name`: what PATH resolves, and for ffmpeg and ffprobe on macOS the
/// fuller Homebrew build over the lean one (runner.ffmpeg_exe).
pub fn which(name: &str) -> Option<String> {
    let found = on_path(name)?;
    if MACOS
        && (name == "ffmpeg" || name == "ffprobe")
        && let Some(full) = homebrew_full(&found, name)
    {
        return Some(full);
    }
    Some(found)
}

/// runner.apple_silicon(): whether this Mac's hardware is Apple Silicon, whatever this program was
/// built for (under Rosetta sysctl still says so).
pub fn apple_silicon() -> bool {
    static SILICON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    MACOS
        && *SILICON.get_or_init(|| {
            cfg!(target_arch = "aarch64")
                || std::process::Command::new("/usr/sbin/sysctl")
                    .args(["-n", "hw.optional.arm64"])
                    .output()
                    .is_ok_and(|o| o.stdout.trim_ascii() == b"1")
        })
}

/// The file name of one of this package's own programs.
pub fn program(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// This program's own file, to start it again. Where another version was put in its place meanwhile, Linux says
/// "(deleted)" behind the name; the one that is there now is the one to start.
pub fn own_program() -> std::path::PathBuf {
    let me = std::env::current_exe()
        .unwrap_or_else(|_| std::env::args_os().next().unwrap_or_default().into());
    let name = me.to_string_lossy();
    match name.strip_suffix(" (deleted)") {
        Some(now) if !me.exists() => now.into(),
        _ => me,
    }
}

/// How a child ended, as subprocess's returncode: minus the signal that ended it, and on Windows
/// the unsigned code the system gives (ffmpeg's -2 is 4294967294 there).
pub fn exit_code(status: std::process::ExitStatus) -> i64 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status
            .code()
            .unwrap_or_else(|| -status.signal().unwrap_or(1)) as i64
    }
    #[cfg(not(unix))]
    {
        status.code().unwrap_or(1) as u32 as i64
    }
}

/// End a child past its time limit. On Windows its whole tree (runner.terminate_tree): what a
/// tool or a package manager's shim started would run on without it.
pub fn kill(child: &mut std::process::Child) {
    if WINDOWS {
        let root = ["SystemRoot", "windir"]
            .iter()
            .find_map(|v| std::env::var(v).ok().filter(|v| !v.is_empty()))
            .unwrap_or_else(|| "C:\\Windows".into());
        let exe = path_join(&root, "System32\\taskkill.exe");
        if Path::new(&exe).is_file() {
            let _ = std::process::Command::new(exe)
                .args(["/T", "/F", "/PID", &child.id().to_string()])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    }
    let _ = child.kill();
}

/// What a tool stopped at its limit is said to be: Windows runs no handler in it.
pub const STOPPED: &str = if WINDOWS { "killed" } else { "stopped" };

// ---- the words that name the system ------------------------------------------------------------

/// runner.INSTALL_HINTS
pub const INSTALL_HINT: &str = if WINDOWS {
    "  winget install Gyan.FFmpeg\n  or: choco install ffmpeg\n  or download a build from https://ffmpeg.org/download.html and add it to PATH"
} else if MACOS {
    "  brew install ffmpeg-full; export PATH=\"$(brew --prefix ffmpeg-full)/bin:$PATH\"   # keg-only, so installing it does not put it on PATH: keep the export in your shell profile; the plain ffmpeg formula lacks subtitles/drawtext/zscale"
} else {
    "  Debian/Ubuntu: sudo apt install ffmpeg\n  Fedora:        sudo dnf install ffmpeg\n  Arch:          sudo pacman -S ffmpeg"
};

/// runner.UPGRADE_HINTS
pub const UPGRADE_HINT: &str = if WINDOWS {
    "  winget upgrade Gyan.FFmpeg\n  or download a newer build from https://ffmpeg.org/download.html and put it ahead of the old one on PATH"
} else if MACOS {
    "  brew upgrade ffmpeg-full   # or ffmpeg, whichever formula is installed"
} else {
    "  Your distribution's own package may be older than that (Ubuntu 22.04 ships 4.4, Debian 12 ships 5.1).\n  Use a release whose package is new enough (Ubuntu 24.04, Debian 13), or a static build\n  from https://ffmpeg.org/download.html put ahead of the old one on PATH"
};

/// runner.filter_missing_hint(name): what to do about a filter this build lacks.
pub fn filter_missing_hint(name: &str) -> String {
    let more = if WINDOWS {
        "; on Windows: winget install Gyan.FFmpeg (the full build)"
    } else if MACOS {
        "; on macOS: brew install ffmpeg-full, then put $(brew --prefix ffmpeg-full)/bin first on PATH"
    } else {
        ""
    };
    format!(
        "this ffmpeg build has no {name} filter: `ffmpeg-skill doctor` lists what it has and how to get a fuller build{more}"
    )
}

// ---- what std does not have on Windows ---------------------------------------------------------

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    /// BY_HANDLE_FILE_INFORMATION
    #[repr(C)]
    #[derive(Default)]
    pub struct FileInformation {
        attributes: u32,
        times: [u32; 6],
        pub volume: u32,
        size: [u32; 2],
        links: u32,
        pub index_high: u32,
        pub index_low: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        pub fn GetFileInformationByHandle(file: *mut c_void, info: *mut FileInformation) -> i32;
        pub fn SetHandleInformation(object: *mut c_void, mask: u32, flags: u32) -> i32;
    }
}

/// The program goes on when this one has ended, and nobody who reads what this one says has to wait for it:
/// it gets no Ctrl-C that is meant for this one, no window, and none of this one's own ends of pipes.
pub fn stays_behind(c: &mut std::process::Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(c, 0);
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const HANDLE_FLAG_INHERIT: u32 = 1;
        std::os::windows::process::CommandExt::creation_flags(
            c,
            CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW,
        );
        for h in [
            std::io::stdin().as_raw_handle(),
            std::io::stdout().as_raw_handle(),
            std::io::stderr().as_raw_handle(),
        ] {
            // one that is not there cannot be handed on either
            unsafe { win::SetHandleInformation(h, HANDLE_FLAG_INHERIT, 0) };
        }
    }
}

/// A PowerShell single-quoted literal. Smart quotes are delimiters too.
pub fn powershell_literal(text: &str) -> String {
    let mut quoted = String::from("'");
    for c in text.chars() {
        quoted.push(c);
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
            quoted.push(c);
        }
    }
    quoted.push('\'');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powershell_quote_marks_stay_in_the_file_name() {
        assert_eq!(
            powershell_literal("Bob’s ‘one’ O'Brien.mp4"),
            "'Bob’’s ‘‘one’’ O''Brien.mp4'"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_lean_homebrew_build_gives_way_to_the_full_one() {
        let root = realpath(&mkdtemp(&temp_root(), "ffskill_brew_").unwrap());
        let at = |p: &str| format!("{root}/{p}");
        let program = |p: &str| {
            use std::os::unix::fs::PermissionsExt;
            std::fs::create_dir_all(dirname(&at(p))).unwrap();
            std::fs::write(at(p), "").unwrap();
            std::fs::set_permissions(at(p), std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        program("Cellar/ffmpeg/8.0/bin/ffmpeg");
        program("Cellar/ffmpeg-tap/8.0/bin/ffmpeg");
        std::fs::create_dir(at("bin")).unwrap();
        std::os::unix::fs::symlink("../Cellar/ffmpeg/8.0/bin/ffmpeg", at("bin/ffmpeg")).unwrap();
        // no ffmpeg-full installed: what PATH names is what runs
        assert_eq!(homebrew_full(&at("bin/ffmpeg"), "ffmpeg"), None);
        program("opt/ffmpeg-full/bin/ffmpeg");
        let full = Some(at("opt/ffmpeg-full/bin/ffmpeg"));
        assert_eq!(homebrew_full(&at("bin/ffmpeg"), "ffmpeg"), full);
        let tap = at("Cellar/ffmpeg-tap/8.0/bin/ffmpeg");
        assert_eq!(homebrew_full(&tap, "ffmpeg"), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_file_is_itself_under_any_name() {
        let dir = mkdtemp(&temp_root(), "ffskill_same_").unwrap();
        let (a, b) = (path_join(&dir, "a.txt"), path_join(&dir, "b.txt"));
        std::fs::write(&a, "x\n").unwrap();
        assert!(!same_file(&a, &b));
        std::fs::hard_link(&a, &b).unwrap();
        assert!(same_file(&a, &b) && same_file(&path_join(&dir, "./a.txt"), &a));
        let c = path_join(&dir, "c.txt");
        std::fs::write(&c, "x\n").unwrap();
        assert!(!same_file(&a, &c) && writable(&dir) && readable(&a));
        // a lock held open, and then let go
        let lock = path_join(&dir, "lock");
        let held_file = held(OpenOptions::new().write(true).create_new(true)).open(&lock);
        assert!(held_file.is_ok());
        assert_eq!(std::fs::remove_file(&lock).is_err(), WINDOWS);
        drop(held_file);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_log_is_not_written_through_a_link() {
        let dir = mkdtemp(&temp_root(), "ffskill_log_").unwrap();
        let (log, link) = (path_join(&dir, "log"), path_join(&dir, "link"));
        assert!(open_log(&log, false).is_ok());
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&log, &link);
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_file(&log, &link);
        // Windows lets only some accounts make a link
        if linked.is_ok() {
            assert!(open_log(&link, false).is_err() && open_log(&link, true).is_ok());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_stopped_child_takes_what_it_started_with_it() {
        use std::io::Read;
        use std::process::{Command, Stdio};
        // on Windows a shell that starts another program, as a package manager's shim does
        let mut c = if WINDOWS {
            let mut c = Command::new("cmd");
            c.args(["/C", "ping -n 60 127.0.0.1"]);
            c
        } else {
            let mut c = Command::new("sleep");
            c.arg("60");
            c
        };
        let started = std::time::Instant::now();
        let mut child = c.stdout(Stdio::piped()).spawn().unwrap();
        let mut out = child.stdout.take().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        kill(&mut child);
        child.wait().unwrap();
        // the pipe ends when the last program holding it has
        out.read_to_end(&mut vec![]).unwrap();
        assert!(started.elapsed().as_secs() < 30);
    }

    #[test]
    fn programs_are_found_and_their_end_read() {
        let git = which("git").expect("git on PATH");
        assert!(isabs(&git));
        assert_eq!(which("ffskill-no-such-program"), None);
        let status = std::process::Command::new(git)
            .arg("no-such-command")
            .stderr(std::process::Stdio::null())
            .status();
        assert_eq!(exit_code(status.unwrap()), 1);
    }
}
