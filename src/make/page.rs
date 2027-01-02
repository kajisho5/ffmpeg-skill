//! The review page: a clip edited by its words, in a browser, on this machine. `ffmpeg-skill review`
//! serves it live: every press asks for a plan and shows it at once over the source, and "Make it"
//! runs the job. `--page` writes the same page as one file; there it hands over the command instead.

use super::cache::{Cache, short as few};
use super::captions;
use super::checks::Condition;
use super::facts::{self, Ask};
use super::listen;
use super::server::{Answer, Asked, Server};
use super::sound;
use super::source::Source;
use super::terms::Glossary;
use editing::edit::Edit;
use editing::facts::{Heard, Seen};
use editing::plan::{self, Plan};
use ffskill::args::{Opt, Ty, Val, apply_common, common_of, opt, parse};
use ffskill::base64;
use ffskill::signals;
use ffskill::state::{die, die_hint, st};
use senses::letters::Letters;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const PAGE: &str = include_str!("page.html");

pub(super) fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A saved fix is anchored to the word clock. Reuse the transcript inputs
/// when copying the command. The dictionary is unnecessary for replay.
pub(super) fn replay(ask: &Ask, folder: Option<&Path>) -> Vec<String> {
    let mut args = vec![];
    for (flag, v) in [
        ("--captions", &ask.file),
        ("--language", &ask.language),
        ("--model", &ask.model),
    ] {
        if let Some(v) = v {
            args.push(flag.to_owned());
            let model = flag == "--model";
            if let Some(dir) = folder
                && (flag == "--captions"
                    || model
                        && (Path::new(v).is_dir() || Path::new(v).components().count() > 1)
                        && listen::installed_model(v).is_none())
            {
                args.push(seen_from(dir, v, model));
            } else {
                args.push(v.clone());
            }
        }
    }
    args
}

/// What the page has to know about the source.
fn about(src: &Source, h: Option<&Heard>, seen: &Seen, levels: &[u8]) -> Value {
    let name = Path::new(&src.path)
        .file_name()
        .map_or(src.path.clone(), |n| n.to_string_lossy().into());
    let mut v = editing::page::about(src, h, seen);
    v["name"] = json!(name);
    v["path"] = json!(src.path);
    v["sound"] = json!(src.sound);
    v["levels"] = json!(levels);
    v
}

/// The same for a source nobody listens to here.
fn heard_levels(src: &Source) -> Vec<u8> {
    match src.sound {
        true => levels(&sound::for_the_ear(src, None)),
        false => vec![],
    }
}

/// How loud each 1/20 s is, 0 to 99, for the timeline.
fn levels(pcm: &[f32]) -> Vec<u8> {
    pcm.chunks(800)
        .map(|c| {
            let top = c.iter().fold(0f32, |m, v| m.max(v.abs())).max(1e-5);
            // 60 dB of it
            ((20.0 * top.log10() + 60.0) / 60.0 * 99.0).clamp(0.0, 99.0) as u8
        })
        .collect()
}

/// JSON inside a script element: nothing in it may end the element.
pub(super) fn inline(v: &Value) -> String {
    v.to_string()
        .replace("</", "<\\/")
        .replace("<!--", "<\\!--")
        .replace(['\u{2028}', '\u{2029}'], " ")
}

/// The page with what it is to show put in. `film`: a small copy of the source, as base64.
fn html(data: &Value, film: &str) -> String {
    PAGE.replacen("/*DATA*/null", &inline(data), 1)
        .replacen("/*FILM*/", film, 1)
}

fn packed(bytes: &[u8]) -> String {
    base64(&miniz_oxide::deflate::compress_to_vec(bytes, 8))
}

/// The planner for the page's browser; empty when this copy of the program was built without it.
static PLANNER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/in-page.wasm"));

pub struct Facts<'a> {
    pub src: &'a Source,
    pub h: &'a Heard,
    pub ask: &'a Ask,
    pub suggestions: Option<&'a [Value]>,
    pub seen: &'a Seen,
    pub e: &'a Edit,
    pub plan: &'a Plan,
}

