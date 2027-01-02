//! Running ffmpeg and ffprobe the way ffmpeg-skill's runner does: the binaries found on PATH and
//! checked once, every input guarded (URL, playlist, a dash-named file, the protocol whitelist),
//! every ffmpeg command checked before it runs (output is input, the output's folder and
//! extension, what the container holds, the build's encoders and filters, an existing output),
//! recorded, echoed, skipped under --dry-run, written beside an existing output and moved over it
//! only on success, retried with an even scale for an odd-sized picture, and killed past
//! --timeout. run_keeping_subtitles() keeps a source's subtitle and data streams where the
//! container takes them.

use crate::bounds::{
    owned_replaceable, record_checked, refuse_changed_output, refuse_input_outside,
    refuse_output_outside, remember, report_owned_targets,
};
use crate::os::{self, filter_missing_hint, mtime_ns, path_join};
pub use crate::os::{
    abspath, basename, dirname, ext_of, mkdtemp as make_dir_in, readable, realpath, same_file,
    temp_root, which,
};
use crate::py::{cmdline, g, repr, round_int};
use crate::state::{
    DieOpts, PROBE_TIMEOUT, die, die_with, info, note, record_fallback, record_quietly, refuse, st,
    warn,
};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use std::process::{ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Output {
    /// subprocess's returncode
    pub code: i64,
    pub stdout: String,
    pub stderr: String,
    /// stdout as the bytes the child wrote (a raw PCM or picture pipe)
    pub raw: Vec<u8>,
}

impl Output {
    pub fn ok(&self) -> bool {
        self.code == 0
    }
}

pub fn missing_tool(name: &str) -> ! {
    die_with(
        "missing_tool",
        format!(
            "'{name}' was not found on PATH.\nInstall FFmpeg (which includes ffprobe) for {}:\n{}",
            os::SYSTEM,
            os::INSTALL_HINT
        ),
        DieOpts {
            code: Some(127),
            ..Default::default()
        },
    )
}

/// The probe time limit: 120 s, or --timeout when that is lower.
pub fn probe_limit() -> f64 {
    let t = st().timeout;
    if t > 0.0 {
        t.min(PROBE_TIMEOUT)
    } else {
        PROBE_TIMEOUT
    }
}

/// 6.1 from `6.1.1-3ubuntu5` or `n6.1`; None for what is no release.
fn release(text: &str) -> Option<(i64, i64)> {
    let (a, b) = text.strip_prefix('n').unwrap_or(text).split_once('.')?;
    let minor: String = b.chars().take_while(char::is_ascii_digit).collect();
    Some((a.parse().ok()?, minor.parse().ok()?))
}

/// What ffprobe says of itself beside what it says of a file, so that it is not started once more for that.
pub fn version_said(doc: &str) {
    let said = |v: Value| release(v["program_version"]["version"].as_str()?);
    if let Some(v) = serde_json::from_str(doc).ok().and_then(said) {
        st().ffmpeg_version = Some((v, true));
    }
}

/// The version a program of FFmpeg says it is, and whether that is a release; (0, 0) when unreadable.
fn version_of(exe: String, name: &str) -> ((i64, i64), bool) {
    let nothing = ((0, 0), false);
    let Some(o) = capture_plain(&[exe, "-version".into()], Some(probe_limit()), false) else {
        return nothing;
    };
    let (text, own) = (o.stdout, format!("{name} version"));
    if let Some(v) = text
        .find(&own)
        .and_then(|i| release(text[i + own.len()..].trim_start()))
    {
        return (v, true);
    }
    // a build from the source names no release: its libavutil tells which it comes after
    let digits = |l: &str| -> String {
        let rest = l["libavutil".len()..].trim_start();
        rest.chars().take_while(char::is_ascii_digit).collect()
    };
    text.lines()
        .find(|l| l.starts_with("libavutil"))
        .and_then(|l| digits(l).parse::<i64>().ok())
        .filter(|n| n - 52 >= 4)
        .map_or(nothing, |n| ((n - 52, 0), false))
}

fn too_old((v, release): ((i64, i64), bool)) -> bool {
    v != (0, 0) && (v.0 < 6 || (release && v < (6, 1)))
}

/// One of the two programs of FFmpeg, as this machine has it: what `setup` and `doctor` both go by.
pub struct Part {
    pub name: &'static str,
    pub path: Option<String>,
    /// (0, 0) when it does not say.
    pub version: (i64, i64),
    pub too_old: bool,
}

pub fn parts() -> [Part; 2] {
    ["ffmpeg", "ffprobe"].map(|name| {
        let path = which(name);
        let said = path
            .clone()
            .map_or(((0, 0), false), |p| version_of(p, name));
        Part {
            name,
            path,
            version: said.0,
            too_old: too_old(said),
        }
    })
}

/// (major, minor) of the build on PATH from `ffprobe -version`, (0, 0) when unreadable; read once.
pub fn ffmpeg_version() -> (i64, i64) {
    let known = st().ffmpeg_version;
    if let Some((v, _)) = known {
        return v;
    }
    let found = which("ffprobe").map_or(((0, 0), false), |exe| version_of(exe, "ffprobe"));
    st().ffmpeg_version = Some(found);
    found.0
}

/// The end of a run on a machine whose FFmpeg is older than what is supported.
pub fn refuse_old(name: &str, v: (i64, i64)) -> ! {
    die_with(
        "missing_tool",
        format!(
            "FFmpeg {}.{} (read from {name} -version) is not supported since ffmpeg-skill 3.0.0 (5.x was deprecated in 2.14.0): a newer build is needed, FFmpeg 6.1 or later. On {}:\n{}",
            v.0,
            v.1,
            os::SYSTEM,
            os::UPGRADE_HINT
        ),
        DieOpts {
            code: Some(127),
            reason: Some("ffmpeg_unsupported".into()),
            details: Some(json!({"version": format!("{}.{}", v.0, v.1), "required": "6.1"})),
            ..Default::default()
        },
    )
}

/// The absolute path of ffmpeg/ffprobe, its build checked (refused below 6.1), or a missing_tool exit.
pub fn require_tool(name: &str) -> String {
    let Some(path) = which(name) else {
        missing_tool(name)
    };
    let v = ffmpeg_version();
    let release = st().ffmpeg_version.map(|x| x.1).unwrap_or(false);
    if too_old((v, release)) {
        refuse_old("ffprobe", v);
    }
    if let Some((build, why)) = untested(v, release) {
        note_untested(v, build, &why);
    }
    path
}

/// The FFmpeg majors the tests run on.
const TESTED: (i64, i64) = (6, 9);

/// What kind of build this is and why the tests do not cover it; None when they do.
pub fn untested(v: (i64, i64), release: bool) -> Option<(&'static str, String)> {
    let (lo, hi) = TESTED;
    if v == (0, 0) {
        Some(("unknown", "its version could not be read".into()))
    } else if !release {
        Some((
            "git",
            format!(
                "a git or vendor build (FFmpeg {} from libavutil), so its release cannot be matched to the tested {lo}.x-{hi}.x",
                v.0
            ),
        ))
    } else if (lo..=hi).contains(&v.0) {
        None
    } else {
        Some((
            "release",
            format!("the test suite runs FFmpeg {lo}.x-{hi}.x"),
        ))
    }
}

/// Said once a run. `edit`, `make` and `review` measure what they made, so there it stands in the result
/// document only, and `doctor` says it.
fn note_untested(v: (i64, i64), build: &str, why: &str) {
    const CODE: &str = "ffmpeg_version_untested";
    if st().warnings.iter().any(|w| w["code"] == CODE) {
        return;
    }
    let version = match build {
        "unknown" => None,
        "release" => Some(format!("{}.{}", v.0, v.1)),
        _ => Some(v.0.to_string()),
    };
    let text = format!(
        "FFmpeg {} on PATH: {why}; the results are not covered by the test suite on this build",
        version.as_deref().unwrap_or("(version unknown)")
    );
    let tested = format!("{}.x-{}.x", TESTED.0, TESTED.1);
    let more = vec![
        ("version", json!(version)),
        ("build", json!(build)),
        ("tested", json!(tested)),
    ];
    if crate::tools::find(&crate::args::tool()).is_some() {
        warn(&text, CODE, more);
    } else {
        record_quietly(&text, CODE, more);
    }
}

fn read_all(mut r: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = vec![];
        let _ = r.read_to_end(&mut buf);
        buf
    })
}

/// Run a child to its end with an optional time limit; None when it was killed at the limit.
/// `progress`: print percent / ETA on stderr from ffmpeg's -progress lines on stdout.
pub fn capture_plain(cmd: &[String], limit: Option<f64>, progress: bool) -> Option<Output> {
    capture_env(cmd, limit, progress, &[])
}

/// capture_plain() with variables added to the child's environment.
pub fn capture_env(
    cmd: &[String],
    limit: Option<f64>,
    progress: bool,
    env: &[(&str, String)],
) -> Option<Output> {
    let (out, stopped) = capture_child(cmd, limit, progress, env, false, None);
    stopped.is_none().then_some(out)
}

/// What one tool has learned from FFmpeg already, for the tool it starts: `[version, encoders, filters, files]`.
const KNOWN_ENV: &str = "_FFMPEG_SKILL_KNOWN";
/// More than this is not handed on: a system lets an environment grow to 32 KB at the least.
const KNOWN_MOST: usize = 20_000;

fn handed_on() -> Option<String> {
    let s = st();
    let mut files: Vec<Value> = vec![];
    let list =
        |l: &Option<HashSet<String>>| l.as_ref().map(|l| l.iter().cloned().collect::<Vec<_>>());
    let head = json!([s.ffmpeg_version?, list(&s.encoders), list(&s.filters)]);
    let mut long = head.to_string().len();
    for ((path, id, size, at), doc) in &s.probe_reads {
        let one = json!([path, id, size, at.to_string(), doc]);
        long += one.to_string().len() + 1;
        if long > KNOWN_MOST {
            break;
        }
        files.push(one);
    }
    Some(json!([head, files]).to_string()).filter(|t| t.len() <= KNOWN_MOST + 100)
}

/// What the tool that started this one had learned. Files are known by what makes them the same, so an answer about one
/// that has changed since is never used.
pub fn take_over() {
    let Some(text) = std::env::var_os(KNOWN_ENV) else {
        return;
    };
    let Ok(all) = serde_json::from_str::<Value>(&text.to_string_lossy()) else {
        return;
    };
    let (head, mut s) = (&all[0], st());
    let list = |v: &Value| -> Option<HashSet<String>> { serde_json::from_value(v.clone()).ok() };
    s.ffmpeg_version = serde_json::from_value(head[0].clone()).ok();
    s.encoders = list(&head[1]);
    s.filters = list(&head[2]);
    for f in all[1].as_array().into_iter().flatten() {
        if let (Some(path), Some(id), Some(size), Some(at), Some(doc)) = (
            f[0].as_str(),
            f[1].as_u64(),
            f[2].as_u64(),
            f[3].as_str().and_then(|t| t.parse().ok()),
            f[4].as_str(),
        ) {
            s.probe_reads
                .insert((path.into(), id, size, at), doc.into());
        }
    }
}

/// A child run to its end, and Some(it ended on SIGTERM) when it was stopped at `limit`. `sibling`:
/// one of this skill's tools, which stops its own ffmpeg and cleans up when it is asked to.
/// Run a trusted local renderer from its own project without changing
/// the host process working directory or its environment.
pub fn capture_in(cmd: &[String], project: &str, limit: f64) -> Option<Output> {
    let (out, stopped) = capture_child(cmd, Some(limit), false, &[], false, Some(project));
    stopped.is_none().then_some(out)
}

fn capture_child(
    cmd: &[String],
    limit: Option<f64>,
    progress: bool,
    env: &[(&str, String)],
    sibling: bool,
    directory: Option<&str>,
) -> (Output, Option<bool>) {
    use crate::signals;
    if signals::pending() != 0 && !signals::reports() {
        interrupted(&[]);
    }
    if basename(&cmd[0]).starts_with("ffprobe")
        && let Some(stdout) = crate::probe::known(cmd)
    {
        let raw = stdout.clone().into_bytes();
        return (
            Output {
                code: 0,
                stdout,
                stderr: String::new(),
                raw,
            },
            None,
        );
    }
    debug_assert!(
        !is_ffmpeg(cmd)
            || cmd
                .last()
                .is_none_or(|o| !one_file(o) || crate::files::is_own(o)),
        "ffmpeg writes a file under the name somebody asked for, not through run_ffmpeg: {cmd:?}"
    );
    let shown = cmd;
    let (cmd, _graphs) = if is_ffmpeg(cmd) {
        crate::longfilter::in_files(&pin_aac_coder(cmd.to_vec()))
    } else {
        (cmd.to_vec(), Default::default())
    };
    let mut program = Command::new(&cmd[0]);
    if let Some(dir) = directory {
        program.current_dir(dir);
    }
    crate::signals::ends_with_us(&mut program, sibling);
    let held = crate::sandbox::confine(&mut program, &cmd, directory);
    let mut child = match program
        .args(&cmd[1..])
        .envs(crate::gpu::child_env())
        .envs(sibling.then_some((WHOLE_ENV, "1")))
        .envs(sibling.then(handed_on).flatten().map(|k| (KNOWN_ENV, k)))
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => missing_tool(&basename(&cmd[0])),
    };
    let err_h = read_all(child.stderr.take().unwrap());
    let stdout = child.stdout.take().unwrap();
    let total = st().duration_hint.unwrap_or(0.0);
    let t0 = Instant::now();
    let out_h = if progress {
        std::thread::spawn(move || {
            use std::io::BufRead;
            let mut last = String::new();
            for line in std::io::BufReader::new(stdout)
                .lines()
                .map_while(Result::ok)
            {
                let v = line
                    .strip_prefix("out_time_us=")
                    .or_else(|| line.strip_prefix("out_time_ms="));
                if let Some(Ok(us)) = v.map(str::parse::<i64>) {
                    let done = us as f64 / 1_000_000.0;
                    let elapsed = t0.elapsed().as_secs_f64();
                    let msg = if total > 0.0 {
                        let pct = (done / total * 100.0).min(99.9);
                        let eta = if pct > 0.5 {
                            elapsed / pct * (100.0 - pct)
                        } else {
                            0.0
                        };
                        format!("\r  {pct:5.1}%  {done:7.1}s / {total:.1}s  ETA {eta:4.0}s")
                    } else {
                        format!("\r  {done:7.1}s encoded")
                    };
                    if msg != last {
                        eprint!("{msg}");
                        last = msg;
                    }
                }
            }
            if !last.is_empty() {
                eprint!("\r{}\r", " ".repeat(last.len()));
            }
            vec![]
        })
    } else {
        read_all(stdout)
    };
    let mut stopped = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {}
            Err(_) => break child.wait().unwrap(),
        }
        if signals::pending() != 0 {
            signals::stop_child(&mut child, sibling);
            continue;
        }
        if let Some(l) = limit
            && t0.elapsed().as_secs_f64() > l
        {
            stopped = Some(sibling && signals::stop_child(&mut child, true));
            os::kill(&mut child);
            break child.wait().unwrap();
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    if signals::pending() != 0 && !signals::reports() {
        interrupted(shown);
    }
    let raw = out_h.join().unwrap_or_default();
    let stdout = String::from_utf8_lossy(&raw).into_owned();
    let mut stderr = String::from_utf8_lossy(&err_h.join().unwrap_or_default()).into_owned();
    if held.shut_in && !status.success() {
        stderr += crate::sandbox::refused(&stderr);
    }
    let out = Output {
        code: os::exit_code(status),
        stdout,
        stderr,
        raw,
    };
    (out, stopped)
}

/// A child whose stdout is handed to `each` in pieces of `size` bytes as it comes (an incomplete
/// last piece is dropped), so a long picture or sound is never held whole. `each` answers false to
/// stop early. Stopped with this run like any other child; None when it passed `limit`.
pub fn stream_child(
    cmd: &[String],
    size: usize,
    limit: Option<f64>,
    mut each: impl FnMut(Vec<u8>) -> bool,
) -> Option<Output> {
    stream_whole(cmd, size, limit, |piece| piece.len() < size || each(piece))
}

