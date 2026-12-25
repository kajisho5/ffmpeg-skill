//! SIGINT and SIGTERM (ffmpeg-skill's runner.install_signal_handlers()): the running child is
//! stopped, its partial output removed, and the run ends with a failure document (kind interrupted,
//! exit 130 or 143). The handler only notes the signal; the loop that waits for a child acts on it.
//! batch reports a table of its items instead (`report_instead`). Windows delivers Ctrl-C alone, and
//! a program it stops runs no handler: a child is ended there with all it started.

use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
#[cfg(unix)]
use std::time::{Duration, Instant};

static SIGNAL: AtomicI32 = AtomicI32::new(0);
static REPORTS: AtomicBool = AtomicBool::new(false);

pub const SIGINT: i32 = 2;
pub const SIGTERM: i32 = 15;
/// How long a sibling tool gets to stop its own ffmpeg and clean up (runner.STOP_GRACE).
#[cfg(unix)]
const STOP_GRACE: f64 = 15.0;

unsafe extern "C" {
    fn signal(signum: i32, handler: usize) -> usize;
}

#[cfg(unix)]
unsafe extern "C" {
    fn kill(pid: i32, signum: i32) -> i32;
}

extern "C" fn on_signal(signum: i32) {
    // the first one counts: a second while the stop runs changes nothing
    let _ = SIGNAL.compare_exchange(0, signum, Ordering::SeqCst, Ordering::SeqCst);
    if crate::os::WINDOWS {
        install(); // its runtime forgets a handler when it calls it
    }
}

pub fn install() {
    let handler = on_signal as extern "C" fn(i32) as usize;
    // SAFETY: the handler stores an atomic and, on Windows, sets itself again
    unsafe {
        signal(SIGINT, handler);
        signal(SIGTERM, handler);
    }
}

/// The signal that arrived, 0 for none.
pub fn pending() -> i32 {
    SIGNAL.load(Ordering::SeqCst)
}

/// Forget a signal this tool acted on without ending (batch --watch, stopped between two passes).
pub fn clear() {
    SIGNAL.store(0, Ordering::SeqCst);
}

/// This tool reports what it finished itself: a stopped child is handed back as it ended.
pub fn report_instead() {
    REPORTS.store(true, Ordering::SeqCst);
}

pub fn reports() -> bool {
    REPORTS.load(Ordering::SeqCst)
}

/// Not known to have ended (the reference's _pid_dead(), turned round).
#[cfg(unix)]
pub fn alive(pid: i32) -> bool {
    // ESRCH (3): no such process; EPERM is someone else's running one
    // SAFETY: signal 0 asks and sends nothing
    unsafe { kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() != Some(3) }
}

/// A process that has ended still opens while someone holds a handle to it, so its exit code is
/// read too; anything the system does not say means it runs.
#[cfg(windows)]
pub fn alive(pid: i32) -> bool {
    use std::ffi::c_void;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn GetExitCodeProcess(process: *mut c_void, code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    const ERROR_INVALID_PARAMETER: i32 = 87; // no process has this number
    // SAFETY: the handle is used between the open and the close, `code` is writable
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32);
        if process.is_null() {
            return std::io::Error::last_os_error().raw_os_error() != Some(ERROR_INVALID_PARAMETER);
        }
        let mut code = 0;
        let read = GetExitCodeProcess(process, &mut code);
        CloseHandle(process);
        read == 0 || code == STILL_ACTIVE
    }
}

/// Where this program is killed outright, a child would go on for nobody. Linux ends it as well: ffmpeg at once,
/// one of our own tools so that it can clean up. Elsewhere it works on to its end, under a hidden name.
pub fn ends_with_us(program: &mut std::process::Command, sibling: bool) {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        unsafe extern "C" {
            fn prctl(option: i32, ...) -> i32;
        }
        const PR_SET_PDEATHSIG: i32 = 1;
        const SIGKILL: i32 = 9;
        let signum = if sibling { SIGTERM } else { SIGKILL } as std::ffi::c_ulong;
        // SAFETY: prctl is one system call, which is allowed between fork and exec
        unsafe {
            program.pre_exec(move || {
                prctl(PR_SET_PDEATHSIG, signum);
                Ok(())
            });
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (program, sibling);
}

/// SIGTERM, then SIGKILL when it has not ended in time; true when it ended on the SIGTERM.
#[cfg(unix)]
pub fn stop_child(child: &mut Child, sibling: bool) -> bool {
    let grace = if sibling { STOP_GRACE } else { 5.0 };
    // SAFETY: the child has not been waited for, so its number is still its own
    unsafe { kill(child.id() as i32, SIGTERM) };
    let t0 = Instant::now();
    while t0.elapsed().as_secs_f64() < grace {
        if !matches!(child.try_wait(), Ok(None)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

/// The child and what it started, ended at once: no handler runs, so never "stopped".
#[cfg(windows)]
pub fn stop_child(child: &mut Child, _sibling: bool) -> bool {
    crate::os::kill(child);
    let _ = child.wait();
    false
}