/// `path` as a link from a page in `folder`.
fn link(path: &str, folder: &Path) -> String {
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| PathBuf::from(path));
    let home = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let slashes = |p: &Path| p.to_string_lossy().replace('\\', "/");
    let (text, start) = match full.strip_prefix(&home) {
        Ok(near) => (slashes(near), ""),
        Err(_) => (
            slashes(&full).trim_start_matches('/').to_string(),
            "file:///",
        ),
    };
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.~/:".contains(&b);
    let coded: String = text
        .bytes()
        .map(|b| {
            if plain(b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    format!("{start}{coded}")
}

/// The longest source whose copy goes into the page, and the most bytes that copy may have.
const FILM_SECONDS: f64 = 300.0;
const FILM_BYTES: f64 = 10e6;

/// Every path in the replay command is relative to the page directory.
/// Never expose the original location of a file outside that directory.
fn seen_from(folder: &Path, path: &str, model: bool) -> String {
    // Check the target for containment, but keep the typed filename. A link to
    // draft.srt may have its own .words.json, distinct from the target's.
    let path = Path::new(path);
    if let Ok(home) = std::fs::canonicalize(folder)
        && std::fs::canonicalize(path).is_ok_and(|p| p.starts_with(home))
        && let Ok(base) = std::path::absolute(folder)
        && let Ok(typed) = std::path::absolute(path)
        && let Ok(near) = typed.strip_prefix(base)
        && near
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        if near.as_os_str().is_empty() {
            return ".".into();
        }
        // Keep a directory distinct from an installed model of the same name.
        if model || near.to_string_lossy().starts_with('-') {
            return Path::new(".").join(near).to_string_lossy().into_owned();
        }
        return near.to_string_lossy().into_owned();
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    format!("<PATH_TO:{name}>")
}

/// A small copy of the full source for the editor, including material outside the cut.
fn film(src: &Source) -> Result<String, &'static str> {
    if src.seconds > FILM_SECONDS {
        return Err("source_too_long");
    }
    let work = ffskill::runner::make_temp_dir("page-");
    let out = format!("{work}/film.mp4");
    let sound = 64e3;
    let picture = (FILM_BYTES * 8.0 / src.seconds - sound).min(900e3) as u64;
    let args = [
        "-v",
        "error",
        "-nostdin",
        "-y",
        "-i",
        &src.path,
        "-map",
        "0:V:0",
        "-map",
        "0:a:0?",
        "-vf",
        "scale=w='if(gt(iw,ih),-2,min(iw,480))':h='if(gt(iw,ih),min(ih,480),-2)':flags=fast_bilinear,format=yuv420p",
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-g",
        "24",
        // as good as it has to be to look at, and never more than fits
        "-crf",
        "27",
        "-maxrate",
        &picture.to_string(),
        "-bufsize",
        &(picture * 2).to_string(),
        "-c:a",
        "aac",
        "-b:a",
        "64k",
        "-ac",
        "1",
        "-movflags",
        "+faststart",
        &out,
    ];
    let ran = ffskill::runner::ffmpeg_command(&args, None).output();
    let text = match ran {
        Ok(o) if o.status.success() => std::fs::read(&out)
            .ok()
            .filter(|b| !b.is_empty())
            .map(|b| base64(&b))
            .ok_or("preview_unreadable"),
        _ => Err("preview_encode_failed"),
    };
    ffskill::runner::remove_temp_dir(&work);
    text
}

/// The source preview may be embedded. The finished export is always a separate file.
pub fn write(f: &Facts, output: &str, conditions: &[Condition], name: &str) -> Value {
    let folder = Path::new(name)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or(PathBuf::from("."), Path::to_path_buf);
    let preview = film(f.src);
    let reason = preview.as_ref().err().copied();
    let film = preview.unwrap_or_default();
    let required = reason.map(|_| link(&f.src.path, &folder));
    let media = json!({
        "embedded":reason.is_none(), "reason":reason, "required_source":required,
        "finished_clip":link(output, &folder), "source_seconds":f.src.seconds,
        "max_source_seconds":FILM_SECONDS, "planner_embedded":!PLANNER.is_empty()
    });
    let mut data = json!({
        "live": false,
        "source": required.as_deref().unwrap_or_default(),
        "made": media["finished_clip"],
        "page_media":media,
        "about": about(f.src, Some(f.h), f.seen, &heard_levels(f.src)),
        "edit": f.e.to_json(),
        "plan": editing::page::drawn(f.plan, f.e),
        "conditions": conditions.iter().map(Condition::to_json).collect::<Vec<_>>(),
    });
    if let Some(items) = f.suggestions {
        data["about"]["suggestions"] = json!(items);
    }
    data["about"]["full_transcript"] =
        json!(f.ask.file.is_none() && f.ask.within.is_empty() && f.h.known);
    data["about"]["replay"] = json!(replay(f.ask, Some(&folder)));
    data["about"]["path"] = json!(seen_from(&folder, &f.src.path, false));
    if !PLANNER.is_empty() {
        data["planner"] = json!(packed(PLANNER));
        data["font"] = json!(packed(senses::letters::OWN_FACE));
    }
    if let Err(e) = ffskill::files::whole_bytes(name, html(&data, &film).as_bytes()) {
        die(format!("could not write {name}: {e}"));
    }
    if let Some(reason) = reason {
        let why = match reason {
            "source_too_long" => "the original is longer than 300 seconds",
            "preview_unreadable" => "the preview could not be read",
            _ => "the preview could not be encoded",
        };
        ffskill::state::note(format!(
            "review page needs the original file ({}): {why}. The HTML alone will not play the source.",
            required.as_deref().unwrap_or_default()
        ));
    }
    media
}

// ---------------------------------------------------------------------------------------------
// live

#[derive(Default)]
struct Job {
    running: bool,
    percent: f64,
    /// The result document of the last run, or what went wrong.
    result: Option<Value>,
    error: Option<String>,
    output: Option<String>,
}

/// A plan the page may ask the letters of.
struct Asking {
    id: u64,
    plan: Plan,
    room: f64,
}

struct Copy {
    /// The file it is of, when that was written, and the kind of copy.
    of: String,
    /// Its own file, or why there is none; None while it is being made.
    file: Option<Result<String, String>>,
}

struct Session {
    src: Source,
    ask: Ask,
    glossary: Option<Glossary>,
    cache: Cache,
    edit: Mutex<Edit>,
    heard: Mutex<Option<Arc<Heard>>>,
    /// The words of a file of captions: they are known before anybody listened for the pauses.
    read: Mutex<Option<Arc<Heard>>>,
    /// While it listens: the part done and the words so far.
    hearing: Mutex<(f64, String)>,
    /// What was seen so far, and up to which second.
    seen: Mutex<(Seen, f64)>,
    levels: Mutex<Vec<u8>>,
    letters: Mutex<Option<Letters>>,
    /// The last few plans, for the letters the page asks for.
    plans: Mutex<Vec<Arc<Asking>>>,
    count: Mutex<u64>,
    job: Mutex<Job>,
    /// Copies of the source and of what was made, for a browser that cannot play those.
    copies: Mutex<Vec<Copy>>,
    work: String,
    made: Mutex<Vec<String>>,
    /// Where this page has saved its edit.
    saved: Mutex<Option<String>>,
    /// Since when no page is open: a closed tab says so, and one that is only loaded again is back at once.
    alone: Mutex<Option<Instant>>,
}

/// A small copy of `of` for a browser that cannot play it as it is.
pub(super) fn playable(of: &str, kind: &str, out: &str) -> Result<(), String> {
    let film: &[&str] = if kind == "webm" {
        &[
            "-c:v",
            "libvpx",
            "-deadline",
            "realtime",
            "-cpu-used",
            "8",
            "-b:v",
            "3M",
            "-c:a",
            "libopus",
            "-ac",
            "2",
        ]
    } else {
        &[
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "24",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-ac",
            "2",
            "-movflags",
            "+faststart",
        ]
    };
    let small = "scale=w='min(iw,960)':h=-2:flags=fast_bilinear,format=yuv420p";
    let args = [
        "-v", "error", "-nostdin", "-y", "-i", of, "-map", "0:V:0", "-map", "0:a:0?", "-vf", small,
        "-g", "24",
    ];
    let args = [&args[..], film, &[out]].concat();
    match ffskill::runner::ffmpeg_command(&args, None).output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// The letters of a plan: `PAGE/UNIT.png`, or `title.png`.
pub(super) fn letters_png(
    plan: &Plan,
    room: f64,
    which: &str,
    letters: &mut Letters,
) -> Option<Vec<u8>> {
    let picture = match which.trim_end_matches(".png").split_once('/') {
        None => captions::title_picture(
            plan.title.as_ref().filter(|_| which.starts_with("title"))?,
            letters,
        ),
        Some((page, unit)) => {
            let page = plan.pages.get(page.parse::<usize>().ok()?)?;
            let set = captions::set(page, &plan.frame, &plan.look, room, letters);
            captions::picture(&set, &plan.look, unit.parse().ok(), letters)
        }
    };
    picture.encode_png().ok()
}

impl Session {
    /// Listen and look, the ears first: the words are what the page is made of.
    fn find_out(&self) {
        std::thread::scope(|s| {
            sound::share(&self.src);
            if self.src.sound {
                s.spawn(|| *held(&self.levels) = levels(&sound::pcm(&self.src, None)));
            }
            // with the words known the pauses are what is waited for: whoever looks for faces lets them go first
            let (done, listened) = std::sync::mpsc::channel::<()>();
            s.spawn(move || {
                let _done = done;
                if let Some(f) = &self.ask.file {
                    let said = listen::from_file(f, self.ask.language.as_deref().unwrap_or(""));
                    let mut h = Heard::new(said.words, vec![], said.language, said.from, true);
                    h.cue_starts = said.cue_starts;
                    *held(&self.read) = Some(Arc::new(h));
                }
                let h = facts::heard(&self.src, &self.ask, &self.cache, |to, words| {
                    let language = editing::breaks::script_of(words.last().map_or("", |w| &w.text));
                    *held(&self.hearing) = (
                        to / self.src.seconds.max(0.1),
                        editing::sentences::text(words, language),
                    );
                });
                *held(&self.letters) = Some(Letters::new(&h.language, &[]));
                *held(&self.heard) = Some(Arc::new(h));
            });
            s.spawn(move || {
                if self.ask.file.is_some() {
                    let _ = listened.recv();
                }
                if self.src.seconds <= 180.0 {
                    let all = facts::seen(&self.src, &[], &self.cache);
                    *held(&self.seen) = (all, self.src.seconds);
                    return;
                }
                let mut from = 0.0;
                while from < self.src.seconds {
                    let to = (from + 60.0).min(self.src.seconds);
                    let part = facts::seen(&self.src, &[(from, to)], &self.cache);
                    let mut all = held(&self.seen);
                    all.0.looks.extend(part.looks);
                    all.0.cuts.extend(part.cuts);
                    all.1 = to;
                    from = to;
                }
            });
        });
        sound::forget();
    }

    fn state(&self) -> Value {
        let h = held(&self.heard).clone();
        let read = held(&self.read).clone().filter(|_| h.is_none());
        let seen = held(&self.seen);
        let known = h.as_deref().or(read.as_deref());
        let mut about = about(&self.src, known, &seen.0, &held(&self.levels));
        if let (Some(h), Some(glossary)) = (known, &self.glossary) {
            about["suggestions"] = json!(glossary.check(h));
        }
        about["full_transcript"] = json!(self.ask.file.is_none() && known.is_some_and(|h| h.known));
        about["replay"] = json!(replay(&self.ask, None));
        if read.is_some() {
            about["early"] = json!(true);
        }
        about["looked"] = few(seen.1);
        if h.is_none() {
            let (part, text) = &*held(&self.hearing);
            about["hearing"] = json!([few(*part), text]);
        }
        about["ready"] = json!(
            h.is_some()
                && seen.1 >= self.src.seconds
                && (!self.src.sound || !held(&self.levels).is_empty())
        );
        if h.as_ref().is_some_and(|h| !h.known) && self.src.sound {
            about["setup"] = json!("ffmpeg-skill setup speech");
        }
        json!({
            "live": true,
            "source": "source",
            "about": about,
            "edit": held(&self.edit).to_json(),
        })
    }

    fn plan(&self, body: &[u8]) -> Result<Value, String> {
        let v: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
        let e = Edit::from_json(&v)?;
        let h = held(&self.heard).clone().ok_or("still listening")?;
        e.check(h.sentences.len())?;
        let seen = held(&self.seen).0.clone();
        let mut letters = held(&self.letters);
        let letters = letters.as_mut().ok_or("still listening")?;
        let p = plan::plan(&self.src, &h, &seen, &e, letters)?;
        let mut answer = editing::page::drawn(&p, &e);
        let id = {
            let mut n = held(&self.count);
            *n += 1;
            *n
        };
        answer["id"] = json!(id);
        let mut plans = held(&self.plans);
        let room = plan::room(&e.safe());
        plans.push(Arc::new(Asking { id, plan: p, room }));
        if plans.len() > 6 {
            plans.remove(0);
        }
        self.cache.put("edit", &Value::Null, &e.to_json());
        *held(&self.edit) = e;
        Ok(answer)
    }

    /// `/letters/PLAN/PAGE/UNIT.png` and `/letters/PLAN/title.png`.
    fn letters(&self, path: &str) -> Option<Vec<u8>> {
        let (id, which) = path.split_once('/')?;
        let id: u64 = id.parse().ok()?;
        let p = Arc::clone(held(&self.plans).iter().find(|p| p.id == id)?);
        letters_png(&p.plan, p.room, which, held(&self.letters).as_mut()?)
    }

    /// Where the next clip goes: the usual name, or a numbered one where that is somebody else's.
    fn next_output(&self, e: &Edit) -> String {
        let plain = super::output_for(&self.src.path, e);
        let ours = held(&self.made);
        // the picture of it is written beside it
        let sheet = |p: &str| format!("{}.png", ffskill::captions::splitext_root(p));
        let free = |p: &str| {
            ours.iter().any(|m| m == p) || !(Path::new(p).exists() || Path::new(&sheet(p)).exists())
        };
        let stem = ffskill::captions::splitext_root(&plain);
        std::iter::once(plain)
            .chain((2..).map(|n| format!("{stem}-{n}.mp4")))
            .find(|p| free(p))
            .unwrap_or_default()
    }

    /// Start the job as its own program, so nothing that goes wrong in it takes the page down.
    fn make(self: &Arc<Self>, body: &[u8]) -> Result<Value, String> {
        use std::io::Read;
        use std::process::{Command, Stdio};
        let v: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
        let e = Edit::from_json(&v)?;
        if std::mem::replace(&mut held(&self.job).running, true) {
            return Err("a clip is being made already".into());
        }
        let output = self.next_output(&e);
        let start = || -> Result<std::process::Child, String> {
            let file = format!("{}/edit.json", self.work);
            ffskill::files::own(&file, e.to_json().to_string()).map_err(|e| e.to_string())?;
            let me = ffskill::os::own_program();
            let mut c = Command::new(me);
            c.args([
                "make",
                "short",
                &self.src.path,
                "--edit",
                &file,
                "-o",
                &output,
                "--json",
                "--details",
                "--progress",
                "--overwrite",
            ]);
            c.args(replay(&self.ask, None));
            c.stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| e.to_string())
        };
        let mut child = match start() {
            Ok(c) => c,
            Err(e) => {
                held(&self.job).running = false;
                return Err(e);
            }
        };
        *held(&self.job) = Job {
            running: true,
            output: Some(output.clone()),
            ..Job::default()
        };
        let me = Arc::clone(self);
        std::thread::spawn(move || {
            let (mut out, mut err) = (child.stdout.take(), child.stderr.take());
            let reader = std::thread::spawn(move || {
                let mut t = String::new();
                if let Some(o) = &mut out {
                    let _ = o.read_to_string(&mut t);
                }
                t
            });
            // `\r  42.0%  ...`: the last number before a % sign is how far it is
            let (mut said, mut block) = (vec![], [0u8; 512]);
            if let Some(e) = &mut err {
                while let Ok(n @ 1..) = e.read(&mut block) {
                    said.extend_from_slice(&block[..n]);
                    let text = String::from_utf8_lossy(&said[said.len().saturating_sub(200)..])
                        .into_owned();
                    let percent = text
                        .rsplit('%')
                        .nth(1)
                        .and_then(|t| t.split_whitespace().last()?.parse().ok());
                    if let Some(p) = percent {
                        held(&me.job).percent = p;
                    }
                }
            }
            let ok = child.wait().is_ok_and(|s| s.success());
            let doc: Option<Value> = serde_json::from_str(&reader.join().unwrap_or_default()).ok();
            let mut job = held(&me.job);
            job.running = false;
            job.percent = 100.0;
            match doc {
                Some(d) if ok => {
                    held(&me.made).push(output);
                    job.result = Some(d);
                }
                Some(d) => {
                    job.error = Some(
                        d["error"]["message"]
                            .as_str()
                            .or(d["why"].as_str())
                            .unwrap_or("it did not work")
                            .into(),
                    )
                }
                None => {
                    job.error = Some(
                        String::from_utf8_lossy(&said)
                            .lines()
                            .last()
                            .unwrap_or("it did not work")
                            .into(),
                    )
                }
            }
        });
        Ok(json!({"started": true}))
    }

    fn job(&self) -> Value {
        let j = held(&self.job);
        json!({
            "running": j.running,
            "percent": j.percent,
            "output": j.output,
            "result": j.result,
            "error": j.error,
        })
    }

    /// A small copy of the source (or of the last clip made) that the asking browser plays. The first
    /// question starts it, later ones find it done.
    fn copy(self: &Arc<Self>, body: &[u8]) -> Result<Value, String> {
        let v: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
        let kind = if v["kind"] == "webm" { "webm" } else { "mp4" };
        let of = match v["what"].as_str() {
            Some("made") => held(&self.made)
                .last()
                .cloned()
                .ok_or("nothing was made yet")?,
            _ => self.src.path.clone(),
        };
        let written = std::fs::metadata(&of)
            .and_then(|m| m.modified())
            .map_err(|e| e.to_string())?;
        let name = format!("{of}|{written:?}|{kind}");
        let mut copies = held(&self.copies);
        if let Some(i) = copies.iter().position(|c| c.of == name) {
            return match &copies[i].file {
                None => Ok(json!({})),
                Some(Ok(_)) => Ok(json!({"url": format!("copy/{i}")})),
                Some(Err(e)) => Err(e.clone()),
            };
        }
        let i = copies.len();
        copies.push(Copy {
            of: name,
            file: None,
        });
        drop(copies);
        let me = Arc::clone(self);
        std::thread::spawn(move || {
            let out = format!("{}/copy{i}.{kind}", me.work);
            let made = playable(&of, kind, &out).map(|()| out);
            held(&me.copies)[i].file = Some(made);
        });
        Ok(json!({}))
    }

    /// The page is closed for good: say what came of it, and end.
    fn end(&self) -> ! {
        // a clip on its way is finished first; Ctrl-C reaches the job as well, and it stops
        while held(&self.job).running {
            std::thread::sleep(Duration::from_millis(100));
        }
        let made = held(&self.made).last().cloned();
        let edit = held(&self.edit).to_json();
        let as_json = st().json;
        match (as_json, &made) {
            (true, _) => println!(
                "{}",
                json!({"status": "completed", "output": made, "edit": edit})
            ),
            (_, Some(m)) => println!("{m}"),
            _ => {
                eprintln!("nothing was made");
                if edit.as_object().is_some_and(|e| !e.is_empty()) {
                    let q = ffskill::py::shell_quote;
                    let (file, edit) = (q(&self.src.path), q(&edit.to_string()));
                    let options = replay(&self.ask, None)
                        .iter()
                        .map(|arg| format!(" {}", q(arg)))
                        .collect::<String>();
                    eprintln!(
                        "what was changed: ffmpeg-skill make short {file}{options} --edit {edit}"
                    );
                }
            }
        }
        ffskill::state::remove_temp_dirs();
        std::process::exit(0);
    }

    fn save(&self, body: &[u8]) -> Result<Value, String> {
        let v: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
        let e = Edit::from_json(&v)?;
        let stem = ffskill::captions::splitext_root(&self.src.path);
        let mut saved = held(&self.saved);
        // one that was there before is somebody's edit, too
        let name = saved.clone().unwrap_or_else(|| {
            std::iter::once(format!("{stem}.edit.json"))
                .chain((2..).map(|n| format!("{stem}.edit-{n}.json")))
                .find(|p| !Path::new(p).exists())
                .unwrap_or_default()
        });
        let text = serde_json::to_string_pretty(&e.to_json()).map_err(|e| e.to_string())?;
        ffskill::files::whole_bytes(&name, (text + "\n").as_bytes()).map_err(|e| e.to_string())?;
        *saved = Some(name.clone());
        Ok(json!({"saved": name}))
    }

    fn answer(self: &Arc<Self>, asked: &Asked) -> Answer {
        let or_error = |r: Result<Value, String>| {
            Answer::Json(r.unwrap_or_else(|e| json!({"error": e})).to_string())
        };
        let made = || held(&self.made).last().cloned();
        *held(&self.alone) = (asked.path == "/bye").then(Instant::now);
        match (asked.method.as_str(), asked.path.as_str()) {
            ("GET", "/") => Answer::Page(html(&json!({"live": true}), "")),
            ("GET", "/state") => Answer::Json(self.state().to_string()),
            ("GET" | "HEAD", "/source") => Answer::File(self.src.path.clone()),
            ("GET" | "HEAD", p) if p.starts_with("/copy/") => {
                let i: usize = p[6..].parse().unwrap_or(usize::MAX);
                let file = held(&self.copies).get(i).and_then(|c| c.file.clone());
                match file {
                    Some(Ok(f)) => Answer::File(f),
                    _ => Answer::Missing("no such copy".into()),
                }
            }
            ("GET" | "HEAD", "/made") => {
                made().map_or(Answer::Missing("nothing was made yet".into()), Answer::File)
            }
            ("GET", "/made.png") => made()
                .map_or(Answer::Missing("nothing was made yet".into()), |m| {
                    Answer::File(format!("{}.png", ffskill::captions::splitext_root(&m)))
                }),
            ("GET", "/job") => Answer::Json(self.job().to_string()),
            ("GET", p) if p.starts_with("/letters/") => self
                .letters(&p[9..])
                .map_or(Answer::Missing("no such letters".into()), Answer::Png),
            ("POST", "/plan") => or_error(self.plan(&asked.body)),
            ("POST", "/make") => or_error(self.make(&asked.body)),
            ("POST", "/save") => or_error(self.save(&asked.body)),
            ("POST", "/copy") => or_error(self.copy(&asked.body)),
            ("POST", "/bye" | "/here") => Answer::Json("{}".into()),
            ("POST", "/done") => {
                let me = Arc::clone(self);
                std::thread::spawn(move || {
                    // the page still gets its answer
                    std::thread::sleep(Duration::from_millis(300));
                    me.end();
                });
                Answer::Json("{}".into())
            }
            _ => Answer::Missing("there is nothing here".into()),
        }
    }
}

const TOOL: &str = "review";

fn options() -> Vec<Opt> {
    let text = |n: &'static str, d: &'static str, help: &'static str| {
        opt(&[n], d, Ty::Str, help, Val::None)
    };
    let mut o = vec![
        text(
            "--edit",
            "edit",
            "an edit to start from, as the page saves it",
        ),
        text(
            "--glossary",
            "glossary",
            "local terms to check after listening: Chinese phrases or HEARD=RIGHT, one per line; suggestions only",
        ),
        text(
            "--captions",
            "captions",
            "a cue file (.srt, .vtt) to use instead of listening",
        ),
        text(
            "--language",
            "language",
            "the language spoken, as a code (en, ja)",
        ),
        text(
            "--model",
            "model",
            "the speech model: base, small, or a folder",
        ),
        opt(
            &["--words"],
            "words",
            Ty::Flag,
            "only list what is said, with the number of every word, for --ask",
            Val::Bool(false),
        ),
        text(
            "--ask",
            "ask",
            "put a question to the person on one screen, and return at once: 2 or 3 openings and words that may go, by their numbers, what you recommend first. JSON, or a file: {\"opening\":[{\"title\":\"...\",\"from\":7,\"why\":\"...\"},{\"from\":1}],\"unsure\":[17]}",
        ),
        opt(
            &["--answer"],
            "answer",
            Ty::Optional("wait"),
            "what they chose, as an edit make short takes. With a value: what they said in the chat, 2 or {\"opening\":2,\"cut\":[17]}",
            Val::None,
        ),
        opt(
            &["--wait"],
            "wait",
            Ty::Float,
            "with --answer: the seconds to wait for it (0 to 3600)",
            Val::Float(45.0),
        ),
        opt(
            &["--port"],
            "port",
            Ty::Int,
            "the port to answer on (0 to 65535; 0 takes a free one)",
            Val::Int(0),
        ),
        opt(
            &["--no-open"],
            "no_open",
            Ty::Flag,
            "only say the address, do not open a browser",
            Val::Bool(false),
        ),
    ];
    o.extend(common_of(&["overwrite", "json", "timeout"], 18));
    o
}