/// [`stream_child`] with the incomplete last piece.
pub fn stream_whole(
    cmd: &[String],
    size: usize,
    limit: Option<f64>,
    mut each: impl FnMut(Vec<u8>) -> bool,
) -> Option<Output> {
    use crate::signals;
    use std::sync::mpsc::{RecvTimeoutError, sync_channel};
    if signals::pending() != 0 {
        interrupted(&[]);
    }
    let cmd = guard_input_names(cmd.to_vec());
    let mut program = Command::new(&cmd[0]);
    let _held = crate::sandbox::confine(&mut program, &cmd, None);
    let mut child = match program
        .args(&cmd[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(_) => missing_tool(&basename(&cmd[0])),
    };
    let err_h = read_all(child.stderr.take().unwrap());
    let mut stdout = child.stdout.take().unwrap();
    let (tx, rx) = sync_channel::<Vec<u8>>(4);
    let reader = std::thread::spawn(move || {
        loop {
            let mut buf = Vec::with_capacity(size);
            let read = (&mut stdout).take(size as u64).read_to_end(&mut buf);
            let last = read.is_err() || buf.len() < size;
            if (!buf.is_empty() && tx.send(buf).is_err()) || last {
                return;
            }
        }
    });
    let t0 = Instant::now();
    let (mut early, mut late) = (false, false);
    loop {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(piece) => {
                if !each(piece) {
                    early = true;
                    break;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if signals::pending() != 0 {
            signals::stop_child(&mut child, false);
            break;
        }
        if limit.is_some_and(|l| t0.elapsed().as_secs_f64() > l) {
            late = true;
            break;
        }
    }
    drop(rx);
    if early || late {
        os::kill(&mut child);
    }
    let status = child.wait().unwrap();
    let _ = reader.join();
    if signals::pending() != 0 && !signals::reports() {
        interrupted(&cmd);
    }
    let stderr = String::from_utf8_lossy(&err_h.join().unwrap_or_default()).into_owned();
    (!late).then(|| Output {
        code: if early { 0 } else { os::exit_code(status) },
        stdout: String::new(),
        stderr,
        raw: vec![],
    })
}

/// A child whose pipes this run reads or writes itself while the child is watched beside it: past
/// --timeout, or when this run is interrupted, it is stopped and the run ends as for any other child,
/// even while the other side of a pipe stands still.
pub struct Piped {
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    stderr: std::thread::JoinHandle<Vec<u8>>,
    ended: std::thread::JoinHandle<ExitStatus>,
    _held: crate::sandbox::Held,
}

impl Piped {
    /// `feed`: its stdin is a pipe; `heard`: its stdout is.
    pub fn start(cmd: &[String], feed: bool, heard: bool) -> Piped {
        use crate::signals;
        if signals::pending() != 0 {
            interrupted(&[]);
        }
        let pipe = |wanted: bool| {
            if wanted {
                Stdio::piped()
            } else {
                Stdio::null()
            }
        };
        let cmd = if feed {
            // what is fed comes from this run itself: nothing but the pipe is read
            let mut cmd = cmd.to_vec();
            let at = cmd.iter().position(|x| x == "-i").unwrap_or(cmd.len());
            cmd.splice(
                at..at,
                ["-protocol_whitelist".to_string(), "pipe".to_string()],
            );
            cmd
        } else {
            guard_input_names(cmd.to_vec())
        };
        let cmd = pin_aac_coder(cmd);
        let mut program = Command::new(&cmd[0]);
        let held = crate::sandbox::confine(&mut program, &cmd, None);
        let mut child = match program
            .args(&cmd[1..])
            .stdin(pipe(feed))
            .stdout(pipe(heard))
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => missing_tool(&basename(&cmd[0])),
        };
        let stderr = read_all(child.stderr.take().unwrap());
        let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
        let limit = limit_for(&cmd);
        let t0 = Instant::now();
        let ended = std::thread::spawn(move || {
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => return status,
                    Ok(None) => {}
                    Err(_) => return child.wait().unwrap(),
                }
                if signals::pending() != 0 {
                    signals::stop_child(&mut child, false);
                    if !signals::reports() {
                        interrupted(&cmd);
                    }
                    return child.wait().unwrap();
                }
                if let Some(l) = limit
                    && t0.elapsed().as_secs_f64() > l
                {
                    os::kill(&mut child);
                    let _ = child.wait();
                    timed_out(&cmd, l);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        Piped {
            stdin,
            stdout,
            stderr,
            ended,
            _held: held,
        }
    }

    /// Its exit code and what it said, once its pipes are done with.
    pub fn end(self) -> (i64, String) {
        drop((self.stdin, self.stdout));
        let status = self.ended.join().unwrap();
        let said = self.stderr.join().unwrap_or_default();
        (
            os::exit_code(status),
            String::from_utf8_lossy(&said).into_owned(),
        )
    }
}

/// runner._on_signal(): the stopped command's partial output removed, and what is kept said.
fn interrupted(cmd: &[String]) -> ! {
    if !cmd.is_empty() {
        cleanup_partial_output(cmd);
    }
    undo();
    let signum = crate::signals::pending();
    let (kept, clause) = kept_clause();
    die_with(
        "interrupted",
        format!(
            "interrupted by {}: the running command was stopped and its partial output removed; {clause}",
            if signum == crate::signals::SIGINT {
                "SIGINT"
            } else {
                "SIGTERM"
            }
        ),
        DieOpts {
            code: Some(128 + signum),
            extra: kept
                .map(|k| ("output".to_string(), json!(k)))
                .into_iter()
                .collect(),
            ..Default::default()
        },
    )
}

/// runner.kept_output() and kept_clause(): the delivered file a stopped run leaves, and how its
/// message ends.
fn kept_clause() -> (Option<String>, String) {
    let (delivered, watched, written, temps) = {
        let s = st();
        let mut w: Vec<String> = s.written.iter().cloned().collect();
        w.sort();
        (
            s.delivered.clone(),
            s.watched.clone(),
            w,
            s.temp_dirs.clone(),
        )
    };
    let mut kept: Vec<(String, bool)> = delivered
        .into_iter()
        .filter(|(p, _)| Path::new(p).is_file())
        .collect();
    if let Some((p, before)) = watched {
        let now = crate::stagecache::owned_identity(&p);
        if now.is_some() && now != before && !kept.iter().any(|k| k.0 == p) {
            kept.push((p, false));
        }
    }
    if kept.is_empty() {
        let temps: Vec<String> = temps.iter().map(|d| format!("{}/", realpath(d))).collect();
        let left: Vec<String> = written
            .into_iter()
            .filter(|p| Path::new(p).is_file() && !temps.iter().any(|d| p.starts_with(d)))
            .collect();
        if left.is_empty() {
            return (None, "nothing was written".into());
        }
        let said = format!(
            "{} had already been written by this run before the stop and {} still on disk",
            left.join(", "),
            if left.len() == 1 { "is" } else { "are" }
        );
        return (None, said);
    }
    let names: Vec<&str> = kept.iter().map(|k| k.0.as_str()).collect();
    let said = format!(
        "{} had already been written by this run and {} kept, without the step that was stopped (pass --overwrite to make it again)",
        names.join(", "),
        if names.len() == 1 { "is" } else { "are" }
    );
    let main = kept.iter().rfind(|k| !k.1).or(kept.last());
    (main.map(|k| k.0.clone()), said)
}

fn is_ffmpeg(cmd: &[String]) -> bool {
    basename(&cmd[0]).starts_with("ffmpeg")
}

fn is_ffprobe(cmd: &[String]) -> bool {
    basename(&cmd[0]).starts_with("ffprobe")
}

/// The time limit of one command: a probe's 120 s (or --timeout when lower), ffmpeg's --timeout.
pub fn limit_for(cmd: &[String]) -> Option<f64> {
    let t = st().timeout;
    if !is_ffmpeg(cmd) {
        return if t > 0.0 {
            Some(t.min(PROBE_TIMEOUT))
        } else {
            None
        };
    }
    if t > 0.0 { Some(t) } else { None }
}

pub fn timed_out(cmd: &[String], seconds: f64) -> ! {
    cleanup_partial_output(cmd);
    undo();
    let advice = if is_ffmpeg(cmd) || seconds < PROBE_TIMEOUT {
        "Raise --timeout (or FFMPEG_SKILL_TIMEOUT) if the job is genuinely that long, or check the input for a stall".to_string()
    } else {
        format!(
            "A probe is limited to {} s whatever --timeout says, so this is a stall, not a long job: check that the input is readable (a network share, a file still being written)",
            g(PROBE_TIMEOUT)
        )
    };
    let (output, kept) = kept_clause();
    die_with(
        "timeout",
        format!(
            "{} exceeded the {} s time limit and was killed; {kept}. {advice}",
            basename(&cmd[0]),
            g(seconds)
        ),
        DieOpts {
            code: Some(124),
            extra: output
                .map(|k| ("output".to_string(), json!(k)))
                .into_iter()
                .collect(),
            ..Default::default()
        },
    )
}

/// One attempt of a command, under its time limit (and with progress for ffmpeg under --progress).
fn execute(cmd: &[String]) -> Output {
    let limit = limit_for(cmd);
    let progress = st().progress && is_ffmpeg(cmd) && cmd.last().map(String::as_str) != Some("-");
    let full: Vec<String> = if progress {
        let mut f = vec![
            cmd[0].clone(),
            "-progress".into(),
            "pipe:1".into(),
            "-nostats".into(),
        ];
        f.extend_from_slice(&cmd[1..]);
        f
    } else {
        cmd.to_vec()
    };
    let Some(out) = capture_plain(&full, limit, progress) else {
        timed_out(cmd, limit.unwrap_or(0.0))
    };
    if is_ffmpeg(cmd) {
        let marker = out
            .stderr
            .lines()
            .find(|l| incomplete_input(l).is_some())
            .map(str::to_string);
        if let Some(m) = marker
            && !cmd
                .windows(2)
                .any(|w| w[0] == "-err_detect" && w[1] == "ignore_err")
        {
            cleanup_partial_output(cmd);
            let inputs = inputs_of(cmd).join(", ");
            let shown: String = m.chars().take(500).collect();
            fail(
                cmd,
                out.code,
                &format!("inputs: {inputs}\n{shown}"),
                incomplete_input(&m),
            );
        }
        if out.code != 0 {
            cleanup_partial_output(cmd);
        } else {
            remember_output(cmd);
        }
    }
    out
}

/// "File ended prematurely..." / "... partial file": the run read an incomplete input.
pub fn incomplete_input(line: &str) -> Option<String> {
    if let Some(i) = line.find("File ended prematurely") {
        let rest = &line[i..];
        let end = if rest["File ended prematurely".len()..].starts_with(" at pos.") {
            rest.find(['\r', '\n']).unwrap_or(rest.len())
        } else {
            "File ended prematurely".len()
        };
        return Some(rest[..end].to_string());
    }
    if let Some(i) = line.find(": partial file") {
        let head = &line[..i];
        // (stream \d+, offset|root atom offset) 0x[0-9a-fA-F]+
        if let Some(j) = head
            .rfind(" 0x")
            .or_else(|| head.rfind("offset 0x").map(|k| k + 6))
        {
            let hex = &head[j + 3..];
            let before = &head[..j];
            if !hex.is_empty()
                && hex.chars().all(|c| c.is_ascii_hexdigit())
                && (before.ends_with("root atom offset")
                    || (before.ends_with(" offset") && before.contains("stream ")))
            {
                let start = if before.ends_with("root atom offset") {
                    j - "root atom offset".len()
                } else {
                    before.rfind("stream ").unwrap()
                };
                return Some(line[start..i + ": partial file".len()].to_string());
            }
        }
    }
    None
}

/// The `-i` values of a command.
pub fn inputs_of(cmd: &[String]) -> Vec<String> {
    let mut v = vec![];
    for i in 0..cmd.len().saturating_sub(1) {
        if cmd[i] == "-i" {
            v.push(cmd[i + 1].clone());
        }
    }
    v
}

/// What follows the last input's path, before the output.
fn output_opts(cmd: &[String]) -> Vec<String> {
    let last = (0..cmd.len().saturating_sub(1))
        .filter(|i| cmd[*i] == "-i")
        .max()
        .map(|i| i as i64)
        .unwrap_or(-1);
    let from = (last + 2) as usize;
    if from >= cmd.len() {
        return vec![];
    }
    cmd[from..cmd.len() - 1].to_vec()
}

// ---- input guards ----------------------------------------------------------------------------

/// A value ffmpeg would open through a protocol (`http:`, `file:`, `x:` off Windows).
pub fn looks_like_url(v: &str) -> bool {
    if v.starts_with("subfile,") && v["subfile,".len()..].contains(':') {
        return true;
    }
    os::HERE.has_scheme(v) && !v.starts_with("pipe:")
}

fn url_scheme(v: &str) -> String {
    if v.starts_with("subfile,") && v["subfile,".len()..].contains(':') {
        return "subfile".into();
    }
    v.split(':').next().unwrap_or("").to_lowercase()
}

fn manifest_kind(path: &str) -> Option<&'static str> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![];
    let mut chunk = vec![0u8; 65536];
    while buf.len() < 5_000_000 {
        let n = f.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        if let Some(nul) = chunk[..n].iter().position(|b| *b == 0) {
            buf.extend_from_slice(&chunk[..nul]);
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    buf.truncate(5_000_000);
    let low: Vec<u8> = buf.to_ascii_lowercase();
    let has = |hay: &[u8], needle: &[u8]| hay.windows(needle.len()).any(|w| w == needle);
    if has(&low, b"<mpd") && (has(&low, b"dash:profile") || has(&low, b"3gpp:pss:profile:dash1")) {
        return Some("DASH");
    }
    if has(&buf, b"<CompositionPlaylist") && has(&buf, b"ContentTitle>") {
        return Some("IMF");
    }
    None
}

fn refuse_playlist(value: &str) {
    let p = Path::new(value);
    if p.exists() && !p.is_file() && !p.is_dir() {
        refuse(
            "input",
            "media_path_not_a_file",
            format!(
                "{} is not a regular file (a pipe or a device); this skill takes media files only",
                repr(value)
            ),
            None,
            json!({"path": value}),
        );
    }
    let mut head: Vec<u8> = vec![];
    if p.is_file()
        && let Ok(mut f) = std::fs::File::open(p)
    {
        let mut b = [0u8; 16];
        let n = f.read(&mut b).unwrap_or(0);
        head = b[..n].to_vec();
        if head.starts_with(&[0xef, 0xbb, 0xbf]) {
            head.drain(..3);
        }
        while head.first().is_some_and(|c| b" \t\r\n".contains(c)) {
            head.remove(0);
        }
        // lstrip of the BOM bytes and blanks in any order
        while head
            .first()
            .is_some_and(|c| [0xef, 0xbb, 0xbf, b' ', b'\t', b'\r', b'\n'].contains(c))
        {
            head.remove(0);
        }
    }
    let low = value.to_lowercase();
    let kind = if [".m3u8", ".m3u", ".ffconcat", ".mpd"]
        .iter()
        .any(|s| low.ends_with(s))
        || head.starts_with(b"#EXTM3U")
        || head.starts_with(b"ffconcat")
    {
        Some("HLS, DASH or ffconcat")
    } else if p.is_file() {
        manifest_kind(value)
    } else {
        None
    };
    if let Some(k) = kind {
        refuse(
            "input",
            "media_path_is_playlist",
            format!(
                "{} is a playlist ({k}), which ffmpeg would follow to the files or URLs it names; this skill takes media files only. Pass the media file itself",
                repr(value)
            ),
            None,
            json!({"path": value}),
        );
    }
}

pub fn refuse_url_media(cmd: &[String]) {
    let ffprobe = is_ffprobe(cmd);
    if !is_ffmpeg(cmd) && !ffprobe {
        return;
    }
    let mut fmt: Option<&str> = None;
    let mut values: Vec<String> = vec![];
    for i in 1..cmd.len().saturating_sub(1) {
        let a = cmd[i].as_str();
        if a == "-f" {
            fmt = Some(cmd[i + 1].as_str());
        } else if a == "-i" {
            if fmt != Some("lavfi") {
                values.push(cmd[i + 1].clone());
            }
            if fmt.is_none() {
                refuse_playlist(&cmd[i + 1]);
            }
            fmt = None;
        }
    }
    let last = cmd.last().unwrap();
    if !last.starts_with('-') {
        values.push(last.clone());
        if ffprobe {
            refuse_playlist(last);
        }
    } else if ffprobe && last != "-" && Path::new(last).symlink_metadata().is_ok() {
        refuse_playlist(last);
        refuse_input_outside(last);
    }
    for v in &values {
        if looks_like_url(v) {
            let scheme = url_scheme(v);
            refuse(
                "input",
                "media_path_is_url",
                format!(
                    "{} would be opened by ffmpeg as a URL ({scheme}:), not as a local file; this skill reads and writes local files only. Pass a plain path (a local name containing a colon works as ./name)",
                    repr(v)
                ),
                None,
                json!({"path": v, "scheme": scheme}),
            );
        }
    }
    for (i, v) in values.iter().enumerate() {
        let last_one = i + 1 == values.len() && v == last;
        if last_one && ffprobe && cmd[1..cmd.len() - 1].iter().any(|a| a == "-i") {
            continue; // an option's value after an ffprobe -i
        }
        if last_one && !ffprobe {
            refuse_output_outside(v);
        } else {
            refuse_input_outside(v);
        }
    }
}

/// A relative name starting with a dash, written ./name so a command reads it as a file.
pub fn file_arg(p: &str) -> String {
    if p.starts_with('-') && p != "-" {
        format!("./{p}")
    } else {
        p.to_string()
    }
}

const IMAGE2_EXT: [&str; 10] = [
    ".png", ".jpg", ".jpeg", ".webp", ".bmp", ".tif", ".tiff", ".gif", ".avif", ".heic",
];

/// -f wav for a RIFF/WAVE file, -f image2 -pattern_type none for a still with a % in its name.
pub fn input_format_args(path: &str) -> Vec<String> {
    if !looks_like_url(path)
        && Path::new(path).is_file()
        && let Ok(mut f) = std::fs::File::open(path)
    {
        let mut b = [0u8; 12];
        let n = f.read(&mut b).unwrap_or(0);
        if n >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WAVE" {
            return vec!["-f".into(), "wav".into()];
        }
    }
    if path.contains('%') && IMAGE2_EXT.contains(&ext_of(path).to_lowercase().as_str()) {
        return ["-f", "image2", "-pattern_type", "none"]
            .map(String::from)
            .to_vec();
    }
    vec![]
}

fn guard_input_formats(cmd: Vec<String>) -> Vec<String> {
    if is_ffprobe(&cmd) && !cmd[1..cmd.len().saturating_sub(1)].contains(&"-i".to_string()) {
        let head = &cmd[..cmd.len() - 1];
        if !head.contains(&"-pattern_type".to_string()) && !head.contains(&"-f".to_string()) {
            let mut out = head.to_vec();
            out.extend(input_format_args(cmd.last().unwrap()));
            out.push(cmd.last().unwrap().clone());
            return out;
        }
        return cmd;
    }
    if !is_ffmpeg(&cmd) && !is_ffprobe(&cmd) {
        return cmd;
    }
    let mut out: Vec<String> = vec![];
    let mut since = 0;
    let mut i = 0;
    while i < cmd.len() {
        if cmd[i] == "-i" && i + 1 < cmd.len() {
            let opts = &out[since..];
            if !opts.contains(&"-pattern_type".to_string()) && !opts.contains(&"-f".to_string()) {
                out.extend(input_format_args(&cmd[i + 1]));
            }
            out.push(cmd[i].clone());
            out.push(cmd[i + 1].clone());
            since = out.len();
            i += 2;
            continue;
        }
        out.push(cmd[i].clone());
        i += 1;
    }
    out
}

fn guard_input_protocols(cmd: Vec<String>) -> Vec<String> {
    if !is_ffmpeg(&cmd) && !is_ffprobe(&cmd) {
        return cmd;
    }
    let n = cmd.len();
    let at: HashSet<usize> = if is_ffprobe(&cmd) && !cmd[1..n - 1].contains(&"-i".to_string()) {
        if n > 1 && !cmd[n - 1].starts_with('-') {
            [n - 1].into()
        } else {
            HashSet::new()
        }
    } else {
        (1..n - 1).filter(|i| cmd[*i] == "-i").collect()
    };
    let mut lead = 1;
    while lead < n - 1
        && (["-hide_banner", "-nostdin", "-y", "-n"].contains(&cmd[lead].as_str())
            || (["-v", "-loglevel"].contains(&cmd[lead].as_str()) && !at.contains(&(lead + 1))))
    {
        lead += if ["-v", "-loglevel"].contains(&cmd[lead].as_str()) {
            2
        } else {
            1
        };
    }
    let mut out: Vec<String> = cmd[..lead].to_vec();
    let mut since = lead;
    for (i, a) in cmd.iter().enumerate().skip(lead) {
        if at.contains(&i) {
            let opts = out[since..].to_vec();
            if let Some(k) = opts[..opts.len().saturating_sub(1)]
                .iter()
                .position(|x| x == "-protocol_whitelist")
            {
                out[since + k + 1] = "file".into();
            } else {
                out.splice(
                    since..since,
                    ["-protocol_whitelist".to_string(), "file".to_string()],
                );
            }
        }
        out.push(a.clone());
        if (i >= 1 && at.contains(&(i - 1))) || (at.contains(&i) && a != "-i") {
            since = out.len();
        }
    }
    out
}

pub fn guard_input_names(cmd: Vec<String>) -> Vec<String> {
    let mut cmd = cmd;
    if is_ffprobe(&cmd) {
        let last = cmd.len() - 1;
        if cmd.len() > 1
            && cmd[last].starts_with('-')
            && cmd[last] != "-"
            && Path::new(&cmd[last]).symlink_metadata().is_ok()
        {
            cmd[last] = file_arg(&cmd[last]);
        }
    } else if is_ffmpeg(&cmd) {
        for i in 1..cmd.len() - 1 {
            if cmd[i] == "-i" {
                cmd[i + 1] = file_arg(&cmd[i + 1]);
            }
        }
    }
    guard_input_protocols(guard_input_formats(cmd))
}

/// ffmpeg to be started by the caller itself, its inputs guarded like everybody's, in `folder` where one is named.
pub fn ffmpeg_command(args: &[&str], folder: Option<&str>) -> Command {
    let mut cmd = vec![require_tool("ffmpeg")];
    cmd.extend(args.iter().map(|a| a.to_string()));
    let cmd = pin_aac_coder(guard_input_names(cmd));
    let mut c = Command::new(&cmd[0]);
    c.args(&cmd[1..]);
    if let Some(d) = folder {
        c.current_dir(d);
    }
    crate::sandbox::confine(&mut c, &cmd, folder).stays();
    c
}

/// A probe or analysis command (not ffmpeg's write): guarded and run, never recorded or echoed.
pub fn run_quiet(cmd: Vec<String>) -> Output {
    refuse_url_media(&cmd);
    let cmd = guard_input_names(cmd);
    execute(&cmd)
}

/// runner._ffprobe: a short question to ffprobe, stderr dropped, the probe limit; None when it
/// could not run or did not answer in time.
pub fn ffprobe_quiet(args: &[&str]) -> Option<Output> {
    let exe = which("ffprobe")?;
    let mut cmd = vec![exe];
    cmd.extend(args.iter().map(|s| s.to_string()));
    let cmd = guard_input_protocols(cmd);
    capture_plain(&cmd, Some(probe_limit()), false)
}

// ---- the build's lists -------------------------------------------------------------------------

fn read_ff_list(flag: &str) -> HashSet<String> {
    let tool = if st().dry_run { "ffprobe" } else { "ffmpeg" };
    let Some(exe) = which(tool) else {
        return HashSet::new();
    };
    let Some(out) = capture_plain(
        &[exe, "-hide_banner".into(), flag.into()],
        Some(probe_limit()),
        false,
    ) else {
        return HashSet::new();
    };
    let mut names = HashSet::new();
    for line in out.stdout.lines() {
        if flag == "-encoders" || flag == "-decoders" {
            // ^\s*[VAS][.\w]{5}\s+(\S+)
            let t = line.trim_start();
            let b = t.as_bytes();
            if b.len() > 7
                && b"VAS".contains(&b[0])
                && b[1..6]
                    .iter()
                    .all(|c| *c == b'.' || c.is_ascii_alphanumeric() || *c == b'_')
                && (b[6] == b' ' || b[6] == b'\t')
                && let Some(name) = t[6..].split_whitespace().next()
            {
                names.insert(name.to_string());
            }
        } else {
            // ^\s*(?:[A-Z.|]{1,6}\s+)?([A-Za-z0-9_]+)\s+\S*->\S*
            let words: Vec<&str> = line.split_whitespace().collect();
            let ok_name =
                |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            let io = |w: &str| w.contains("->");
            if words.len() >= 3
                && words[0].len() <= 6
                && words[0]
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c == '.' || c == '|')
                && ok_name(words[1])
                && io(words[2])
            {
                names.insert(words[1].to_string());
            } else if words.len() >= 2 && ok_name(words[0]) && io(words[1]) {
                names.insert(words[0].to_string());
            }
        }
    }
    names
}

pub fn ffmpeg_encoders() -> HashSet<String> {
    let known = st().encoders.clone();
    if let Some(e) = known {
        return e;
    }
    let e = read_ff_list("-encoders");
    st().encoders = Some(e.clone());
    e
}

/// alpha.ffmpeg_decoders(): the build's decoders, read each time (empty when unread).
pub fn ffmpeg_decoders() -> HashSet<String> {
    read_ff_list("-decoders")
}

pub fn ffmpeg_filters() -> HashSet<String> {
    let known = st().filters.clone();
    if let Some(e) = known {
        return e;
    }
    let e = read_ff_list("-filters");
    st().filters = Some(e.clone());
    e
}

const COMMON_OUTPUT_EXT: [&str; 40] = [
    ".mp4", ".mov", ".mkv", ".mka", ".webm", ".m4v", ".m4a", ".avi", ".ts", ".mts", ".m2ts",
    ".mxf", ".3gp", ".wmv", ".wma", ".gif", ".png", ".jpg", ".jpeg", ".webp", ".bmp", ".tif",
    ".tiff", ".wav", ".flac", ".mp3", ".aac", ".ogg", ".opus", ".aif", ".aiff", ".caf", ".srt",
    ".ass", ".vtt", ".nut", ".mpg", ".mpeg", ".flv", ".y4m",
];

fn muxer_extensions() -> Option<HashSet<String>> {
    let known = st().muxer_exts.clone();
    if let Some(m) = known {
        return m;
    }
    let found = (|| {
        let exe = which("ffmpeg")?;
        let listing = capture_plain(
            &[exe.clone(), "-hide_banner".into(), "-muxers".into()],
            Some(probe_limit()),
            false,
        )?;
        if listing.code != 0 {
            return None;
        }
        let body = listing
            .stdout
            .split_once("--")
            .map(|x| x.1)
            .unwrap_or(&listing.stdout)
            .to_string();
        let mut names = vec![];
        for line in body.lines() {
            // ^\s*D?E[d ]?\s+(\S+)
            let t = line.trim_start();
            let t2 = t.strip_prefix('D').unwrap_or(t);
            let Some(rest) = t2.strip_prefix('E') else {
                continue;
            };
            let rest = rest.strip_prefix('d').unwrap_or(rest);
            if !rest.starts_with([' ', '\t']) {
                continue;
            }
            if let Some(n) = rest.split_whitespace().next() {
                names.push(n.to_string());
            }
        }
        if names.is_empty() {
            return None;
        }
        let mut exts = HashSet::new();
        for name in names {
            let first = name.split(',').next().unwrap_or(&name).to_string();
            let shown = capture_plain(
                &[
                    exe.clone(),
                    "-hide_banner".into(),
                    "-h".into(),
                    format!("muxer={first}"),
                ],
                Some(probe_limit()),
                false,
            )?;
            if shown.code != 0 || !shown.stdout.contains("Muxer ") {
                return None;
            }
            for line in shown.stdout.lines() {
                if let Some(rest) = line.trim_start().strip_prefix("Common extensions:") {
                    let rest = rest.trim().trim_end_matches('.');
                    for e in rest.split(',') {
                        let e = e.trim().to_lowercase();
                        if !e.is_empty() {
                            exts.insert(format!(".{e}"));
                        }
                    }
                }
            }
        }
        if exts.is_empty() { None } else { Some(exts) }
    })();
    st().muxer_exts = Some(found.clone());
    found
}

// ---- output checks -----------------------------------------------------------------------------

fn check_no_overwrite_input(cmd: &[String]) {
    let output = cmd.last().unwrap();
    if output.starts_with('-') || output.starts_with("pipe:") {
        return;
    }
    let real = realpath(output);
    for inp in inputs_of(cmd) {
        if same_file(&inp, output) {
            refuse(
                "input",
                "output_is_input",
                format!(
                    "refusing to run: output {} is the same file as input {} (would overwrite it while ffmpeg is still reading it) -- choose a different --output/-o path",
                    repr(output),
                    repr(&inp)
                ),
                None,
                json!({"output": output, "input": inp, "resolved": real}),
            );
        }
    }
}

pub fn check_output_path(cmd: &[String]) {
    let output = cmd.last().unwrap();
    if output == "-" || output.starts_with("pipe:") {
        return;
    }
    if output.starts_with('-') {
        refuse(
            "input",
            "output_looks_like_option",
            format!(
                "output {} starts with '-', which ffmpeg would read as an option; pass ./{output} for a file of that name",
                repr(output)
            ),
            None,
            json!({"output": output}),
        );
    }
    if looks_like_url(output) {
        refuse(
            "input",
            "media_path_is_url",
            format!(
                "output {} would be opened by ffmpeg as a URL, not as a local file; pass a plain path (a local name containing a colon works as ./name)",
                repr(output)
            ),
            None,
            json!({"path": output, "scheme": output.split(':').next().unwrap_or("").to_lowercase()}),
        );
    }
    refuse_output_outside(output);
    let low = output.to_lowercase();
    let playlist = low.ends_with(".m3u8") || low.ends_with(".m3u") || low.ends_with(".mpd");
    let numbered = {
        // %0?\d*d[^/\\]*\.(png|jpe?g|...)$
        let exts = [
            "png", "jpg", "jpeg", "bmp", "tif", "tiff", "webp", "dpx", "exr", "tga", "ppm", "pgm",
            "jp2",
        ];
        let e = ext_of(&low);
        let tail_ok = exts.iter().any(|x| e == format!(".{x}"));
        tail_ok
            && low.match_indices('%').any(|(i, _)| {
                let rest = &low[i + 1..];
                let rest = rest.strip_prefix('0').unwrap_or(rest);
                let rest = rest.trim_start_matches(|c: char| c.is_ascii_digit());
                rest.starts_with('d') && !rest[1..].contains(['/', '\\'])
            })
    };
    let staged_dir = numbered && st().written.contains(&realpath(&dirname(&abspath(output))));
    if (playlist || numbered) && !staged_dir && !cmd.contains(&"-update".to_string()) {
        refuse(
            "input",
            "output_extension_unsupported",
            format!(
                "output {} would make ffmpeg write files it names itself (segments, numbered frames), over any that exist; this skill writes one file per -o",
                repr(output)
            ),
            None,
            json!({"output": output}),
        );
    }
    if Path::new(output).is_dir() {
        let joined = path_join(output, "result.mp4");
        refuse(
            "input",
            "output_is_directory",
            format!(
                "output {} is a directory; pass a file path (e.g. {})",
                repr(output),
                repr(&joined)
            ),
            None,
            json!({"output": output}),
        );
    }
    let parent = dirname(&abspath(output));
    if !Path::new(&parent).is_dir() {
        refuse(
            "input",
            "output_dir_missing",
            format!(
                "output directory {} does not exist; create it first (this tool never creates directories)",
                repr(&parent)
            ),
            None,
            json!({"output": output, "directory": parent}),
        );
    }
    if !os::writable(&parent) {
        refuse(
            "input",
            "output_dir_not_writable",
            format!("output directory {} is not writable", repr(&parent)),
            None,
            json!({"output": output, "directory": parent}),
        );
    }
}

/// The audio extensions ffmpeg-skill reads (probe.AUDIO_MEDIA_EXT).
pub const AUDIO_MEDIA_EXT: [&str; 12] = [
    ".wav", ".flac", ".mp3", ".m4a", ".aac", ".ogg", ".opus", ".aif", ".aiff", ".caf", ".mka",
    ".wma",
];
/// The audio extensions it writes, with their codec (decision.AUDIO_CODECS), in order.
pub const AUDIO_CODECS: [&str; 12] = [
    ".wav", ".flac", ".mp3", ".m4a", ".aac", ".ogg", ".opus", ".aif", ".aiff", ".caf", ".mka", "",
];

fn audio_codecs_list() -> Vec<&'static str> {
    AUDIO_CODECS
        .iter()
        .copied()
        .filter(|x| !x.is_empty())
        .collect()
}

fn check_output_extension(cmd: &[String]) {
    let output = cmd.last().unwrap();
    if output == "-" || output.starts_with("pipe:") {
        return;
    }
    let forced = output_opts(cmd).contains(&"-f".to_string());
    let ext = ext_of(output);
    if ext.len() > 1 {
        let low = ext.to_lowercase();
        if low != ".wma" || !copies_wma_only(cmd) {
            refuse_unwritten_output(output);
        }
        if !forced && !COMMON_OUTPUT_EXT.contains(&low.as_str()) {
            let known = muxer_extensions();
            if let Some(k) = known
                && !k.contains(&low)
            {
                refuse(
                    "input",
                    "output_extension_unknown",
                    format!(
                        "output {}: this ffmpeg build has no muxer for the extension {low}, so it cannot tell which container to write",
                        repr(output)
                    ),
                    Some(format!(
                        "name -o with an extension the tool writes: .mp4, .mov or .mkv for video; for a tool that writes sound, {}; for one that writes a picture, .png or .jpg",
                        audio_codecs_list().join(", ")
                    )),
                    json!({"output": output, "extension": low}),
                );
            }
        }
        return;
    }
    if forced {
        return;
    }
    refuse(
        "input",
        "output_extension_missing",
        format!(
            "output {} has no file extension, so ffmpeg cannot tell which container to write; name it with one (for example {})",
            repr(output),
            repr(&format!("{output}.mp4"))
        ),
        None,
        json!({"output": output}),
    );
}

/// False only when every input is a file that was read and holds no `kind` stream.
fn an_input_has(cmd: &[String], kind: &str) -> bool {
    if cmd
        .iter()
        .any(|t| ["-filter_complex", "-lavfi", "-filter_complex_script"].contains(&t.as_str()))
    {
        return true;
    }
    let paths = inputs_of(cmd);
    if paths.is_empty() {
        return true;
    }
    for i in 0..cmd.len() - 1 {
        if cmd[i] == "-f" && (cmd[i + 1] == "lavfi" || cmd[i + 1] == "concat") {
            return true;
        }
    }
    for path in paths {
        if !Path::new(&path).is_file() {
            return true;
        }
        let mut args: Vec<String> = [
            "-v",
            "error",
            "-select_streams",
            kind,
            "-show_entries",
            "stream=index",
            "-of",
            "csv=p=0",
        ]
        .map(String::from)
        .to_vec();
        args.extend(input_format_args(&path));
        args.push(file_arg(&path));
        let mut full = vec![require_tool("ffprobe")];
        full.extend(args);
        let full = guard_input_protocols(full);
        let limit = probe_limit();
        let Some(out) = capture_plain(&full, Some(limit), false) else {
            die_with(
                "timeout",
                format!(
                    "ffprobe did not finish reading {path} within {} s and was killed; nothing was written",
                    g(limit)
                ),
                DieOpts {
                    code: Some(124),
                    extra: vec![("output".into(), json!(cmd.last().unwrap()))],
                    ..Default::default()
                },
            )
        };
        if out.code != 0 || !out.stdout.trim().is_empty() {
            return true;
        }
    }
    false
}

/// (video encoders it holds, sound encoders it holds, what to say, the way out) by extension.
/// (video encoders it holds, sound encoders it holds, what to say, the way out)
type ContainerRule = (
    fn(&str) -> bool,
    fn(&str) -> bool,
    &'static str,
    &'static str,
);

fn container_rule(ext: &str) -> Option<ContainerRule> {
    const NO_PTS_HINT: &str = "name a .mp4, .mov or .mkv output";
    fn webm_v(e: &str) -> bool {
        matches!(
            e,
            "libvpx"
                | "libvpx-vp9"
                | "vp8"
                | "vp9"
                | "libaom-av1"
                | "libsvtav1"
                | "librav1e"
                | "av1"
        ) || ["vp8_", "vp9_", "av1_"].iter().any(|p| {
            e.strip_prefix(p).is_some_and(|r| {
                !r.is_empty() && r.chars().all(|c| c.is_alphanumeric() || c == '_')
            })
        })
    }
    fn webm_a(e: &str) -> bool {
        matches!(e, "libopus" | "opus" | "libvorbis" | "vorbis")
    }
    fn mxf_v(e: &str) -> bool {
        matches!(e, "mpeg2video" | "dnxhd")
    }
    fn mxf_a(e: &str) -> bool {
        e.strip_prefix("pcm_")
            .is_some_and(|r| !r.is_empty() && r.chars().all(|c| c.is_alphanumeric() || c == '_'))
    }
    fn any(_: &str) -> bool {
        true
    }
    fn gpu_or_x26x(e: &str) -> bool {
        matches!(e, "libx264" | "libx265")
            || ["h264_", "hevc_"].iter().any(|p| {
                e.strip_prefix(p).is_some_and(|r| {
                    !r.is_empty() && r.chars().all(|c| c.is_alphanumeric() || c == '_')
                })
            })
    }
    fn avi_v(e: &str) -> bool {
        !gpu_or_x26x(e)
    }
    fn wmv_v(e: &str) -> bool {
        !(gpu_or_x26x(e)
            || e.strip_prefix("prores")
                .is_some_and(|r| r.chars().all(|c| c.is_alphanumeric() || c == '_')))
    }
    fn mpg_a(e: &str) -> bool {
        matches!(
            e,
            "mp2" | "libtwolame" | "libmp3lame" | "mp3" | "ac3" | "dca" | "pcm_dvd" | "pcm_s16be"
        )
    }
    let _ = NO_PTS_HINT;
    Some(match ext {
        ".webm" => (
            webm_v,
            webm_a,
            "WebM, which holds only VP8/VP9/AV1 video and Opus/Vorbis sound",
            "name a .mp4, .mov or .mkv output (Matroska holds what WebM refuses); a transparent VP9 WebM is --keep-alpha --alpha-codec vp9 or ffmpeg-skill export --preset vp9-alpha",
        ),
        ".mxf" => (
            mxf_v,
            mxf_a,
            "MXF, which holds MPEG-2/DNxHD video and PCM sound (the tools' B-frame H.264 is stored without its reorder, so a read-back loses a frame)",
            "name a .mov (--codec prores) or .mkv output; ffmpeg-skill cut without --accurate keeps an MXF's own streams",
        ),
        ".avi" => (
            avi_v,
            any,
            "AVI, which stores no presentation time for B-frame H.264/HEVC, so a reader that seeks (ffmpeg -ss 0 included) can decode no picture from it",
            "name a .mp4, .mov or .mkv output",
        ),
        ".wmv" | ".asf" => (
            wmv_v,
            any,
            "ASF, which stores no presentation time for B-frame H.264/HEVC, so a reader that seeks (ffmpeg -ss 0 included) can decode no picture from it",
            "name a .mp4, .mov or .mkv output",
        ),
        ".mpg" | ".mpeg" => (
            any,
            mpg_a,
            "MPEG-PS, which holds MP1/MP2/MP3, AC-3, DTS and DVD PCM sound",
            "name a .mp4, .mov, .mkv or .ts output",
        ),
        ".flv" => (
            avi_v,
            any,
            "FLV, where a seek to the start of B-frame H.264/HEVC fails, so a reader that seeks (ffmpeg -ss 0 included) decodes no picture from it",
            "name a .mp4, .mov or .mkv output",
        ),
        _ => return None,
    })
}

/// -c / -c:v / -codec:a:0 / -vcodec: (stream kind or "" for all)
fn codec_option(tok: &str) -> Option<String> {
    if tok == "-vcodec" {
        return Some("v".into());
    }
    if tok == "-acodec" {
        return Some("a".into());
    }
    let rest = tok
        .strip_prefix("-c")
        .or_else(|| tok.strip_prefix("-codec"))?;
    if rest.is_empty() {
        return Some(String::new());
    }
    let rest = rest.strip_prefix(':')?;
    let (kind, tail) = rest.split_at(1.min(rest.len()));
    if !(kind == "v" || kind == "a") {
        return None;
    }
    if tail.is_empty() {
        return Some(kind.into());
    }
    let digits = tail.strip_prefix(':')?;
    if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
        Some(kind.into())
    } else {
        None
    }
}

/// runner._copies_reordered_video(cmd): an input from another container than the output's has
/// B-frame video (ffprobe's has_b_frames).
fn copies_reordered_video(cmd: &[String]) -> bool {
    let out_rule = container_rule(&ext_of(cmd.last().unwrap()).to_lowercase()).map(|r| r.2);
    for path in inputs_of(cmd) {
        if !Path::new(&path).is_file() {
            continue;
        }
        if container_rule(&ext_of(&path).to_lowercase()).map(|r| r.2) == out_rule {
            continue;
        }
        let Some(exe) = which("ffprobe") else {
            continue;
        };
        let q = guard_input_protocols(vec![
            exe,
            "-v".into(),
            "error".into(),
            "-select_streams".into(),
            "V:0".into(),
            "-show_entries".into(),
            "stream=has_b_frames".into(),
            "-of".into(),
            "csv=p=0".into(),
            file_arg(&path),
        ]);
        if let Some(out) = capture_plain(&q, Some(probe_limit()), false) {
            let t = out.stdout.trim();
            if !t.is_empty() && t != "0" {
                return true;
            }
        }
    }
    false
}

fn check_container_codecs(cmd: &[String]) {
    let output = cmd.last().unwrap();
    let ext = ext_of(output).to_lowercase();
    let Some((vrule, arule, said, hint)) = container_rule(&ext) else {
        return;
    };
    let mut refused: Vec<(String, String)> = vec![];
    for i in 0..cmd.len().saturating_sub(2) {
        let Some(stream) = codec_option(&cmd[i]) else {
            continue;
        };
        let value = &cmd[i + 1];
        if value != "copy" && !stream.is_empty() {
            let ok = if stream == "v" {
                vrule(value)
            } else {
                arule(value)
            };
            if !ok {
                refused.push((stream.clone(), value.clone()));
            }
        } else if value == "copy"
            && stream != "a"
            && hint == "name a .mp4, .mov or .mkv output"
            && copies_reordered_video(cmd)
        {
            refused.push(("v".into(), "a copy of B-frame video".into()));
        }
    }
    let mut seen: Vec<(String, String)> = vec![];
    for r in refused {
        if !seen.contains(&r) {
            seen.push(r);
        }
    }
    let values: Vec<String> = seen
        .into_iter()
        .filter(|(s, _)| an_input_has(cmd, s))
        .map(|(_, v)| v)
        .collect();
    if !values.is_empty() {
        let container = output.rsplit('.').next().unwrap_or("").to_lowercase();
        refuse(
            "input",
            "output_container_codecs",
            format!(
                "output {} is {said}; this tool writes {} for it",
                repr(output),
                values.join(" and ")
            ),
            Some(hint.into()),
            json!({"output": output, "container": container, "encoders": values}),
        );
    }
}

fn check_picture_into_audio_extension(cmd: &[String]) {
    let output = cmd.last().unwrap();
    let ext = ext_of(output).to_lowercase();
    if !AUDIO_MEDIA_EXT.contains(&ext.as_str()) {
        return;
    }
    if output_opts(cmd).contains(&"-vn".to_string()) {
        return;
    }
    let mut encoders: Vec<String> = vec![];
    for i in 0..cmd.len().saturating_sub(2) {
        if codec_option(&cmd[i]).as_deref() == Some("v") && cmd[i + 1] != "copy" {
            encoders.push(cmd[i + 1].clone());
        }
    }
    if encoders.is_empty() || !an_input_has(cmd, "v") {
        return;
    }
    let mut uniq: Vec<String> = vec![];
    for e in &encoders {
        if !uniq.contains(e) {
            uniq.push(e.clone());
        }
    }
    refuse(
        "input",
        "output_extension_audio_only",
        format!(
            "output {}: {ext} holds sound only, and this run writes a picture ({})",
            repr(output),
            encoders[0]
        ),
        Some("name a video file (.mp4, .mov, .mkv); for the sound alone, ffmpeg-skill cut or ffmpeg-skill audio with an audio extension extracts it".into()),
        json!({"output": output, "extension": ext, "encoders": uniq}),
    );
}

/// The filter names of one graph, in order, once each (runner.graph_filter_names).
pub fn graph_filter_names(graph: &str) -> Vec<String> {
    let mut parts: Vec<String> = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    let chars: Vec<char> = graph.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' && i + 1 < chars.len() {
            cur.push(ch);
            cur.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if ch == '\'' {
            quoted = !quoted;
        } else if (ch == ',' || ch == ';') && !quoted {
            parts.push(std::mem::take(&mut cur));
            i += 1;
            continue;
        }
        cur.push(ch);
        i += 1;
    }
    parts.push(cur);
    let mut names: Vec<String> = vec![];
    for part in parts {
        let mut p = part.trim().to_string();
        while p.starts_with('[') {
            match p.find(']') {
                Some(end) => p = p[end + 1..].trim_start().to_string(),
                None => break,
            }
        }
        let m: String = p
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if m.is_empty() {
            continue;
        }
        if m.len() < p.len() && !"=@[ \t".contains(p[m.len()..].chars().next().unwrap()) {
            continue;
        }
        if m != "sws_flags" && !names.contains(&m) {
            names.push(m);
        }
    }
    names
}

