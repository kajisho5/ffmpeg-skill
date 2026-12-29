//! The planner inside the review page: the same code the program plans with, built for a browser, so
//! a page sent to somebody else cuts and frames exactly as the program will. The page writes a
//! question into `buffer`, calls `open` once and `plan` for every press, and reads the answer.

use editing::edit::Edit;
use editing::facts::{Clip, Heard, Seen};
use editing::style::{Measure, Style};
use editing::{page, plan as planner};
use serde_json::{Value, json};
use std::sync::{Mutex, MutexGuard};

#[link(wasm_import_module = "page")]
unsafe extern "C" {
    /// How wide the browser draws `bytes` of text at `text`, `size` pixels high.
    fn width(text: *const u8, bytes: usize, size: f32) -> f32;
}

/// The browser's own letters.
struct Browser;

impl Measure for Browser {
    fn width(&mut self, text: &str, style: &Style) -> f32 {
        // SAFETY: the page reads `bytes` bytes at `text` before it returns and keeps nothing.
        unsafe { width(text.as_ptr(), text.len(), style.size) }
    }
}

static SOURCE: Mutex<Option<(Clip, Heard, Seen)>> = Mutex::new(None);
/// The question the page wrote, then the answer it reads.
static TEXT: Mutex<Vec<u8>> = Mutex::new(vec![]);

fn held<T>(m: &'static Mutex<T>) -> MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn asked() -> Result<Value, String> {
    serde_json::from_slice(&held(&TEXT)).map_err(|e| e.to_string())
}

/// Where the page writes a question of so many bytes.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn buffer(bytes: usize) -> *mut u8 {
    let mut t = held(&TEXT);
    t.clear();
    t.resize(bytes, 0);
    t.as_mut_ptr()
}

/// How many bytes the answer has.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn answered() -> usize {
    held(&TEXT).len()
}

/// Take in what is known of a source. 1 when it was understood.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn open() -> u32 {
    let source = asked().ok().and_then(|v| page::read(&v));
    let known = source.is_some();
    *held(&SOURCE) = source;
    known as u32
}

/// The plan of the edit in the buffer, as the program would answer it.
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn plan() -> *const u8 {
    let answer = || -> Result<Value, String> {
        let e = Edit::from_json(&asked()?)?;
        let source = held(&SOURCE);
        let (clip, h, seen) = source.as_ref().ok_or("the source is not known")?;
        e.check(h.sentences.len())?;
        let p = planner::plan(clip, h, seen, &e, &mut Browser)?;
        Ok(page::drawn(&p, &e))
    };
    let answer = answer().unwrap_or_else(|e| json!({"error": e}));
    let mut t = held(&TEXT);
    *t = answer.to_string().into_bytes();
    t.as_ptr()
}