/// Open the address in this machine's browser, where there is one to open.
pub(super) fn show(address: &str) -> Option<std::process::Child> {
    use std::process::{Command, Stdio};
    let mut c = if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.args(["url.dll,FileProtocolHandler", address]);
        c
    } else if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg(address);
        c
    } else {
        if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
            return None;
        }
        let mut c = Command::new("xdg-open");
        c.arg(address);
        c
    };
    c.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}

/// `ffmpeg-skill review FILE`.
pub fn main() {
    let opts = options();
    let mut a = parse(TOOL, &opts);
    apply_common(TOOL, &opts, &mut a);
    let text = |k: &str| a.str(k).filter(|v| !v.is_empty());
    let said = ["words", "ask", "answer", "wait"].map(|k| a.given.contains(&k));
    match said {
        [_, _, true, _] if said[0] || said[1] => {
            die("--answer goes alone: --words, then --ask, then --answer")
        }
        [true, true, ..] => die("--words lists the numbers, --ask uses them: two calls"),
        [_, _, false, true] => die("--wait is for --answer"),
        [_, _, true, _] => super::question::answer(&a, &a.input),
        [false, false, ..] => {}
        [words, ..] => {
            let ask = Ask {
                file: text("captions"),
                language: text("language"),
                model: text("model"),
                within: vec![],
            };
            let base = text("edit").map_or(Edit::default(), |f| super::edit_in(&f));
            let src = Source::open(&a.input);
            if words {
                super::question::words(src, &ask, &base);
            }
            super::question::ask(&a, src, ask, base);
        }
    }
    // a clip this program made opens as the source and the edit it was made from
    let from = Cache::about(&a.input, true).get("made", &Value::Null);
    let (input, mut e) = match from {
        Some(m) if m["source"].as_str().is_some_and(|s| Path::new(s).is_file()) => (
            m["source"].as_str().unwrap_or_default().to_string(),
            Edit::from_json(&m["edit"]).unwrap_or_default(),
        ),
        // otherwise it goes on where it was left
        _ => {
            let left = Cache::about(&a.input, true).get("edit", &Value::Null);
            (
                a.input.clone(),
                left.and_then(|v| Edit::from_json(&v).ok())
                    .unwrap_or_default(),
            )
        }
    };
    if let Some(f) = text("edit") {
        e = super::edit_in(&f);
    }
    let src = Source::open(&input);
    let port = a.int("port").unwrap_or(0).clamp(0, 65535) as u16;
    let server = Server::open(port).unwrap_or_else(|e| {
        die_hint(
            format!("cannot answer on port {port}: {e}"),
            "--port 0 takes a free one",
        )
    });
    let session = Arc::new(Session {
        cache: Cache::about(&src.path, true),
        glossary: Glossary::read(text("glossary")),
        ask: Ask {
            file: text("captions"),
            language: text("language"),
            model: text("model"),
            within: vec![],
        },
        src,
        edit: Mutex::new(e),
        heard: Mutex::new(None),
        read: Mutex::new(None),
        hearing: Mutex::new((0.0, String::new())),
        seen: Mutex::new((Seen::default(), 0.0)),
        levels: Mutex::new(vec![]),
        letters: Mutex::new(None),
        plans: Mutex::new(vec![]),
        count: Mutex::new(0),
        job: Mutex::new(Job::default()),
        copies: Mutex::new(vec![]),
        work: ffskill::runner::make_temp_dir("review-"),
        made: Mutex::new(vec![]),
        saved: Mutex::new(None),
        alone: Mutex::new(None),
    });
    let address = server.address();
    let opened = !a.flag("no_open") && show(&address).is_some();
    if st().json {
        println!(
            "{}",
            json!({"status": "serving", "address": address, "opened": opened})
        );
    } else {
        println!("{address}");
        eprintln!(
            "the review page is {} (only this machine can reach it); closing it ends this",
            if opened {
                "open in your browser"
            } else {
                "at this address"
            }
        );
    }
    let me = Arc::clone(&session);
    std::thread::spawn(move || {
        me.find_out();
        crate::update::rests(); // from here on it waits for somebody, and what it starts holds on for itself
    });
    // Ctrl-C is how somebody who looks at the terminal ends it
    signals::install();
    let me = Arc::clone(&session);
    std::thread::spawn(move || {
        let closed = || held(&me.alone).is_some_and(|t| t.elapsed() > Duration::from_secs(4));
        while signals::pending() == 0 && !closed() {
            std::thread::sleep(Duration::from_millis(150));
        }
        me.end();
    });
    server.run(move |asked| session.answer(asked));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_uses_one_base_and_marks_external_files() {
        let dir = Path::new("src").join("make");
        let text = |name: &Path| name.to_string_lossy().into_owned();
        let ask = Ask {
            file: Some(text(&dir.join("page.html"))),
            model: Some(text(&dir)),
            ..Default::default()
        };
        assert_eq!(
            replay(&ask, Some(&dir)),
            ["--captions", "page.html", "--model", "."]
        );
        assert_eq!(seen_from(&dir, "Cargo.toml", false), "<PATH_TO:Cargo.toml>");
        let unused = Ask {
            model: Some("uninstalled".into()),
            file: ask.file.clone(),
            ..Default::default()
        };
        assert_eq!(replay(&unused, Some(&dir))[3], "uninstalled");
        let external = Ask {
            model: Some("crates".into()),
            ..Default::default()
        };
        assert_eq!(
            replay(&external, Some(&dir)),
            ["--model", "<PATH_TO:crates>"]
        );
        let relative = Ask {
            model: Some(text(&dir)),
            ..Default::default()
        };
        assert_eq!(
            replay(&relative, Some(Path::new("src"))),
            ["--model".to_string(), text(&Path::new(".").join("make"))]
        );
        assert_eq!(replay(&external, None), ["--model", "crates"]);
    }
}