pub fn gpu_family(enc: &str) -> bool {
    enc.ends_with("_videotoolbox") || enc.ends_with("_nvenc")
}

/// ffmpeg's own words for a build without what a command names.
fn part_missing(stderr: &str) -> bool {
    [
        "Unknown encoder",
        "Encoder not found",
        "No such filter",
        "Filter not found",
    ]
    .iter()
    .any(|w| stderr.contains(w))
}

/// Refuses a command that names an encoder or a filter this build does not have, with where to get it.
fn check_build_components(cmd: &[String]) {
    let last_input = (0..cmd.len() - 1)
        .filter(|i| cmd[*i] == "-i")
        .max()
        .map(|i| i as i64)
        .unwrap_or(-1);
    let mut encoders: Vec<String> = vec![];
    let mut streams: Vec<(String, HashSet<String>)> = vec![];
    let mut filters: Vec<String> = vec![];
    let opts: HashSet<String> = output_opts(cmd).into_iter().collect();
    for i in 1..cmd.len() - 1 {
        let (tok, value) = (&cmd[i], &cmd[i + 1]);
        if [
            "-vf",
            "-af",
            "-filter:v",
            "-filter:a",
            "-filter_complex",
            "-lavfi",
        ]
        .contains(&tok.as_str())
        {
            for n in graph_filter_names(value) {
                if !filters.contains(&n) {
                    filters.push(n);
                }
            }
            continue;
        }
        // ^-(?:c|codec):([vas])(?::\d+)?$|^-([vas])codec$
        let kind = if let Some(k) = tok.strip_suffix("codec").and_then(|t| t.strip_prefix('-')) {
            (k.len() == 1 && "vas".contains(k)).then(|| k.to_string())
        } else {
            tok.strip_prefix("-c:")
                .or_else(|| tok.strip_prefix("-codec:"))
                .and_then(|r| {
                    let (k, tail) = r.split_at(1.min(r.len()));
                    let tail_ok = tail.is_empty()
                        || tail.strip_prefix(':').is_some_and(|d| {
                            !d.is_empty() && d.chars().all(|c| c.is_ascii_digit())
                        });
                    ("vas".contains(k) && !k.is_empty() && tail_ok).then(|| k.to_string())
                })
        };
        if (i as i64) > last_input
            && let Some(k) = kind
            && value != "copy"
            && !gpu_family(value)
        {
            if !encoders.contains(value) {
                encoders.push(value.clone());
            }
            match streams.iter_mut().find(|(n, _)| n == value) {
                Some((_, s)) => {
                    s.insert(k);
                }
                None => streams.push((value.clone(), [k].into())),
            }
        }
    }
    let no_stream = |k: &str| match k {
        "v" => "-vn",
        "a" => "-an",
        _ => "-sn",
    };
    for (what, wanted, reason) in [
        ("encoder", &encoders, "encoder_missing"),
        ("filter", &filters, "filter_missing"),
    ] {
        if wanted.is_empty() {
            continue;
        }
        let have = if what == "encoder" {
            ffmpeg_encoders()
        } else {
            ffmpeg_filters()
        };
        if have.is_empty() {
            continue;
        }
        let mut missing: Vec<String> = wanted
            .iter()
            .filter(|n| !have.contains(*n))
            .cloned()
            .collect();
        if what == "encoder" {
            missing.retain(|name| {
                streams
                    .iter()
                    .find(|(n, _)| n == name)
                    .map(|(_, ks)| {
                        ks.iter()
                            .any(|k| !opts.contains(no_stream(k)) && an_input_has(cmd, k))
                    })
                    .unwrap_or(false)
            });
        }
        if let Some(name) = missing.first() {
            let base = filter_missing_hint(name);
            let hint = if what == "filter" {
                base
            } else {
                base.replacen(
                    &format!("no {name} filter"),
                    &format!("no {name} encoder"),
                    1,
                )
            };
            let also = if missing.len() > 1 {
                format!(" (also missing: {})", missing[1..].join(", "))
            } else {
                String::new()
            };
            die_with(
                "ffmpeg",
                format!(
                    "this ffmpeg build has no {name} {what}, which the command this run builds needs{also}"
                ),
                DieOpts {
                    hint: Some(hint),
                    reason: Some(reason.into()),
                    details: Some(json!({"name": name})),
                    ..Default::default()
                },
            );
        }
    }
}

/// {size, mtime_ns} of a regular file (emit.file_identity).
pub fn file_identity(p: &str) -> Option<Value> {
    let m = std::fs::metadata(p).ok()?;
    if !m.is_file() {
        return None;
    }
    Some(json!({"size": m.len(), "mtime_ns": mtime_ns(&m) as i64}))
}

pub fn check_existing_output(cmd: &[String]) {
    let output = cmd.last().unwrap();
    if output == "-" || output.starts_with("pipe:") || output.starts_with('-') {
        return;
    }
    refuse_existing_outputs(std::slice::from_ref(output));
}

/// Set for a tool that is a step of another one, which reads the commands off what is shown.
const WHOLE_ENV: &str = "_FFMPEG_SKILL_WHOLE";

/// A command as it is shown while it runs. An agent pays for every letter it reads, and a graph of some
/// thousand tells it nothing: such a one is named by what it writes. A dry run and `--json` have all of it.
fn in_short(cmd: &[String], line: &str) -> String {
    const LONG: usize = 1200;
    if line.len() <= LONG || std::env::var_os(WHOLE_ENV).is_some() {
        return line.into();
    }
    let writes = cmd.last().map_or("", String::as_str);
    format!(
        "{} ... {} ({} characters, all of them with --json)",
        basename(&cmd[0]),
        crate::py::shell_quote(writes),
        line.chars().count()
    )
}

/// refuse_existing_outputs(paths): every file a run writes, each inside the allowed directories,
/// and refused together when one is there already and --overwrite was not given.
pub fn refuse_existing_outputs(paths: &[String]) {
    let (mut existing, mut facts): (Vec<String>, Vec<Value>) = (vec![], vec![]);
    for output in paths.iter().filter(|p| !p.is_empty()) {
        refuse_output_outside(output);
        let real = realpath(output);
        let m = std::fs::metadata(output).ok().filter(|m| m.is_file());
        record_checked(output, m.is_some());
        let Some(m) = m else { continue };
        if st().written.contains(&real) {
            continue;
        }
        let (size, mt) = (m.len(), mtime_ns(&m));
        st().preexisting.insert(real.clone(), (size, mt));
        if !existing.contains(output) {
            existing.push(output.clone());
            facts.push(
                json!({"path": output, "resolved": real, "size": size, "mtime_ns": mt as i64}),
            );
        }
    }
    let overwrite = st().overwrite;
    if !overwrite {
        // a file the batch running this step delivered, unchanged since, is the run's own
        let keep: Vec<bool> = existing.iter().map(|p| !owned_replaceable(p)).collect();
        let (mut a, mut b) = (keep.iter(), keep.iter());
        existing.retain(|_| *a.next().unwrap());
        facts.retain(|_| *b.next().unwrap());
    }
    if existing.is_empty() || overwrite {
        report_owned_targets(paths);
        return;
    }
    let names: Vec<String> = existing.iter().map(|p| repr(p)).collect();
    let msg = if names.len() == 1 {
        format!(
            "refusing to overwrite existing output {}: pass --overwrite to replace it, or choose another -o path",
            names[0]
        )
    } else {
        format!(
            "refusing to overwrite existing outputs {}: pass --overwrite to replace them, or choose another -o path",
            names.join(", ")
        )
    };
    refuse(
        "input",
        "output_exists",
        msg,
        Some("pass --overwrite, or choose another -o path".into()),
        json!({"outputs": facts}),
    );
}

fn cleanup_partial_output(cmd: &[String]) {
    if !is_ffmpeg(cmd) {
        return;
    }
    drop_earlier_pass();
    let output = cmd.last().unwrap();
    if output.starts_with('-') || output.starts_with("pipe:") || !Path::new(output).exists() {
        return;
    }
    let before = st().preexisting.get(&realpath(output)).copied();
    if let Some(b) = before
        && let Ok(m) = std::fs::metadata(output)
        && (m.len(), mtime_ns(&m)) == b
    {
        return;
    }
    let _ = std::fs::remove_file(output);
}

/// What an earlier pass of this run wrote under the name this one writes over: once this one goes wrong or is
/// stopped, it is not what was asked for, and does not stay there.
pub fn drop_earlier_pass() {
    let earlier = st().earlier_pass.take();
    if let Some(earlier) = earlier {
        let key = realpath(&earlier);
        if crate::bounds::is_as_left(&earlier) {
            let _ = std::fs::remove_file(&earlier);
        }
        st().written.remove(&key);
        put_back(&earlier);
    }
}

/// The file `output` is about to take the place of stays under a hidden name until the run has ended well: another
/// pass may be needed, and that one can fail or be stopped.
fn keep_old(output: &str) {
    let ours = st().written.contains(&realpath(output));
    if ours || !Path::new(output).is_file() || st().kept_old.iter().any(|(o, _)| o == output) {
        return;
    }
    let Ok(hidden) = crate::files::reserve(output, Some("old")) else {
        return;
    };
    let _ = std::fs::remove_file(&hidden);
    // a second name for it, so that there is a file at `output` at every moment; not every disk can
    if crate::files::put_new(output, &hidden)
        .or_else(|_| crate::files::put(output, &hidden))
        .is_ok()
    {
        st().kept_old.push((output.to_string(), hidden));
    }
}

/// What stands at `output` is a pass that was not good enough, and it is made again: whatever ends the run before
/// that is done takes this pass away, and the file that was there before comes back.
pub fn make_again(output: &str) {
    if st().written.contains(&realpath(output)) {
        st().earlier_pass = Some(output.to_string());
    }
}

/// The run was stopped before it could say that what it wrote is good: the files it took the place of are back.
/// A pass that was to be made again goes first: afterwards its name stands for the file that came back.
fn undo() {
    drop_earlier_pass();
    let old: Vec<String> = {
        let s = st();
        let done = |o: &String| s.delivered.iter().any(|(d, _)| realpath(d) == realpath(o));
        let all = s.kept_old.iter().map(|(o, _)| o.clone());
        all.filter(|o| !done(o)).collect()
    };
    for output in old {
        st().written.remove(&realpath(&output));
        put_back(&output);
    }
}

/// The file this run took the place of is where it was.
fn put_back(output: &str) {
    let mut s = st();
    let Some(i) = s.kept_old.iter().position(|(o, _)| o == output) else {
        return;
    };
    let (_, hidden) = s.kept_old.remove(i);
    drop(s);
    if Path::new(output).exists() && !crate::bounds::is_as_left(output) {
        // another run has put its own file there since: that one is newer than both
        let _ = std::fs::remove_file(&hidden);
        return;
    }
    if crate::files::put(&hidden, output).is_ok() {
        // two names of one file: giving the one to the other leaves both
        let _ = std::fs::remove_file(&hidden);
    }
}

/// `output` is made and found good, and the run goes on to another file: what stood there before is not needed again.
pub fn settled(output: &str) {
    let mut s = st();
    if let Some(i) = s.kept_old.iter().position(|(o, _)| o == output) {
        let (_, hidden) = s.kept_old.remove(i);
        drop(s);
        let _ = std::fs::remove_file(hidden);
    }
}

fn remember_output(cmd: &[String]) {
    let output = cmd.last().unwrap();
    if output == "-" || output.starts_with("pipe:") || output.starts_with('-') {
        return;
    }
    remember(output);
}

/// ffmpeg's own words for a failure a caller can act on: (reason, hint, details).
pub fn classify_ffmpeg_failure(stderr: &str) -> Option<(String, String, Value)> {
    let doctor = "`ffmpeg-skill doctor` lists what it has and how to get a fuller build";
    if stderr.contains("No space left on device") {
        return Some(("disk_full".into(), "the disk the output is written to is full: free space there (or write elsewhere with -o) and run again".into(), json!({})));
    }
    let quoted = |pre: &str, post: char| -> Option<String> {
        let i = stderr.find(pre)?;
        let rest = &stderr[i + pre.len()..];
        Some(rest[..rest.find(post)?].to_string())
    };
    let word = |pre: &str, post: &str| -> Option<String> {
        // pre '?([\w-]+)'? post
        let mut from = 0;
        while let Some(i) = stderr[from..].find(pre) {
            let rest = &stderr[from + i + pre.len()..];
            let r = rest.strip_prefix('\'').unwrap_or(rest);
            let name: String = r
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            let after = r[name.len()..]
                .strip_prefix('\'')
                .unwrap_or(&r[name.len()..]);
            if !name.is_empty() && after.starts_with(post) {
                return Some(name);
            }
            from += i + pre.len();
        }
        None
    };
    let enc = quoted("Unknown encoder '", '\'')
        .or_else(|| word("Encoder ", " not found"))
        .or_else(|| word("Requested encoder ", " not found"));
    if stderr.contains("Unknown encoder '") || enc.is_some() {
        let name = enc.unwrap_or_default();
        let hint = format!(
            "this ffmpeg build has no {} encoder: {doctor}",
            if name.is_empty() { "that" } else { &name }
        );
        let d = if name.is_empty() {
            json!({})
        } else {
            json!({"name": name})
        };
        return Some(("encoder_missing".into(), hint, d));
    }
    let filt = quoted("No such filter: '", '\'').or_else(|| word("Filter ", " not found"));
    if let Some(name) = filt {
        let hint = format!("this ffmpeg build has no {name} filter: {doctor}");
        return Some(("filter_missing".into(), hint, json!({"name": name})));
    }
    if stderr.contains("moov atom not found")
        || stderr.lines().any(|l| incomplete_input(l).is_some())
    {
        return Some(("input_incomplete".into(), "the input is incomplete: copy it again from its source; if the recording itself was cut off but has its index, `export --preset copy --repair` writes the part that is there so it can be edited; a missing index cannot be rebuilt".into(), json!({})));
    }
    if stderr.contains("Invalid data found when processing input") {
        return Some(("input_unreadable".into(), "ffmpeg cannot read the input as media: check that it plays and finished copying; `ffmpeg-skill check --content` names damaged spans in a file that does".into(), json!({})));
    }
    None
}

/// What ffmpeg says without the places where it names `path`: a file may be called `No space left on
/// device.mp4`, and that is no reason for anything.
fn without_path(said: &str, path: &str) -> String {
    let named = |before: &str| {
        let bare = before.strip_suffix(['\'', '"']).unwrap_or(before);
        let word = ["file ", "input ", "output ", "for ", "to "];
        before.is_empty() || before.ends_with('\n') || word.iter().any(|w| bare.ends_with(w))
    };
    let over = |after: &str| {
        let rest = after.strip_prefix('.');
        after.starts_with(['\'', '"', ':'])
            || rest.is_some_and(|r| r.is_empty() || r.starts_with(char::is_whitespace))
    };
    let mut out = String::new();
    let mut at = 0;
    for (i, _) in said.match_indices(path) {
        if named(&said[..i]) && over(&said[i + path.len()..]) {
            out.push_str(&said[at..i]);
            out.push_str("<path>");
            at = i + path.len();
        }
    }
    out + &said[at..]
}

/// The failure of an ffmpeg command (runner._fail): kind ffmpeg, exit 1, stderr's last 15 lines.
pub fn fail(cmd: &[String], returncode: i64, stderr: &str, diagnostic: Option<String>) -> ! {
    let lines: Vec<&str> = stderr.trim().lines().collect();
    let tail = lines[lines.len().saturating_sub(15)..].join("\n");
    let mut stderr = stderr.to_string();
    if diagnostic.is_none() {
        let mut paths: Vec<String> = inputs_of(cmd);
        paths.push(cmd.last().unwrap().clone());
        for p in paths {
            for f in [p.clone(), basename(&p)] {
                if !f.is_empty() && f != "-" && classify_ffmpeg_failure(&f).is_some() {
                    stderr = without_path(&stderr, &f);
                }
            }
        }
    }
    let cls = classify_ffmpeg_failure(diagnostic.as_deref().unwrap_or(&stderr));
    let of_chip = crate::gpu::of_failure(cmd, &stderr);
    let (encoder, more) = of_chip.unwrap_or_default();
    let what = format!("{}{encoder}", cmd[0]);
    let head = if returncode == 0 {
        "reported an error despite exit 0".to_string()
    } else {
        format!("failed ({returncode})")
    };
    let mut opts = DieOpts {
        extra: [("ffmpeg_returncode".into(), json!(returncode))]
            .into_iter()
            .chain(more)
            .collect(),
        ..Default::default()
    };
    if let Some((reason, hint, details)) = cls {
        opts.hint = Some(hint);
        opts.reason = Some(reason);
        opts.details = Some(details);
    }
    die_with("ffmpeg", format!("command {head}: {what}\n{tail}"), opts)
}

const EVEN: &str = "scale=trunc(iw/2)*2:trunc(ih/2)*2";

/// An odd-sized frame refused for a 4:2:0 line, in x264's, x265's and SVT-AV1's words.
fn odd_frame(stderr: &str) -> bool {
    [
        "not divisible by 2",
        "integer multiple of the specified chroma subsampling",
        "must be even for YUV_420",
    ]
    .iter()
    .any(|w| stderr.contains(w))
}

/// Each `[K:v]` (`[K:V]`, `[K:v:0]`) of `graph` for a K in `inputs`: where it starts and ends.
fn picture_reads(graph: &str, inputs: &[usize]) -> Vec<(usize, usize)> {
    graph
        .match_indices('[')
        .filter_map(|(at, _)| {
            let rest = &graph[at + 1..];
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let k = &rest[..digits];
            if !inputs.iter().any(|i| i.to_string() == k) {
                return None;
            }
            let tail = rest[digits..]
                .strip_prefix(":v")
                .or_else(|| rest[digits..].strip_prefix(":V"))?;
            let tail = tail.strip_prefix(":0").unwrap_or(tail);
            let after = tail.strip_prefix(']')?;
            Some((at, graph.len() - after.len()))
        })
        .collect()
}

/// The tool's own scaling to square pixels, to even sides: it comes after the one that made the picture even.
fn even_squares(graph: &str) -> String {
    let steps = graph.split(',').map(|step| {
        let (head, size) = step.split_once("scale=")?;
        let (w, h) = size.split_once(':')?;
        let (w, h): (u32, u32) = (w.parse().ok()?, h.parse().ok()?);
        Some(format!("{head}scale={}:{}", w / 2 * 2, h / 2 * 2))
    });
    let words: Vec<&str> = graph.split(',').collect();
    let all: Vec<String> = steps
        .enumerate()
        .map(|(i, even)| {
            let squares = words.get(i + 1).is_some_and(|n| n.starts_with("setsar=1"));
            even.filter(|_| squares).unwrap_or_else(|| words[i].into())
        })
        .collect();
    all.join(",")
}

/// The odd-size retry: the same command with an even scale at the end of its -vf; in a
/// -filter_complex, on each read of the first input's picture, the source the tools' graphs keep the
/// size of, through every input that opens that file (a cut opens it once per range).
fn odd_dimension_retry(cmd: &[String], stderr: &str) -> Option<Vec<String>> {
    if !odd_frame(stderr) || cmd.iter().any(|a| a.contains(EVEN)) {
        return None;
    }
    let mut new = cmd.to_vec();
    if let Some(i) = new.iter().position(|a| a == "-filter_complex") {
        let paths = inputs_of(cmd);
        let same: Vec<usize> = (0..paths.len()).filter(|k| paths[*k] == paths[0]).collect();
        let graph = new[i + 1].clone();
        let reads = picture_reads(&graph, &same);
        if reads.is_empty() {
            return None;
        }
        let mut even = String::new();
        let mut rest = String::new();
        let mut done = 0;
        for (k, (from, to)) in reads.iter().enumerate() {
            even.push_str(&format!("{}{EVEN}[even{k}];", &graph[*from..*to]));
            rest.push_str(&format!("{}[even{k}]", &graph[done..*from]));
            done = *to;
        }
        rest.push_str(&graph[done..]);
        new[i + 1] = even + &even_squares(&rest);
        return Some(new);
    }
    if let Some(i) = new.iter().position(|a| a == "-vf") {
        new[i + 1] = format!("{},{EVEN}", new[i + 1]);
        return Some(new);
    }
    if let Some(i) = new.iter().position(|a| a == "-c:v")
        && new[i + 1] == "copy"
    {
        return None;
    }
    let out = new.pop().unwrap();
    new.extend(["-vf".into(), EVEN.into(), out]);
    Some(new)
}

/// The encoder line's BT.709 matrix -vf folded into the tool's own -vf (color.fold_bt709_matrix,
/// for the one-input commands these tools build).
fn fold_matrix(cmd: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut conv: Option<String> = None;
    let mut at: Option<usize> = None;
    let mut i = 0;
    while i < cmd.len() {
        if cmd[i] == "-vf" && i + 1 < cmd.len() && crate::decision::is_matrix_filter(&cmd[i + 1]) {
            conv = conv.or(Some(cmd[i + 1].clone()));
            at = at.or(Some(out.len()));
            i += 2;
            continue;
        }
        out.push(cmd[i].clone());
        i += 1;
    }
    let Some(conv) = conv else {
        return cmd;
    };
    if let Some(graph_at) = out[..out.len() - 1]
        .iter()
        .position(|a| a == "-filter_complex" || a == "-lavfi")
    {
        let inputs: Vec<&String> = (0..out.len() - 1)
            .filter(|k| out[*k] == "-i")
            .map(|k| &out[k + 1])
            .collect();
        let source: Vec<usize> = (0..inputs.len())
            .filter(|n| inputs[*n] == inputs[0])
            .collect();
        // input index -> (its first reference, the labels standing in for it), in first-seen order
        let mut refs: Vec<(usize, String, Vec<String>)> = vec![];
        let graph = out[graph_at + 1].clone();
        let b = graph.as_bytes();
        let mut new = String::new();
        let mut i = 0;
        while i < b.len() {
            // \[(\d+):[vV](?::0)?\]
            let hit = (|| {
                if b[i] != b'[' {
                    return None;
                }
                let mut j = i + 1;
                let s = j;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                if j == s || b.get(j) != Some(&b':') || !matches!(b.get(j + 1), Some(b'v' | b'V')) {
                    return None;
                }
                let n: usize = graph[s..j].parse().ok()?;
                let mut k = j + 2;
                if b.get(k) == Some(&b':')
                    && b.get(k + 1) == Some(&b'0')
                    && b.get(k + 2) == Some(&b']')
                {
                    k += 2;
                }
                if b.get(k) != Some(&b']') {
                    return None;
                }
                Some((n, k + 1))
            })();
            match hit {
                Some((n, end)) if source.contains(&n) => {
                    let label = format!(
                        "[bt709src{}]",
                        refs.iter().map(|r| r.2.len()).sum::<usize>()
                    );
                    match refs.iter_mut().find(|r| r.0 == n) {
                        Some(r) => r.2.push(label.clone()),
                        None => refs.push((n, graph[i..end].to_string(), vec![label.clone()])),
                    }
                    new.push_str(&label);
                    i = end;
                }
                Some((_, end)) => {
                    new.push_str(&graph[i..end]);
                    i = end;
                }
                None => {
                    let ch = graph[i..].chars().next().unwrap();
                    new.push(ch);
                    i += ch.len_utf8();
                }
            }
        }
        if refs.is_empty() {
            die_with(
                "ffmpeg",
                "internal: a BT.709 matrix conversion was requested for a -filter_complex that never reads input 0's video as [0:v] or [0:V:0]",
                DieOpts::default(),
            );
        }
        let mut chains: Vec<String> = refs
            .iter()
            .map(|(_, r, labels)| {
                format!(
                    "{r}{conv}{}{}",
                    if labels.len() > 1 {
                        format!(",split={}", labels.len())
                    } else {
                        String::new()
                    },
                    labels.concat()
                )
            })
            .collect();
        chains.push(new);
        out[graph_at + 1] = chains.join(";");
        return out;
    }
    if let Some(k) = out[..out.len() - 1].iter().position(|a| a == "-vf") {
        out[k + 1] = format!("{conv},{}", out[k + 1]);
        return out;
    }
    let at = at.unwrap();
    let mut r = out[..at].to_vec();
    r.extend(["-vf".into(), conv]);
    r.extend_from_slice(&out[at..]);
    r
}

/// -aac_coder fast after every AAC encoder from FFmpeg 9.1 on: the other two can go on for ever, as at 16 kHz where
/// sound follows a silence. Every ffmpeg that is started goes through here; a command that is shown as well does so before that.
pub fn pin_aac_coder(cmd: Vec<String>) -> Vec<String> {
    let mut sounds = cmd
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(i, a)| *a == "aac" && codec_option(&cmd[i - 1]).as_deref() == Some("a"));
    if sounds.next().is_none() || cmd.contains(&"-aac_coder".to_string()) {
        return cmd;
    }
    let v = ffmpeg_version();
    // a build that names no release says at most which one it comes after
    let named = st().ffmpeg_version.is_some_and(|known| known.1);
    if v < if named { (9, 1) } else { (9, 0) } {
        return cmd;
    }
    let mut out = vec![];
    for (i, a) in cmd.iter().enumerate() {
        out.push(a.clone());
        if a == "aac" && i > 0 && codec_option(&cmd[i - 1]).as_deref() == Some("a") {
            out.extend(["-aac_coder".into(), "fast".into()]);
        }
    }
    out
}

pub use crate::lock::{Held, Lock, release_locks};

/// Whether a command that writes `output` writes that one file: no pipe or device, no pictures by number, no
/// playlist with its pieces. It is written under a hidden name and takes its own when it is whole, so that a
/// run that is killed leaves no half of one behind.
fn one_file(output: &str) -> bool {
    let pictures = IMAGE2_EXT.contains(&ext_of(output).to_lowercase().as_str());
    !(pictures && output.contains('%')) && can_stage(output)
}

fn can_stage(output: &str) -> bool {
    let path = Path::new(output);
    let ext = ext_of(&basename(output)).to_lowercase();
    !output.starts_with('-')
        && !output.starts_with("pipe:")
        && !["", ".m3u8", ".mpd"].contains(&ext.as_str())
        && (path.is_file() || std::fs::symlink_metadata(path).is_err())
        && Path::new(&dirname(&abspath(output))).is_dir()
}

/// What runs that were killed have left of `output` under their hidden names.
fn sweep_siblings(d: &str, stem: &str, ext: &str) {
    let front = format!(".{}.ffskill-", crate::files::hidden_stem(stem));
    let Ok(all) = std::fs::read_dir(if d.is_empty() { "." } else { d }) else {
        return;
    };
    for e in all.flatten() {
        let name = e.file_name();
        let Some(rest) = name.to_str().and_then(|n| n.strip_prefix(&front)) else {
            continue;
        };
        let old = rest.starts_with("old-");
        let pid = rest.strip_suffix(ext).unwrap_or("").split('-');
        let pid = pid.filter_map(|p| p.parse::<i32>().ok()).next();
        if pid.is_some_and(|p| p > 0 && !crate::signals::alive(p)) {
            // the file such a run was to take the place of comes back where nothing stands in its place
            let place = path_join(d, &format!("{stem}{ext}"));
            if !old || std::fs::symlink_metadata(&place).is_ok() {
                let _ = std::fs::remove_file(e.path());
            } else {
                let _ = crate::files::put(&e.path().to_string_lossy(), &place);
            }
        }
    }
}

/// What a run that was killed, and could not clean up after itself, has left beside `output`: its hidden file, and
/// the lock nobody holds any more.
pub fn sweep_left(output: &str) {
    let base = basename(output);
    let ext = ext_of(&base);
    sweep_siblings(&dirname(output), &base[..base.len() - ext.len()], &ext);
    let lock = path_join(
        &dirname(output),
        &format!(".{}.ffskill-lock", crate::files::hidden_stem(&base)),
    );
    if Path::new(&lock).exists() {
        // taken over, since its owner is gone, and given back
        drop(Lock::acquire(output));
    }
}

pub fn reserve_sibling(output: &str) -> String {
    let base = basename(output);
    let ext = ext_of(&base);
    sweep_siblings(&dirname(output), &base[..base.len() - ext.len()], &ext);
    // where no file can be made, ffmpeg says why of the name it was given
    crate::files::reserve(output, None).unwrap_or_else(|(path, _)| path)
}

fn record_media_write(cmd: &[String], output: &str) {
    let opts = output_opts(cmd);
    let mut codecs: Vec<(String, String)> = vec![];
    for w in opts.windows(2) {
        let a = &w[0];
        let is_codec = a == "-c"
            || a == "-codec"
            || a.starts_with("-c:")
            || a.starts_with("-codec:")
            || (a.len() == 7 && a.ends_with("codec") && "vasdt".contains(&a[1..2]));
        if is_codec {
            codecs.push((a.clone(), w[1].clone()));
        }
    }
    let mut s = st();
    if codecs.iter().any(|(a, _)| a == "-c" || a == "-codec")
        && codecs.iter().all(|(_, v)| v == "copy")
    {
        s.stream_copy_outputs.insert(realpath(output));
    } else {
        s.encoded_media = true;
    }
}

/// The filters that take a picture's two fields apart.
const DEINTERLACERS: [&str; 6] = ["yadif", "bwdif", "w3fdif", "estdif", "nnedi", "kerndeint"];

/// Notes each input marked interlaced whose picture this command encodes as whole frames, once and
/// by name. Judged from the command, so it holds for every tool that encodes and for a dry run.
/// Nothing is said of a stream copy or an FFV1 encode, which keep the fields, of a measurement,
/// which writes no picture, or of a graph that deinterlaces.
fn note_interlaced_sources(cmd: &[String]) {
    if st().interlaced_inputs.is_empty() {
        return;
    }
    let encoder = cmd
        .windows(2)
        .rev()
        .find(|w| ["-c:v", "-vcodec", "-codec:v"].contains(&w[0].as_str()))
        .map(|w| w[1].as_str())
        .or_else(|| {
            cmd.last()
                .is_some_and(|o| o.to_lowercase().ends_with(".gif"))
                .then_some("gif")
        });
    if matches!(encoder, None | Some("copy" | "ffv1")) {
        return;
    }
    const GRAPH_OPTIONS: [&str; 6] = [
        "-vf",
        "-af",
        "-filter:v",
        "-filter:a",
        "-filter_complex",
        "-lavfi",
    ];
    let graph = cmd
        .windows(2)
        .filter(|w| GRAPH_OPTIONS.contains(&w[0].as_str()))
        .map(|w| w[1].as_str())
        .collect::<Vec<_>>()
        .join(";");
    if graph_filter_names(&graph)
        .iter()
        .any(|n| DEINTERLACERS.contains(&n.as_str()))
    {
        return;
    }
    let maps: Vec<String> = output_opts(cmd)
        .windows(2)
        .filter(|w| w[0] == "-map")
        .map(|w| w[1].clone())
        .collect();
    let selected = !maps.is_empty() || cmd.iter().any(|t| t == "-filter_complex" || t == "-lavfi");
    // a list for the concat demuxer names the probed files itself, and a file this run wrote holds
    // the picture of the ones it probed
    let listed = cmd.windows(2).any(|w| w[0] == "-f" && w[1] == "concat");
    for (n, path) in inputs_of(cmd).iter().enumerate() {
        let mapped = maps.iter().any(|m| {
            m.strip_prefix(&n.to_string()).is_some_and(|rest| {
                rest.starts_with(":v") || rest.starts_with(":V") || rest.is_empty() || rest == "?"
            })
        });
        let read = graph.contains(&format!("[{n}:v")) || graph.contains(&format!("[{n}:V"));
        if !(read || mapped || (n == 0 && !selected)) {
            continue;
        }
        let real = realpath(path);
        let mut said: Vec<String> = vec![];
        {
            let mut s = st();
            let keys: Vec<String> = if listed || s.written.contains(&real) {
                s.interlaced_inputs.iter().map(|(p, _)| p.clone()).collect()
            } else {
                vec![real.clone()]
            };
            for key in keys {
                if let Some(i) = s.interlaced_inputs.iter().position(|(p, _)| *p == key) {
                    let (_, words) = s.interlaced_inputs.remove(i);
                    if !s.written.contains(&key) {
                        said.push(words);
                    }
                }
            }
        }
        said.into_iter().for_each(note);
    }
}

/// ffmpeg-skill's run() for an ffmpeg command: checked, recorded, echoed, skipped under
/// --dry-run, written beside an existing output, retried at an even size. `check`: a failure ends
/// the run; otherwise it is returned.
pub fn run_ffmpeg(cmd: Vec<String>, check: bool) -> Output {
    run_told(cmd, check, true, None)
}

/// The same without a word on stderr.
pub fn run_ffmpeg_unechoed(cmd: Vec<String>) -> Output {
    run_told(cmd, true, false, None)
}

/// The same for a command that only measures: recorded, not echoed, and its failure returned.
pub fn run_ffmpeg_quiet(cmd: Vec<String>) -> Output {
    run_told(cmd, false, false, None)
}

/// The command that ran in place of the one recorded last, recorded under the output's own name.
fn named_as_run(cmd: &[String], output: &str) -> String {
    let mut shown = cmd.to_vec();
    *shown.last_mut().unwrap() = output.to_string();
    let line = cmdline(&shown);
    *st().commands.last_mut().unwrap() = line.clone();
    line
}

/// A command run, and once more at an even size where the encoder refused an odd one: what came of it,
/// and the command that ran.
fn run_at_an_even_size(cmd: Vec<String>, output: &str) -> (Output, Vec<String>) {
    let proc = execute(&cmd);
    if proc.code == 0 {
        return (proc, cmd);
    }
    if let Some(retry) = odd_dimension_retry(&cmd, &proc.stderr) {
        record_fallback(
            "source has odd dimensions; scaling to even before encoding (yuv420p needs it)",
            "odd_dimensions_scaled_even",
            vec![
                ("output", json!(output)),
                ("scale", json!("scale=trunc(iw/2)*2:trunc(ih/2)*2")),
            ],
        );
        named_as_run(&retry, output);
        return (execute(&retry), retry);
    }
    if odd_frame(&proc.stderr) {
        die(
            "the source has odd dimensions (width or height not divisible by 2) and this tool's filter graph cannot pad them itself; make them even first, e.g. ffmpeg-skill fit --width/--height, then retry",
        );
    }
    (proc, cmd)
}

/// Inspect the completed file while the old destination is still in place.
/// A failed inspection is an output error, never a reason to retry the encode.
type Inspect<'a> = dyn FnMut(&str) -> Option<(String, DieOpts)> + 'a;
pub(crate) fn run_ffmpeg_inspected(
    cmd: Vec<String>,
    check: bool,
    inspect: &mut Inspect<'_>,
) -> Output {
    run_told(cmd, check, true, Some(inspect))
}

fn run_told(
    cmd: Vec<String>,
    check: bool,
    echo: bool,
    inspect: Option<&mut Inspect<'_>>,
) -> Output {
    refuse_url_media(&cmd);
    let cmd = guard_input_names(cmd);
    let cmd = crate::stage::stage_command(pin_aac_coder(fold_matrix(cmd)));
    check_no_overwrite_input(&cmd);
    check_output_path(&cmd);
    check_output_extension(&cmd);
    check_container_codecs(&cmd);
    check_picture_into_audio_extension(&cmd);
    if st().dry_run {
        check_build_components(&cmd);
    }
    check_existing_output(&cmd);
    note_interlaced_sources(&cmd);
    let line = cmdline(&cmd);
    let dry = {
        let mut s = st();
        s.commands.push(line.clone());
        s.dry_run
    };
    if echo && !matches!(crate::args::tool().split(' ').next(), Some("make" | "edit")) {
        if dry {
            info(&format!("[dry-run] $ {line}"));
        } else {
            info(&format!("$ {}", in_short(&cmd, &line)));
        }
    }
    if dry {
        return Output {
            code: 0,
            stdout: String::new(),
            stderr: String::new(),
            raw: vec![],
        };
    }
    flush_pending_files(&cmd);
    let output = cmd.last().unwrap().clone();
    let _lock = Lock::take(&output);
    refuse_changed_output(&output, None);
    // An inspected container is a single file, even with a literal percent
    // in its path. Never overwrite the destination before inspecting it.
    if inspect.is_some() && !can_stage(&output) {
        die_with(
            "output",
            "metadata verification needs a regular output file with an extension",
            DieOpts::default(),
        );
    }
    let (exec_cmd, tmp) = if inspect.is_some() || one_file(&output) {
        let tmp = reserve_sibling(&output);
        let mut c = cmd.clone();
        *c.last_mut().unwrap() = tmp.clone();
        // the hidden name is there already, empty, and ffmpeg has to be told that it may write it
        if !c.iter().any(|w| w == "-y") {
            c.insert(1, "-y".into());
        }
        (c, Some(tmp))
    } else {
        (cmd.clone(), None)
    };
    let again = tmp.is_some() && st().written.contains(&realpath(&output));
    st().earlier_pass = again.then(|| output.clone());
    let (mut proc, mut tried) = run_at_an_even_size(exec_cmd.clone(), &output);
    if let Some(tmp) = &tmp {
        proc.stderr = proc.stderr.replace(tmp.as_str(), &output);
    }
    if proc.code != 0 && part_missing(&proc.stderr) {
        // said better than ffmpeg does. Asked now and not before each run: two lists cost as much as a short encode
        cleanup_partial_output(&exec_cmd);
        drop_earlier_pass();
        st().commands.pop();
        check_build_components(&cmd);
        st().commands.push(line.clone());
    }
    if proc.code != 0
        && let Some((reason, cpu)) = crate::gpu::way_back(&tried, &proc.stderr)
    {
        info(&format!("{reason}; retrying on the CPU encoder"));
        let line = named_as_run(&cpu, &output);
        if echo {
            info(&format!("$ {line}"));
        }
        (proc, tried) = run_at_an_even_size(cpu, &output);
        crate::gpu::retried(&reason, proc.code == 0);
    }
    if proc.code != 0 && check {
        drop_earlier_pass();
        fail(&tried, proc.code, &proc.stderr, None);
    }
    st().earlier_pass = None;
    if let Some(tmp) = tmp {
        let inspecting = proc.code == 0 && inspect.is_some();
        if proc.code == 0
            && let Some(inspect) = inspect
        {
            // A probe can exit the process on timeout. Clean up on that path
            // too, and never describe this private file as a kept delivery.
            let key = realpath(&tmp);
            st().written.remove(&key);
            st().temp_files.push(tmp.clone());
            if let Some((message, options)) = inspect(&tmp) {
                die_with("output", message, options);
            }
        }
        let nothing = std::fs::metadata(&tmp).is_ok_and(|m| m.len() == 0);
        if proc.code == 0 && nothing && !Path::new(&output).exists() {
            // ffmpeg ended well and wrote no byte: there is no file, and no empty one is left
            let _ = std::fs::remove_file(&tmp);
        } else if proc.code == 0 {
            refuse_changed_output(&output, Some(&tmp));
            keep_old(&output);
            if let Err(e) = crate::files::put(&tmp, &output) {
                cleanup_partial_output(&exec_cmd);
                put_back(&output);
                die_with(
                    "output",
                    format!("could not replace {output} with the new output: {e}"),
                    DieOpts::default(),
                );
            }
            remember(&output);
        } else {
            cleanup_partial_output(&exec_cmd);
        }
        if inspecting {
            st().temp_files.retain(|path| path != &tmp);
        }
    }
    if proc.code == 0 {
        record_media_write(&tried, &output);
    }
    proc
}

/// runner.place_output(src, dst, move=True): a file the tool wrote beside `dst` (sibling_temp)
/// renamed into place under the output guards and the output's lock, remembered as this run's
/// (and as a stream copy when `src` was one).
pub fn place_output_move(src: &str, dst: &str) {
    let cmd = vec!["ffmpeg".to_string(), dst.to_string()];
    check_output_path(&cmd);
    check_existing_output(&cmd);
    let _lock = Lock::take(dst);
    refuse_changed_output(dst, None);
    let copied = st().stream_copy_outputs.contains(&realpath(src));
    if let Err(e) = crate::files::put(src, dst) {
        crate::files::not_placed(dst, &e);
    }
    remember_output(&cmd);
    if copied {
        st().stream_copy_outputs.insert(realpath(dst));
    }
}

/// runner.place_output(src, dst): an already-made file copied to `dst` under the rules of an
/// ffmpeg output (the path, an existing file, the output's lock), through a sibling temp.
pub fn place_output(src: &str, dst: &str) {
    let cmd = vec!["ffmpeg".to_string(), dst.to_string()];
    check_output_path(&cmd);
    check_existing_output(&cmd);
    let _lock = Lock::take(dst);
    refuse_changed_output(dst, None);
    let copied = st().stream_copy_outputs.contains(&realpath(src));
    if let Err(e) = crate::files::copy(src, dst) {
        die_with(
            "output",
            format!(
                "could not place {dst}: {}",
                crate::pyjson::os_error(&e, src)
            ),
            DieOpts::default(),
        );
    }
    remember_output(&cmd);
    if copied {
        st().stream_copy_outputs.insert(realpath(dst));
    }
}

/// runner.sibling_temp(dst, tag): a hidden name beside `dst`, with its extension.
pub fn sibling_temp(dst: &str, tag: &str) -> String {
    let (d, base) = (dirname(dst), basename(dst));
    let ext = ext_of(&base);
    let stem = crate::files::hidden_stem(&base[..base.len() - ext.len()]);
    let pid = std::process::id();
    let join = |name: String| path_join(&d, &name);
    let mut path = join(format!(".{stem}.ffskill-{tag}-{pid}{ext}"));
    let mut n = 1;
    while std::fs::symlink_metadata(&path).is_ok() {
        n += 1;
        path = join(format!(".{stem}.ffskill-{tag}-{pid}-{n}{ext}"));
    }
    path
}

/// ffmpeg_base(): the absolute ffmpeg and the options every command starts with.
pub fn ffmpeg_base() -> Vec<String> {
    let exe = require_tool("ffmpeg");
    vec![
        exe,
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-y".into(),
    ]
}

// ---- run_keeping_subtitles ---------------------------------------------------------------------

const TEXT_SUBTITLES: [&str; 8] = [
    "mov_text", "subrip", "srt", "ass", "ssa", "webvtt", "text", "eia_608",
];

pub fn subtitle_codec_for(codec: &str, out_ext: &str) -> &'static str {
    let e = out_ext.trim_start_matches('.').to_lowercase();
    let mp4 = ["mp4", "m4v", "mov"].contains(&e.as_str());
    if e == "mov" && codec == "eia_608" {
        return "copy";
    }
    if mp4 && TEXT_SUBTITLES.contains(&codec) && codec != "mov_text" {
        return "mov_text";
    }
    if e == "mkv" && codec == "mov_text" {
        return "srt";
    }
    if e == "webm" && TEXT_SUBTITLES.contains(&codec) && codec != "webvtt" {
        return "webvtt";
    }
    "copy"
}

pub fn carried_stream_maps(
    src: Option<&str>,
    output: &str,
    chapters: bool,
    attachments: bool,
) -> Vec<String> {
    let Some(src) = src.filter(|s| Path::new(s).is_file()) else {
        return vec![];
    };
    let mut args = vec![
        "-v",
        "error",
        "-show_entries",
        "stream=index,codec_type,codec_tag_string:chapter=id",
        "-of",
        "json",
    ]
    .into_iter()
    .map(String::from)
    .collect::<Vec<_>>();
    args.extend(input_format_args(src));
    args.push(file_arg(src));
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some(out) = ffprobe_quiet(&refs) else {
        return vec![];
    };
    let Ok(doc) = serde_json::from_str::<Value>(if out.stdout.is_empty() {
        "{}"
    } else {
        &out.stdout
    }) else {
        return vec![];
    };
    let streams = doc["streams"].as_array().cloned().unwrap_or_default();
    let mut maps = vec![];
    let has_chapters = doc["chapters"].as_array().is_some_and(|c| !c.is_empty());
    if chapters && has_chapters {
        for s in &streams {
            if s["codec_type"] == "data"
                && s["codec_tag_string"].as_str().unwrap_or("").to_lowercase() == "text"
            {
                maps.extend(["-map".to_string(), format!("-0:{}", s["index"])]);
            }
        }
    }
    let mkv = [".mkv", ".mka", ".mks"].contains(&ext_of(output).to_lowercase().as_str());
    if attachments && mkv && streams.iter().any(|s| s["codec_type"] == "attachment") {
        maps.extend(["-map", "0:t?", "-c:t", "copy"].map(String::from));
    }
    maps
}

fn subtitle_codec_args(src: Option<&str>, output: &str) -> Vec<String> {
    let mut args = vec!["-c:s".to_string(), "copy".to_string()];
    let Some(src) = src.filter(|s| Path::new(s).is_file()) else {
        return args;
    };
    let mut q: Vec<String> = [
        "-v",
        "error",
        "-select_streams",
        "s",
        "-show_entries",
        "stream=codec_name",
        "-of",
        "csv=p=0",
    ]
    .map(String::from)
    .to_vec();
    q.extend(input_format_args(src));
    q.push(file_arg(src));
    let refs: Vec<&str> = q.iter().map(String::as_str).collect();
    let Some(out) = ffprobe_quiet(&refs) else {
        return args;
    };
    let ext = ext_of(output);
    for (n, codec) in out
        .stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .enumerate()
    {
        let conv = subtitle_codec_for(codec, &ext);
        if conv != "copy" {
            args.extend([format!("-c:s:{n}"), conv.to_string()]);
        }
    }
    args
}

fn non_av_kinds(src: Option<&str>) -> Option<(usize, usize)> {
    let src = src.filter(|s| Path::new(s).is_file())?;
    let mut q: Vec<String> = [
        "-v",
        "error",
        "-show_entries",
        "stream=codec_type",
        "-of",
        "csv=p=0",
    ]
    .map(String::from)
    .to_vec();
    q.extend(input_format_args(src));
    q.push(file_arg(src));
    let refs: Vec<&str> = q.iter().map(String::as_str).collect();
    let out = ffprobe_quiet(&refs)?;
    let kinds: Vec<String> = out
        .stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.trim().trim_matches(',').to_string())
        .collect();
    if out.code != 0 || kinds.is_empty() {
        return None;
    }
    Some((
        kinds.iter().filter(|k| *k == "subtitle").count(),
        kinds.iter().filter(|k| *k == "data").count(),
    ))
}

fn has_non_av_streams(cmd: &[String]) -> bool {
    let Some(src) = inputs_of(cmd).into_iter().next() else {
        return true;
    };
    if !Path::new(&src).is_file() {
        return true;
    }
    let mut q: Vec<String> = [
        "-v",
        "error",
        "-show_entries",
        "stream=codec_type",
        "-of",
        "csv=p=0",
    ]
    .map(String::from)
    .to_vec();
    q.extend(input_format_args(&src));
    q.push(file_arg(&src));
    let refs: Vec<&str> = q.iter().map(String::as_str).collect();
    let Some(out) = ffprobe_quiet(&refs) else {
        return true;
    };
    let kinds: HashSet<String> = out
        .stdout
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    kinds.is_empty()
        || ["subtitle", "data", "attachment"]
            .iter()
            .any(|k| kinds.contains(*k))
}

fn record_non_av_retry(attempt: &Output, output: &str, going: &[&str]) {
    let lines: Vec<&str> = attempt
        .stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let joined = lines[lines.len().saturating_sub(3)..].join(" | ");
    let chars: Vec<char> = joined.chars().collect();
    let error: String = chars[chars.len().saturating_sub(500)..].iter().collect();
    let shown = if error.is_empty() {
        format!("ffmpeg exit {}", attempt.code)
    } else {
        error.clone()
    };
    record_fallback(
        &format!(
            "the {} stream(s) could not be written into {} ({shown}); encoding again without them",
            going.join(" and "),
            basename(output)
        ),
        "non_av_streams_dropped",
        vec![
            ("output", json!(output)),
            ("returncode", json!(attempt.code)),
            ("error", json!(error)),
            ("dropped", json!(going)),
        ],
    );
}

pub fn fail_if_classified(attempt: &Output, cmd: &[String]) {
    if attempt.code != 0 && classify_ffmpeg_failure(&attempt.stderr).is_some() {
        fail(cmd, attempt.code, &attempt.stderr, None);
    }
}

/// Run `cmd` (its output not yet appended) keeping the source's subtitle and data streams where
/// the container takes them; true when one of them is not in the output.
pub fn run_keeping_subtitles(cmd: Vec<String>, output: &str) -> bool {
    run_keeping_subtitles_relabel(cmd, output, false)
}

/// run_keeping_subtitles(cmd, output, relabel_timecode): the source's timecode data track is not
/// copied when the command writes its own start label.
pub fn run_keeping_subtitles_relabel(
    cmd: Vec<String>,
    output: &str,
    relabel_timecode: bool,
) -> bool {
    let relabel = relabel_timecode || cmd.iter().any(|a| a.starts_with("timecode="));
    let src = inputs_of(&cmd).into_iter().next();
    let mut sub_args: Vec<String> = vec!["-map".into(), "0:s?".into()];
    sub_args.extend(carried_stream_maps(src.as_deref(), output, false, true));
    sub_args.extend(subtitle_codec_args(src.as_deref(), output));
    let mut data_args: Vec<String> = vec!["-map".into(), "0:d?".into()];
    if relabel {
        data_args.extend(["-map".into(), "-0:d:m:timecode".into()]);
    }
    data_args.extend(carried_stream_maps(src.as_deref(), output, true, false));
    data_args.extend(["-c:d".into(), "copy".into()]);
    let with = |parts: &[&Vec<String>]| -> Vec<String> {
        let mut c = cmd.clone();
        for p in parts {
            c.extend(p.iter().cloned());
        }
        c.push(output.to_string());
        c
    };
    let first_cmd = with(&[&sub_args, &data_args]);
    let first = run_ffmpeg(first_cmd.clone(), false);
    if first.ok() {
        return false;
    }
    // what ran: the first attempt's command as recorded (an even-size retry included)
    if classify_ffmpeg_failure(&first.stderr).is_some() || !has_non_av_streams(&cmd) {
        fail(&first_cmd, first.code, &first.stderr, None);
    }
    let kinds = non_av_kinds(src.as_deref());
    let both = kinds.is_none_or(|(s, d)| s > 0 && d > 0);
    let mut attempt = first;
    if both {
        record_non_av_retry(&attempt, output, &["data"]);
        let second_cmd = with(&[&sub_args]);
        attempt = run_ffmpeg(second_cmd.clone(), false);
        if attempt.ok() {
            if st().dry_run || kinds.is_none() {
                return true;
            }
            let written = non_av_kinds(Some(output));
            return written.is_none_or(|(_, d)| d < kinds.unwrap().1);
        }
        fail_if_classified(&attempt, &second_cmd);
    }
    let going: Vec<&str> = match kinds {
        None => vec!["subtitle", "data"],
        Some((s, d)) => {
            let v: Vec<&str> = [("subtitle", s), ("data", d)]
                .iter()
                .filter(|(_, n)| *n > 0)
                .map(|(k, _)| *k)
                .collect();
            if v.is_empty() {
                vec!["subtitle", "data"]
            } else {
                v
            }
        }
    };
    record_non_av_retry(&attempt, output, &going);
    let mut last = cmd.clone();
    last.push(output.to_string());
    run_ffmpeg(last, true);
    true
}

// ---- chapters moved onto the output's clock -----------------------------------------------------

/// runner.declare_time_map(how): how a tool that changes the output's length moved its chapters.
pub fn declare_time_map(how: &str) {
    st().time_mapped = Some(how.to_string());
}

/// _drawtext_tmpdir(create): the run's private directory for the side files a command reads
/// (mkdtemp, removed when the run ends); under --dry-run only the name it would have.
pub fn text_tmpdir(create: bool) -> String {
    let made = {
        let s = st();
        s.text_tmpdir.clone().or(s.text_tmpdir_kept.clone())
    };
    if let Some(d) = made
        && Path::new(&d).is_dir()
    {
        return d;
    }
    if !create {
        let name = format!("ffmpeg-skill-text-{}", std::process::id());
        return path_join(&temp_root(), &name);
    }
    if let Some(dir) = crate::stage::recipe_text_dir() {
        // a planned stage's text is read by the one-pass export after this process ends
        let _ = std::fs::create_dir_all(&dir);
        st().text_tmpdir_kept = Some(dir.clone());
        return dir;
    }
    let path = make_dir_in(&temp_root(), "ffmpeg-skill-text-").unwrap_or_else(|e| no_room(&e));
    st().text_tmpdir = Some(path.clone());
    path
}

/// drawtext_text_opts(text): `textfile=<path>:expansion=none`, the text in a file of the run's
/// private directory, written by run_ffmpeg() only if the command names it.
pub fn drawtext_text_opts(text: &str) -> String {
    let cleaned = crate::py::drawtext_clean(text);
    let name = format!("t_{}.txt", &crate::py::sha256_hex(cleaned.as_bytes())[..16]);
    let dry = st().dry_run;
    let path = path_join(&text_tmpdir(!dry), &name);
    st().pending_files.push((path.clone(), cleaned));
    format!(
        "textfile={}:expansion=none",
        crate::decision::escape_filter_path(&path)
    )
}

/// Write the side files this command names (flush_drawtext_textfiles), past the dry-run return.
pub fn flush_pending_files(cmd: &[String]) {
    let pending = st().pending_files.clone();
    if pending.is_empty() {
        return;
    }
    let joined = cmd.join(" ");
    for (path, body) in pending {
        if !joined.contains(&basename(&path)) || Path::new(&path).exists() {
            continue;
        }
        os::write_private(&path, &body).unwrap_or_else(|e| no_room(&e));
    }
}

/// with_mapped_chapters(cmd, meta, to_output, length): `cmd` (without its output) with the
/// source's chapters moved onto the output's clock, as an ffmetadata input of their own.
pub fn with_mapped_chapters(
    cmd: Vec<String>,
    meta: &Value,
    to_output: impl Fn(f64) -> f64,
    length: Option<f64>,
) -> Vec<String> {
    let chapters = meta["chapters"].as_array().cloned().unwrap_or_default();
    declare_time_map("mapped");
    if chapters.is_empty() || cmd.iter().any(|a| a == "-map_chapters") {
        return cmd;
    }
    let mut mapped: Vec<(f64, f64, String)> = vec![];
    for c in &chapters {
        let t = |k: &str| c[k].as_f64().filter(|x| *x != 0.0).unwrap_or(0.0);
        let (x, y) = (to_output(t("start")), to_output(t("end")));
        let (a, b) = if y < x { (y, x) } else { (x, y) };
        let a = a.max(0.0);
        let b = match length.filter(|l| *l != 0.0) {
            Some(l) => b.min(l),
            None => b,
        };
        if b - a >= 0.0005 {
            let title = c["title"].as_str().unwrap_or("").to_string();
            mapped.push((a, b, title));
        }
    }
    mapped.sort_by(|p, q| {
        p.0.partial_cmp(&q.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(p.1.partial_cmp(&q.1).unwrap_or(std::cmp::Ordering::Equal))
            .then(p.2.cmp(&q.2))
    });
    let esc = |v: &str| -> String {
        v.chars()
            .map(|ch| {
                if "=;#\\\n".contains(ch) {
                    format!("\\{ch}")
                } else {
                    ch.to_string()
                }
            })
            .collect()
    };
    let mut body = String::from(";FFMETADATA1\n");
    for (a, b, t) in &mapped {
        body.push_str(&format!(
            "[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle={}\n",
            round_int(a * 1000.0),
            round_int(b * 1000.0),
            esc(t)
        ));
    }
    let dry = st().dry_run;
    let n_pending = st().pending_files.len();
    let path = path_join(
        &text_tmpdir(!dry),
        &format!("chapters-{}-{n_pending}.ffmeta", std::process::id()),
    );
    st().pending_files.push((path.clone(), body));
    let last = cmd.iter().rposition(|a| a == "-i").unwrap();
    let n = cmd.iter().filter(|a| *a == "-i").count();
    let mut out: Vec<String> = cmd[..last + 2].to_vec();
    out.extend(["-f".into(), "ffmetadata".into(), "-i".into(), path]);
    out.extend(cmd[last + 2..].iter().cloned());
    out.extend(["-map_chapters".into(), n.to_string()]);
    out
}

// ---- what stabilize and insert use --------------------------------------------------------------

/// Where the machine lets nothing be put aside for the run.
pub fn no_room(e: &std::io::Error) -> ! {
    die_with(
        "output",
        format!(
            "nothing can be put aside in {}: {}",
            temp_root(),
            crate::os::strerror(e)
        ),
        DieOpts {
            hint: Some("free space there, or name another folder with TMPDIR".into()),
            ..Default::default()
        },
    )
}

/// A folder the caller named, made with the ones above it.
pub fn make_folder(path: &str) {
    if let Err(e) = std::fs::create_dir_all(path) {
        use std::io::ErrorKind::{AlreadyExists, NotADirectory};
        if matches!(e.kind(), AlreadyExists | NotADirectory) {
            die(format!(
                "{path} cannot be a folder: a file has that name, or one on the way to it"
            ));
        }
        let why = crate::pyjson::os_call_error(&e, path);
        die(format!("the folder cannot be made: {why}"));
    }
}

/// A file the run makes for itself, in its own temporary folder.
pub fn write_own(path: &str, text: &str) {
    crate::files::own_text(path, text);
}

/// tempfile.mkdtemp(prefix=...) under the temp root: a private directory the run removes when it
/// ends (and the tool may remove sooner with remove_temp_dir).
pub fn make_temp_dir(prefix: &str) -> String {
    let path = make_dir_in(&temp_root(), prefix).unwrap_or_else(|e| no_room(&e));
    st().temp_dirs.push(path.clone());
    path
}

/// The end of a `with tempfile.TemporaryDirectory()` block: the directory and what is in it removed.
pub fn remove_temp_dir(path: &str) {
    let _ = std::fs::remove_dir_all(path);
    st().temp_dirs.retain(|d| d != path);
}

/// probe.probed_maps(meta): `-map` for the picture and the sound probe() describes.
pub fn probed_maps(meta: &Value) -> Vec<String> {
    let mut out = vec![];
    if crate::decision::truthy(&meta["video"]) {
        out.extend([
            "-map".into(),
            format!("0:{}", crate::analysis::PROBED_VIDEO),
        ]);
    }
    if crate::decision::truthy(&meta["audio"]) {
        out.extend(["-map".into(), "0:a:0".into()]);
    }
    out
}

/// runner.require_filter(name, why): refused before ffmpeg runs when this build has no `name`.
pub fn require_filter(name: &str, why: &str) {
    let names = ffmpeg_filters();
    if names.is_empty() || names.contains(name) {
        return;
    }
    die_with(
        "ffmpeg",
        format!("this ffmpeg build has no {name} filter, which {why} needs"),
        DieOpts {
            hint: Some(filter_missing_hint(name)),
            reason: Some("filter_missing".into()),
            details: Some(json!({"name": name})),
            ..Default::default()
        },
    );
}

const STILL_PATTERN_EXT: [&str; 21] = [
    ".png", ".jpg", ".jpeg", ".webp", ".bmp", ".tif", ".tiff", ".dpx", ".exr", ".tga", ".ppm",
    ".pgm", ".pbm", ".pam", ".sgi", ".jp2", ".j2k", ".xbm", ".xpm", ".pcx", ".qoi",
];

/// runner.still_input_args(path): image2 named for a still whose path has a `%` in it.
pub fn still_input_args(path: &str) -> Vec<String> {
    if path.contains('%') && STILL_PATTERN_EXT.contains(&ext_of(path).to_lowercase().as_str()) {
        return ["-f", "image2", "-pattern_type", "none"]
            .map(String::from)
            .to_vec();
    }
    vec![]
}

// ---- running a sibling tool (report, verify) ----------------------------------------------------

/// This tool's own name.
pub fn tool_name() -> String {
    crate::args::tool()
}

/// child_args(): the shared flags a tool that runs its siblings forwards to them.
pub fn child_args() -> Vec<String> {
    let s = st();
    let mut a: Vec<String> = vec![];
    if s.fast {
        a.push("--fast".into());
    }
    if s.dry_run {
        a.push("--dry-run".into());
    }
    if s.overwrite {
        a.push("--overwrite".into());
    }
    a.push("--timeout".into());
    a.push(crate::py::g(s.timeout));
    a
}

/// How long one tool started from here may go on: four FFmpeg runs of --timeout, and a minute.
pub fn child_limit() -> Option<f64> {
    let t = st().timeout;
    if t == 0.0 || t.is_nan() || t > crate::state::MAX_TIMEOUT {
        return None;
    }
    Some(t * 4.0 + 60.0)
}

/// The command that starts the tool `name`: this program again, whatever name it was started by.
pub fn sibling_tool(name: &str) -> Vec<String> {
    let me = crate::os::own_program().to_string_lossy().into_owned();
    vec![me, crate::tools::BY_NAME.into(), name.into()]
}

/// run_tool([script, *args]): a sibling tool run to its end under child_limit(), its stdin its
/// own; (exit code, stdout, stderr). Its argparse lines name it as the Python script does
/// (`check.py: error: ...`). Past the ceiling it is stopped and its stdout is a timeout failure
/// document, exit 124, as the reference builds one.
pub fn run_tool(name: &str, args: &[String]) -> (i32, String, String) {
    run_tool_env(name, args, &[])
}

/// run_tool(argv, env=...): variables added to the child's environment.
pub fn run_tool_env(name: &str, args: &[String], env: &[(&str, String)]) -> (i32, String, String) {
    run_tool_within(name, args, env, child_limit())
}

/// run_tool() under a ceiling of the caller's.
pub fn run_tool_within(
    name: &str,
    args: &[String],
    env: &[(&str, String)],
    limit: Option<f64>,
) -> (i32, String, String) {
    let (code, stdout, stderr, stopped) = run_sibling_env(name, args, limit, env);
    let Some(clean) = stopped else {
        return (code, stdout, stderr);
    };
    let msg = format!(
        "{name} did not finish within {} s (4x the per-ffmpeg --timeout plus 60 s) and was {}",
        crate::py::g(limit.unwrap_or(0.0)),
        if clean { "stopped" } else { "killed" }
    );
    let doc = serde_json::json!({"status": "failed", "exit_code": 124,
        "error": {"kind": "timeout", "message": msg, "code": "TIMEOUT", "retryable": false},
        "commands": []});
    (
        124,
        crate::compact(&doc),
        format!("{stderr}\nerror: {msg}\n"),
    )
}

/// The sibling tool `name` run to its end, or None when it was stopped at `limit` seconds.
pub fn run_sibling(
    name: &str,
    args: &[String],
    limit: Option<f64>,
) -> Option<(i32, String, String)> {
    let (code, stdout, stderr, stopped) = run_sibling_env(name, args, limit, &[]);
    stopped.is_none().then_some((code, stdout, stderr))
}

fn run_sibling_env(
    name: &str,
    args: &[String],
    limit: Option<f64>,
    env: &[(&str, String)],
) -> (i32, String, String, Option<bool>) {
    let mut cmd = sibling_tool(name);
    cmd.extend(args.iter().cloned());
    let (out, stopped) = capture_child(&cmd, limit, false, env, true, None);
    (out.code as i32, out.stdout, out.stderr, stopped)
}

/// The files a command reads, those a list of parts to join names among them.
fn all_read(cmd: &[String]) -> Option<Vec<(String, bool)>> {
    let mut read = vec![];
    for i in (0..cmd.len().saturating_sub(1)).filter(|i| cmd[*i] == "-i") {
        let before = &cmd[i.saturating_sub(6)..i];
        let joins = before.windows(2).any(|w| w[0] == "-f" && w[1] == "concat");
        if !joins {
            read.push((cmd[i + 1].clone(), false));
            continue;
        }
        let list = std::fs::read_to_string(&cmd[i + 1]).ok()?;
        for name in list.lines().filter_map(|l| l.trim().strip_prefix("file ")) {
            let name = name.trim();
            let quoted = name.strip_prefix('\'').and_then(|n| n.strip_suffix('\''));
            let name = quoted.map_or(name.to_string(), |n| n.replace("'\\''", "'"));
            read.push((crate::os::path_join(&dirname(&cmd[i + 1]), &name), true));
        }
    }
    Some(read)
}

/// Whether a command copies WMA sound and nothing else, which `.wma` holds as it was.
fn copies_wma_only(cmd: &[String]) -> bool {
    const FILTERS: [&str; 7] = [
        "-filter_complex",
        "-lavfi",
        "-filter_complex_script",
        "-af",
        "-filter:a",
        "-vf",
        "-filter:v",
    ];
    const WMA: [&str; 5] = ["wmav1", "wmav2", "wmapro", "wmalossless", "wmavoice"];
    let of_sound = |w: &&[String]| codec_option(&w[0]).is_some_and(|s| s != "v");
    let codecs: Vec<&[String]> = cmd.windows(2).filter(of_sound).collect();
    if cmd.iter().any(|t| FILTERS.contains(&t.as_str()))
        || codecs.is_empty()
        || codecs.iter().any(|w| w[1] != "copy")
    {
        return false;
    }
    let Some(read) = all_read(cmd).filter(|r| !r.is_empty()) else {
        return false;
    };
    let no_picture = cmd.iter().any(|t| t == "-vn");
    let dry = st().dry_run;
    read.iter().all(|(path, part)| {
        if !std::path::Path::new(path).is_file() {
            // a part of a join that a dry run did not write: its own command was let through
            return dry && *part && ext_of(path).eq_ignore_ascii_case(".wma");
        }
        let (code, out, _) = crate::probe::probe_read(path);
        let told: Value = match code {
            0 => serde_json::from_str(&out).unwrap_or_default(),
            _ => Value::Null,
        };
        let streams = told["streams"].as_array().cloned().unwrap_or_default();
        let (sound, other): (Vec<_>, Vec<_>) =
            streams.iter().partition(|s| s["codec_type"] == "audio");
        let wma = |s: &&Value| WMA.contains(&s["codec_name"].as_str().unwrap_or(""));
        !sound.is_empty()
            && sound.iter().all(wma)
            && (no_picture || !other.iter().any(|s| s["codec_type"] == "video"))
    })
}

/// refuse_unwritten_output(output): an output named with an audio extension this skill reads but
/// does not write (.wma) is refused before ffmpeg runs (the encode case).
pub fn refuse_unwritten_output(output: &str) {
    let low = ext_of(output).to_lowercase();
    if low != ".wma" {
        return;
    }
    let written = audio_codecs_list();
    refuse(
        "input",
        "output_extension_unsupported",
        format!(
            "output {}: this skill writes no {low} file except a stream copy of WMA sound, and this run would encode into it",
            repr(output)
        ),
        Some(format!(
            "name -o with an extension it writes: {} for sound, or a video container",
            written.join(", ")
        )),
        json!({"output": output, "extension": low, "written": written}),
    );
}

/// refuse_output_is_input(output, *inputs, why): the run() guard for a tool whose last command
/// does not name the user's input.
pub fn refuse_output_is_input(output: &str, inputs: &[String], why: &str) {
    let real = realpath(output);
    for inp in inputs {
        if same_file(inp, output) {
            refuse(
                "input",
                "output_is_input",
                format!(
                    "refusing to run: output {} is the same file as input {} ({why}) -- choose a different --output/-o path",
                    repr(output),
                    repr(inp)
                ),
                None,
                json!({"output": output, "input": inp, "resolved": real}),
            );
        }
    }
}

/// absent_word(path): "permission denied" or "not found".
pub fn absent_word(path: &str) -> &'static str {
    let denied = match std::fs::metadata(path) {
        Err(e) => e.kind() == std::io::ErrorKind::PermissionDenied,
        Ok(m) => !m.is_dir() && !readable(path),
    };
    if denied {
        "permission denied"
    } else {
        "not found"
    }
}

/// subtitle_container_holds(codec, out_ext): whether a subtitle stream can go into the container.
pub fn subtitle_container_holds(codec: &str, out_ext: &str) -> bool {
    let e = out_ext.trim_start_matches('.').to_lowercase();
    if ["mp4", "m4v", "mov"].contains(&e.as_str()) {
        return TEXT_SUBTITLES.contains(&codec) || codec == "dvd_subtitle";
    }
    if e == "webm" {
        return TEXT_SUBTITLES.contains(&codec);
    }
    true
}

/// probe.still_loop_args(path, seconds): a still shown for `seconds`.
pub fn still_loop_args(path: &str, seconds: f64) -> Vec<String> {
    let mut a = vec!["-loop".to_string(), "1".to_string()];
    a.extend(still_input_args(path));
    a.extend(["-t".to_string(), format!("{:.3}", seconds.max(0.001))]);
    a
}

/// runner.default_selection_maps(meta, dst): no -map for a file with one picture and one sound;
/// with several, the picture and sound probe() describes plus the first subtitle stream `dst`'s
/// container holds (with its own -c:s).
pub fn default_selection_maps(meta: &Value, dst: &str) -> Vec<String> {
    let counts = &meta["stream_counts"];
    let several =
        counts["video"].as_i64().unwrap_or(0) > 1 || counts["audio"].as_i64().unwrap_or(0) > 1;
    if !several {
        return vec![];
    }
    let mut maps = probed_maps(meta);
    let subs = crate::probe::subtitles(meta);
    let codec = subs
        .first()
        .and_then(|s| s["codec"].as_str())
        .unwrap_or("")
        .to_string();
    let ext = ext_of(dst);
    if !subs.is_empty() && subtitle_container_holds(&codec, &ext) {
        maps.extend([
            "-map".into(),
            "0:s:0".into(),
            "-c:s".into(),
            subtitle_codec_for(&codec, &ext).into(),
        ]);
    }
    maps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_stopped_between_two_passes_gives_the_old_file_back() {
        let dir = tempfile_dir();
        let path = dir.join("out.mp4").to_string_lossy().into_owned();
        crate::files::own(&path, "old").unwrap();
        keep_old(&path);
        // a file of its own, as each pass is: the old one has a second name
        let pass = format!("{path}.pass");
        crate::files::own(&pass, "the first pass").unwrap();
        crate::files::put(&pass, &path).unwrap();
        remember(&path);
        make_again(&path);
        undo();
        // what ends the run asks for the same again
        drop_earlier_pass();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "old");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn tempfile_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("ffskill-two-passes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
