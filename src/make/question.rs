//! What an agent cannot decide, asked of the person on one screen. `review FILE --ask` puts up to three
//! openings and a few doubtful words before them and returns at once; `review FILE --answer` says what they
//! chose, as an edit `make short` takes. The candidates are played from the source: nothing is rendered.
//!
//! The question and its answer are kept by the film's path, so an answer that comes later is not lost, and
//! one about a film that has changed since is not used.

use super::cache::{Cache, identity};
use super::facts::{self, Ask};
use super::page::{self, held};
use super::server::{Answer, Asked, Server};
use super::source::Source;
use editing::edit::Edit;
use editing::facts::Heard;
use editing::plan::{self, Plan};
use ffskill::args::Parsed;
use ffskill::captions::splitext_root;
use ffskill::lock::Lock;
use ffskill::py::shell_quote;
use ffskill::state::{die, die_hint, st};
use senses::letters::Letters;
use serde_json::{Map, Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PAGE: &str = include_str!("question.html");
/// Set for the program that holds the page while the one that asked has returned.
const HOLDS: &str = "FFMPEG_SKILL_HOLDS_QUESTION";
/// More than this is no longer one short question.
const OPENINGS: usize = 3;
const DOUBTS: usize = 5;
/// So long a page stays that nobody answers.
const PATIENCE: Duration = Duration::from_secs(12 * 3600);
const EXAMPLE: &str = r#"--ask '{"opening":[{"title":"The short way","from":7,"why":"the point first"},{"from":1}],"unsure":[17]}'"#;

/// One way the film may begin.
pub struct Opening {
    pub title: Option<String>,
    /// The word it begins with, from 1.
    pub from: usize,
    pub why: String,
}

/// The first candidate, and to cut what is doubtful, is what the agent would do.
pub struct Question {
    pub openings: Vec<Opening>,
    /// First and last word of each stretch that may go, from 1.
    pub unsure: Vec<(usize, usize)>,
}

/// What was chosen: an opening from 0, and which of the doubtful stretches go.
#[derive(Clone, PartialEq, Debug)]
pub struct Pick {
    pub opening: usize,
    pub cut: Vec<usize>,
    pub wish: String,
    /// `you`, or `ai` where it was left to the agent.
    pub by: String,
}

impl Pick {
    fn of(opening: usize, cut: &[usize]) -> Pick {
        Pick {
            opening,
            cut: cut.to_vec(),
            wish: String::new(),
            by: "you".into(),
        }
    }
}

fn whole(v: &Value) -> Option<usize> {
    v.as_u64().filter(|n| *n > 0).map(|n| n as usize)
}

impl Question {
    pub fn from_json(v: &Value) -> Result<Question, String> {
        let all = v.as_object().ok_or("a question is a JSON object")?;
        let known = |o: &Map<String, Value>, names: &[&str]| match o
            .keys()
            .find(|k| !names.contains(&k.as_str()))
        {
            Some(k) => Err(format!("{k} is not one of {}", names.join(", "))),
            None => Ok(()),
        };
        known(all, &["opening", "unsure"])?;
        let list = |k: &str| match &v[k] {
            Value::Null => Ok(vec![]),
            Value::Array(l) => Ok(l.clone()),
            _ => Err(format!("{k} is a list")),
        };
        let one = |o: &Value| {
            let keys = o.as_object().ok_or("an opening is a JSON object")?;
            known(keys, &["title", "from", "why"])?;
            let text = |k: &str| match &o[k] {
                Value::Null => Ok(None),
                Value::String(s) => Ok(Some(s.trim().to_string()).filter(|s| !s.is_empty())),
                other => Err(format!("{k} cannot be {other}")),
            };
            Ok::<_, String>(Opening {
                title: text("title")?,
                from: whole(&o["from"])
                    .ok_or("an opening needs from: the number of its first word")?,
                why: text("why")?.unwrap_or_default(),
            })
        };
        let openings: Vec<Opening> = list("opening")?.iter().map(one).collect::<Result<_, _>>()?;
        let unsure = list("unsure")?;
        let unsure: Vec<(usize, usize)> = unsure
            .iter()
            .map(|u| match u {
                Value::Array(p) if p.len() == 2 => {
                    whole(&p[0]).zip(whole(&p[1])).filter(|(a, b)| a <= b)
                }
                one => whole(one).map(|n| (n, n)),
            })
            .collect::<Option<_>>()
            .ok_or("unsure is a list of word numbers: [17] or [[17, 19]]")?;
        if openings.len() == 1 || openings.len() > OPENINGS {
            return Err(format!("opening takes 2 or {OPENINGS} candidates"));
        }
        if unsure.len() > DOUBTS {
            return Err(format!(
                "unsure takes up to {DOUBTS}: decide the others yourself"
            ));
        }
        if openings.is_empty() && unsure.is_empty() {
            return Err("there is nothing in it to ask".into());
        }
        Ok(Question { openings, unsure })
    }

    /// The words it names have to be there, and an opening's first word in the film `base` makes.
    fn fits(&self, base: &Edit, h: &Heard) -> Result<(), String> {
        let n = h.words.len();
        let last = |w: usize| match w > n {
            true => Err(format!("there is no word {w}: {n} words are said")),
            false => Ok(()),
        };
        let stays = plan::chosen(h, base);
        for o in &self.openings {
            last(o.from)?;
            if !stays[o.from - 1] {
                return Err(format!("word {} is not in the edit it starts from", o.from));
            }
        }
        self.unsure.iter().try_for_each(|&(a, b)| {
            last(b)?;
            match stays[a - 1..b].contains(&true) {
                true => Ok(()),
                false => Err(format!("word {a} is not in the edit it starts from")),
            }
        })
    }

    /// The edit a choice stands for.
    fn edit(&self, base: &Edit, h: &Heard, seconds: f64, pick: &Pick) -> Edit {
        // Between two words nobody speaks: the middle of it belongs to neither.
        let before = |n: usize| match (n.checked_sub(2), h.words.get(n - 1)) {
            (None, _) => 0.0,
            (_, None) => seconds,
            (Some(i), Some(w)) => {
                let (a, b) = (&h.words[i], w);
                let (from, to) = ((a.start + a.end) / 2.0, (b.start + b.end) / 2.0);
                ((a.end + b.start) / 2.0).clamp(from.min(to), to)
            }
        };
        let round = |s: f64| (s * 1000.0).round() / 1000.0;
        let mut e = base.clone();
        if let Some(o) = self.openings.get(pick.opening) {
            if o.from > 1 {
                e.cut.push((0.0, round(before(o.from))));
            }
            if o.title.is_some() {
                e.title.clone_from(&o.title);
            }
        }
        for (a, b) in pick.cut.iter().filter_map(|i| self.unsure.get(*i)) {
            e.cut.push((round(before(*a)), round(before(b + 1))));
        }
        e
    }

    fn unsure_json(&self, i: usize) -> Value {
        match self.unsure[i] {
            (a, b) if a == b => json!(a),
            (a, b) => json!([a, b]),
        }
    }

    /// What a person said in the chat: `2`, or `{"opening": 2, "cut": [17]}`. Without `cut` all that is
    /// doubtful goes, as recommended.
    fn picked(&self, said: &str) -> Result<Pick, String> {
        let v: Value = serde_json::from_str(said)
            .map_err(|_| format!("{said} is neither a number nor JSON"))?;
        let v = if v.is_number() {
            json!({ "opening": v })
        } else {
            v
        };
        let o = v
            .as_object()
            .ok_or("write 2, or {\"opening\": 2, \"cut\": [17]}")?;
        if let Some(k) = o
            .keys()
            .find(|k| !["opening", "cut", "wish", "by"].contains(&k.as_str()))
        {
            return Err(format!("{k} is not one of opening, cut, wish, by"));
        }
        let opening = match (&v["opening"], self.openings.len()) {
            (Value::Null, 0) => 0,
            (n, all) => whole(n)
                .filter(|n| *n <= all.max(1))
                .ok_or(format!("opening is a number from 1 to {all}"))?
                .saturating_sub(1),
        };
        let cut = match &v["cut"] {
            Value::Null => (0..self.unsure.len()).collect(),
            Value::Array(l) => l
                .iter()
                .map(|w| {
                    (0..self.unsure.len())
                        .find(|i| self.unsure_json(*i) == *w)
                        .ok_or(format!("{w} was not asked about"))
                })
                .collect::<Result<_, _>>()?,
            _ => return Err("cut is a list".into()),
        };
        let wish = match &v["wish"] {
            Value::Null => String::new(),
            Value::String(s) => s.trim().chars().take(2000).collect(),
            _ => return Err("wish is a text".into()),
        };
        let by = match v["by"].as_str() {
            None if v["by"].is_null() => "you",
            Some(by @ ("you" | "ai")) => by,
            _ => return Err("by is you or ai".into()),
        };
        Ok(Pick {
            opening,
            cut,
            wish,
            by: by.into(),
        })
    }

    /// How a person's words are handed in. N is theirs to say: the call as it is here is refused.
    fn example(&self) -> String {
        let cut: Vec<Value> = (0..self.unsure.len())
            .map(|i| self.unsure_json(i))
            .collect();
        match (self.openings.is_empty(), cut.is_empty()) {
            (_, true) => "N".into(),
            (true, _) => shell_quote(&json!({ "cut": cut }).to_string()),
            _ => shell_quote(&format!("{{\"opening\":N,\"cut\":{}}}", Value::Array(cut))),
        }
    }
}

/// JSON given in the call, or a file that holds it.
fn read(given: &str) -> Value {
    let text = if given.trim_start().starts_with('{') {
        given.to_string()
    } else {
        ffskill::bounds::refuse_input_outside(given);
        std::fs::read_to_string(given).unwrap_or_else(|e| die(format!("--ask {given}: {e}")))
    };
    serde_json::from_str(&text).unwrap_or_else(|e| die_hint(format!("--ask {given}: {e}"), EXAMPLE))
}

// ---------------------------------------------------------------------------------------------
// what is kept

/// The one question about a film, by its path: a film that was changed still finds it, and says so.
struct Kept(Cache);

impl Kept {
    fn of(path: &str) -> Kept {
        let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.into());
        Kept(Cache::of(&format!("question|{}", real.display())))
    }
    fn get(&self) -> Option<Value> {
        self.0.get("question", &Value::Null)
    }
    fn put(&self, v: &Value) {
        let _turn = self.turn();
        self.0.put("question", &Value::Null, v);
    }
    /// Held from reading to writing: the page and the call that asked both write here, and an answer must not
    /// be lost between the two.
    fn turn(&self) -> Option<Lock> {
        let file = self.0.place("question", &Value::Null)?;
        Lock::wait(&file.to_string_lossy(), || false, || ())
    }
    /// Change it, unless the page of another question took its place.
    fn change(&self, address: &str, f: impl FnOnce(&mut Value)) -> bool {
        self.change_where("address", &json!(address), f)
    }
    /// Change it where it is still the question whose `key` is `is`.
    fn change_where(&self, key: &str, is: &Value, f: impl FnOnce(&mut Value)) -> bool {
        static ONE: Mutex<()> = Mutex::new(());
        let _one = held(&ONE);
        let _turn = self.turn();
        match self.get() {
            Some(mut v) if v[key] == *is => {
                f(&mut v);
                self.put(&v);
                self.get().as_ref() == Some(&v)
            }
            _ => false,
        }
    }
}

/// The film and its captions as they are now, with the times of the words that may lie next to them.
fn state_of(src: &str, ask: &Ask) -> Value {
    let captions = ask.file.as_deref().map(|f| {
        let stem = splitext_root(f);
        [
            f.to_string(),
            format!("{stem}.words.json"),
            format!("{stem}.json"),
        ]
        .map(|f| identity(&f))
    });
    json!([identity(src), captions])
}

/// Does the page with this question still answer, and did a browser ask for it? The page of a machine that was
/// off is gone, and its port may be another program's by now.
fn alive(address: &str) -> Option<bool> {
    let (host, secret) = address.strip_prefix("http://")?.split_once('/')?;
    let limit = Some(Duration::from_secs(2));
    let mut c =
        std::net::TcpStream::connect_timeout(&host.parse().ok()?, Duration::from_secs(1)).ok()?;
    c.set_read_timeout(limit).ok()?;
    write!(c, "GET /{secret}alive HTTP/1.1\r\nHost: {host}\r\n\r\n").ok()?;
    let mut said = String::new();
    c.take(4096).read_to_string(&mut said).ok()?;
    let v: Value = serde_json::from_str(said.split_once("\r\n\r\n")?.1).ok()?;
    v["seen"].as_bool()
}

// ---------------------------------------------------------------------------------------------
// the film the question is about

struct Film {
    src: Source,
    cache: Cache,
    h: Heard,
    base: Edit,
    question: Question,
    letters: Mutex<Letters>,
}

impl Film {
    fn new(src: Source, ask: &Ask, mut base: Edit, question: Question) -> Result<Film, String> {
        super::short::upright(&mut base, &src);
        let cache = Cache::about(&src.path, true);
        let within = facts::hull(&base, &src);
        let ask = Ask {
            file: ask.file.clone(),
            language: ask.language.clone(),
            model: ask.model.clone(),
            within,
        };
        let h = facts::both(&src, &ask, &cache, None).0;
        base.check(h.sentences.len())?;
        question.fits(&base, &h)?;
        let letters = Mutex::new(Letters::new(&h.language, &[]));
        Ok(Film {
            src,
            cache,
            h,
            base,
            question,
            letters,
        })
    }

    fn edit(&self, pick: &Pick) -> Edit {
        self.question
            .edit(&self.base, &self.h, self.src.seconds, pick)
    }

    /// The very plan `make short` makes of that edit.
    fn plan(&self, pick: &Pick) -> Result<(Edit, Plan), String> {
        let e = self.edit(pick);
        let kept = plan::kept(&self.src, &self.h, &e);
        let long: f64 = kept.iter().map(|k| k.1 - k.0).sum();
        if long > e.most() + 0.05 {
            return Err(format!(
                "candidate {} is {long:.1} s and may be {:.0} s: name the sentences that stay in --edit '{{\"keep\":\"1-4\"}}'",
                pick.opening + 1,
                e.most()
            ));
        }
        let seen = facts::seen(&self.src, &kept, &self.cache);
        let p = plan::plan(&self.src, &self.h, &seen, &e, &mut *held(&self.letters))?;
        Ok((e, p))
    }

    fn plans(&self, cut: &[usize]) -> Result<Vec<(Edit, Plan)>, String> {
        (0..self.question.openings.len().max(1))
            .map(|opening| self.plan(&Pick::of(opening, cut)))
            .collect()
    }

    /// The choice as it is kept and handed on: it can be made, or it is no answer.
    fn told(&self, pick: &Pick) -> Result<Value, String> {
        let (q, (e, _)) = (&self.question, self.plan(pick)?);
        Ok(json!({
            "opening": (!q.openings.is_empty()).then_some(pick.opening + 1),
            "cut": pick.cut.iter().map(|i| q.unsure_json(*i)).collect::<Vec<_>>(),
            "wish": pick.wish,
            "by": pick.by,
            "edit": e.to_json(),
        }))
    }

    /// The question in words, for the chat.
    fn in_words(&self, plans: &[(Edit, Plan)]) -> (Value, Value) {
        let d = self.data();
        let list = |k: &str| d[k].as_array().cloned().unwrap_or_default();
        let openings = list("openings").into_iter().zip(plans).enumerate();
        let openings = openings.map(|(i, (o, (_, p)))| {
            json!({"number": i + 1, "title": o["title"], "begins": o["words"], "why": o["why"], "seconds": super::cache::short(p.seconds())})
        });
        let unsure = list("unsure").into_iter().enumerate();
        let unsure = unsure.map(|(i, u)| {
            json!({"cut": self.question.unsure_json(i), "words": u[1], "before": u[0], "after": u[2]})
        });
        (openings.collect(), unsure.collect())
    }

    fn all_doubts(&self) -> Vec<usize> {
        (0..self.question.unsure.len()).collect()
    }

    /// What the page shows of the question itself.
    fn data(&self) -> Value {
        let q = &self.question;
        let text = |a: usize, b: usize| {
            let end = b.min(self.h.words.len());
            editing::sentences::text(&self.h.words[a.min(end)..end], &self.h.language)
        };
        let doubt = |&(a, b): &(usize, usize)| {
            let at = |w: usize| self.h.sentences.iter().find(|s| s.from <= w && w < s.to);
            let from = at(a - 1).map_or(a - 1, |s| s.from);
            let to = at(b - 1).map_or(b, |s| s.to);
            json!([text(from, a - 1), text(a - 1, b), text(b, to)])
        };
        // how it begins, for one without a title: no further than its sentence
        let begins = |o: &Opening| {
            let s = self.h.sentences.iter().find(|s| s.to >= o.from);
            text(o.from - 1, s.map_or(o.from + 7, |s| s.to.min(o.from + 7)))
        };
        let name = std::path::Path::new(&self.src.path).file_name();
        json!({
            "name": name.map(|n| n.to_string_lossy()),
            "language": self.h.language,
            "spaced": !editing::breaks::unspaced(&self.h.language),
            "rate": [self.src.rate.0, self.src.rate.1],
            "sound": self.src.sound,
            "openings": q.openings.iter().map(|o| json!({"title": o.title, "why": o.why, "words": begins(o)})).collect::<Vec<_>>(),
            "unsure": q.unsure.iter().map(doubt).collect::<Vec<_>>(),
        })
    }
}

// ---------------------------------------------------------------------------------------------
// the page

struct Shown {
    id: u64,
    plans: Vec<(Edit, Plan)>,
}

struct Screen {
    film: Film,
    kept: Kept,
    address: String,
    shown: Mutex<Vec<Arc<Shown>>>,
    copy: Mutex<Option<Option<Result<String, String>>>>,
    work: String,
    /// Since when no page is open.
    alone: Mutex<Option<Instant>>,
    seen: std::sync::atomic::AtomicBool,
    answered: Mutex<Option<Instant>>,
}

impl Screen {
    fn plans(&self, body: &[u8]) -> Result<Value, String> {
        let v: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
        let cut = self.film.question.picked(&self.asked(&v))?.cut;
        let plans = self.film.plans(&cut)?;
        let drawn: Vec<Value> = plans
            .iter()
            .map(|(e, p)| editing::page::drawn(p, e))
            .collect();
        let mut shown = held(&self.shown);
        let id = shown.last().map_or(1, |s| s.id + 1);
        shown.push(Arc::new(Shown { id, plans }));
        if shown.len() > 4 {
            shown.remove(0);
        }
        Ok(json!({"id": id, "plans": drawn}))
    }

    /// The page counts the doubts, the agent numbers the words: the same JSON either way from here on.
    fn asked(&self, v: &Value) -> String {
        let q = &self.film.question;
        let list = v["cut"].as_array().cloned().unwrap_or_default();
        let cut: Vec<Value> = list
            .iter()
            .filter_map(|i| i.as_u64().map(|i| i as usize))
            .filter(|i| *i < q.unsure.len())
            .map(|i| q.unsure_json(i))
            .collect();
        let opening = (!q.openings.is_empty()).then(|| v["opening"].as_u64().unwrap_or(1));
        json!({"opening": opening, "cut": cut, "wish": v["wish"], "by": v["by"]}).to_string()
    }

    /// `/letters/PLANS/CANDIDATE/PAGE/UNIT.png` and `/letters/PLANS/CANDIDATE/title.png`.
    fn letters(&self, path: &str) -> Option<Vec<u8>> {
        let mut parts = path.trim_end_matches(".png").splitn(3, '/');
        let id: u64 = parts.next()?.parse().ok()?;
        let n: usize = parts.next()?.parse().ok()?;
        let all = Arc::clone(held(&self.shown).iter().find(|s| s.id == id)?);
        let (e, p) = all.plans.get(n)?;
        page::letters_png(
            p,
            plan::room(&e.safe()),
            parts.next()?,
            &mut held(&self.film.letters),
        )
    }

    fn take(&self, body: &[u8]) -> Result<Value, String> {
        let v: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
        let pick = self.film.question.picked(&self.asked(&v))?;
        let told = self.film.told(&pick)?;
        if !self.kept.change(&self.address, |k| {
            k["state"] = json!("answered");
            k["answer"] = told;
        }) {
            return Err("this question was replaced by another".into());
        }
        *held(&self.answered) = Some(Instant::now());
        Ok(json!({}))
    }

    /// A copy this browser can play, made once.
    fn copy(self: &Arc<Self>, body: &[u8]) -> Result<Value, String> {
        let v: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
        let kind = if v["kind"] == "webm" { "webm" } else { "mp4" };
        let mut copy = held(&self.copy);
        match &*copy {
            Some(Some(Ok(_))) => return Ok(json!({"url": "copy"})),
            Some(Some(Err(e))) => return Err(e.clone()),
            Some(None) => return Ok(json!({})),
            None => *copy = Some(None),
        }
        let me = Arc::clone(self);
        std::thread::spawn(move || {
            let out = format!("{}/copy.{kind}", me.work);
            let made = page::playable(&me.film.src.path, kind, &out).map(|()| out);
            *held(&me.copy) = Some(Some(made));
        });
        Ok(json!({}))
    }

    fn answer(self: &Arc<Self>, asked: &Asked) -> Answer {
        let or_error = |r: Result<Value, String>| {
            Answer::Json(r.unwrap_or_else(|e| json!({"error": e})).to_string())
        };
        if asked.path == "/alive" {
            // asked by the program, not by a page
            let seen = self.seen.load(Ordering::Relaxed);
            return Answer::Json(json!({ "seen": seen }).to_string());
        }
        self.seen.store(true, Ordering::Relaxed);
        *held(&self.alone) = (asked.path == "/bye").then(Instant::now);
        match (asked.method.as_str(), asked.path.as_str()) {
            ("GET", "/") => {
                Answer::Page(PAGE.replacen("/*DATA*/null", &page::inline(&self.film.data()), 1))
            }
            ("GET" | "HEAD", "/source") => Answer::File(self.film.src.path.clone()),
            ("GET" | "HEAD", "/copy") => match &*held(&self.copy) {
                Some(Some(Ok(f))) => Answer::File(f.clone()),
                _ => Answer::Missing("no such copy".into()),
            },
            ("GET", p) if p.starts_with("/letters/") => self
                .letters(&p[9..])
                .map_or(Answer::Missing("no such letters".into()), Answer::Png),
            ("POST", "/plans") => or_error(self.plans(&asked.body)),
            ("POST", "/answer") => or_error(self.take(&asked.body)),
            ("POST", "/copy") => or_error(self.copy(&asked.body)),
            ("POST", "/bye" | "/here") => Answer::Json("{}".into()),
            _ => Answer::Missing("there is nothing here".into()),
        }
    }

    /// Until it is answered, closed, replaced or forgotten.
    fn over(&self, since: Instant) -> bool {
        let long = |at: &Mutex<Option<Instant>>, s| {
            held(at).is_some_and(|t| t.elapsed() > Duration::from_secs(s))
        };
        // a tab closed by mistake can be opened again for a while
        long(&self.answered, 60)
            || long(
                &self.alone,
                if held(&self.answered).is_some() {
                    2
                } else {
                    60
                },
            )
            || since.elapsed() > PATIENCE
            || self
                .kept
                .get()
                .is_none_or(|k| k["address"] != self.address.as_str())
    }
}

/// The program that stays: it says its address in one line, and nothing after that.
fn hold(film: Film, kept: Kept, port: u16) -> ! {
    let server =
        Server::open(port).unwrap_or_else(|e| die(format!("cannot answer on port {port}: {e}")));
    let address = server.address();
    let screen = Arc::new(Screen {
        film,
        kept,
        address: address.clone(),
        shown: Mutex::new(vec![]),
        copy: Mutex::new(None),
        work: ffskill::runner::make_temp_dir("question-"),
        alone: Mutex::new(None),
        seen: false.into(),
        answered: Mutex::new(None),
    });
    screen.kept.put(&json!({"address": address}));
    println!("{address}");
    let me = Arc::clone(&screen);
    std::thread::spawn(move || {
        let since = Instant::now();
        while !me.over(since) {
            std::thread::sleep(Duration::from_millis(500));
        }
        me.kept.change(&me.address, |k| {
            if k["state"] == "waiting" {
                k["state"] = json!("closed");
            }
        });
        ffskill::state::remove_temp_dirs();
        std::process::exit(0);
    });
    crate::update::rests(); // it may wait for days; what it starts says for itself that it works
    server.run(move |asked| screen.answer(asked));
    std::process::exit(0);
}

// ---------------------------------------------------------------------------------------------
// the two calls

fn next(input: &str) -> String {
    format!("ffmpeg-skill review {} --answer", shell_quote(input))
}

/// Say it, and be done.
fn say(doc: &Value) -> ! {
    if st().json {
        println!("{doc}");
    } else {
        for k in [
            "why", "wish", "address", "picture", "openings", "unsure", "next",
        ] {
            match &doc[k] {
                Value::String(t) if !t.is_empty() => println!("{t}"),
                Value::Array(l) => l.iter().for_each(|v| println!("{v}")),
                _ => {}
            }
        }
    }
    std::process::exit(0);
}

/// `ffmpeg-skill review FILE --words`: what is said, with the number of every word.
pub fn words(src: Source, ask: &Ask, base: &Edit) -> ! {
    let mut base = base.clone();
    super::short::upright(&mut base, &src);
    let ask = Ask {
        file: ask.file.clone(),
        language: ask.language.clone(),
        model: ask.model.clone(),
        within: facts::hull(&base, &src),
    };
    let h = facts::both(&src, &ask, &Cache::about(&src.path, true), None).0;
    if h.words.is_empty() {
        die_hint(
            "no words are known in this film",
            "ffmpeg-skill setup speech, or give a cue file with --captions",
        );
    }
    let numbered = |s: &editing::sentences::Sentence| {
        let words = (s.from..s.to).map(|i| format!("{}:{}", i + 1, h.words[i].text));
        words.collect::<Vec<_>>().join(" ")
    };
    if st().json {
        let list = h.sentences.iter().map(numbered).collect::<Vec<_>>();
        println!(
            "{}",
            json!({"status": "completed", "language": h.language, "words": list})
        );
    } else {
        h.sentences.iter().for_each(|s| println!("{}", numbered(s)));
    }
    std::process::exit(0);
}

/// `ffmpeg-skill review FILE --ask QUESTION`.
pub fn ask(a: &Parsed, src: Source, mut ask: Ask, base: Edit) -> ! {
    let given = a.str("ask").unwrap_or_default();
    let v = read(&given);
    let question = Question::from_json(&v)
        .unwrap_or_else(|e| die_hint(format!("--ask {given}: {e}"), EXAMPLE));
    // the answer may be fetched from another folder
    if let Some(f) = &mut ask.file
        && let Ok(p) = std::path::absolute(&*f)
    {
        *f = p.to_string_lossy().into_owned();
    }
    if let Some(m) = &mut ask.model
        && std::path::Path::new(&*m).is_dir()
        && super::listen::installed_model(m).is_none()
        && let Ok(p) = std::path::absolute(&*m)
    {
        *m = p.to_string_lossy().into_owned();
    }
    let kept = Kept::of(&src.path);
    let path = src.path.clone();
    let state = state_of(&path, &ask);
    let film = Film::new(src, &ask, base.clone(), question).unwrap_or_else(|e| {
        die_hint(
            e,
            format!("ffmpeg-skill review {} --words", shell_quote(&a.input)),
        )
    });
    if std::env::var_os(HOLDS).is_some() {
        hold(
            film,
            kept,
            a.int("port").unwrap_or(0).clamp(0, 65535) as u16,
        );
    }
    let whole = json!({
        "ask": v, "edit": base.to_json(), "of": state,
        "captions": ask.file, "language": ask.language, "model": ask.model,
    });
    if let Some(old) = kept.get()
        && old["state"] == "waiting"
        && old["address"].as_str().and_then(alive).is_some()
        && !st().overwrite
    {
        let same = whole
            .as_object()
            .is_some_and(|w| w.iter().all(|(k, v)| old[k] == *v));
        let mut told = waiting(&old, &a.input);
        if !same {
            told["why"] = json!(
                "another question about this film is still waiting: take its answer first, or ask anew with --overwrite"
            );
        }
        say(&told);
    }
    // What cannot be made is said now, and not on a page: with every doubtful word left in it is longest.
    let _ = film.plans(&[]).unwrap_or_else(|e| die(e));
    let plans = film.plans(&film.all_doubts()).unwrap_or_else(|e| die(e));
    let old = kept
        .get()
        .and_then(|k| k["address"].as_str().map(String::from));
    let port = a.int("port").unwrap_or(0);
    if let Some(old) = old.filter(|o| port > 0 && o.contains(&format!(":{port}/"))) {
        // the page this one replaces answers there: it goes first
        kept.change(&old, |k| k["address"] = Value::Null);
        let until = Instant::now() + Duration::from_secs(10);
        while alive(&old).is_some() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let address = start(a, &whole).unwrap_or_else(|e| {
        die(format!(
            "the page with the question could not be opened: {e}"
        ))
    });
    let mut doc = whole;
    doc["address"] = json!(address);
    // stays when the page is no longer waited for
    doc["id"] = json!(address);
    doc["state"] = json!("waiting");
    if !kept.change(&address, |k| *k = doc) {
        die_hint(
            "the question cannot be kept here, so its answer would be lost",
            "FFMPEG_SKILL_CACHE names a folder that can be written to",
        );
    }
    let opened = !a.flag("no_open") && opens(&address);
    let mut told = json!({"status": "asked", "opened": opened, "address": address});
    if opened {
        told["next"] = json!(next(&a.input));
    } else {
        let shown = picture(&film, &plans, &path);
        told["why"] = json!(match shown {
            Some(_) =>
                "no browser is known to show it: show the person the picture, ask for a number and whether the words in `unsure` go, and hand the answer in with that number for N and in `cut` only what goes",
            None =>
                "no browser is known to show it, and no picture could be made: ask in words, and hand the answer in with the number they say for N and in `cut` only what goes",
        });
        told["picture"] = json!(shown);
        (told["openings"], told["unsure"]) = film.in_words(&plans);
        told["next"] = json!(format!("{} {}", next(&a.input), film.question.example()));
    }
    // asked again, the same is said again
    kept.change(&address, |k| {
        if k["state"] == "waiting" {
            k["told"] = told.clone();
        }
    });
    say(&told);
}

/// What is said while nobody has answered.
fn waiting(k: &Value, input: &str) -> Value {
    let mut told = match k["told"].is_object() {
        true => k["told"].clone(),
        false => json!({"address": k["address"], "next": next(input)}),
    };
    told["status"] = json!("waiting");
    told["why"] = json!(match told["why"].as_str() {
        Some(why) => format!("nobody has answered yet; {why}"),
        None => "nobody has answered yet: the question is on the screen".into(),
    });
    told
}

/// Open the page here, and see that a browser asks for it: that one could be called says little.
fn opens(address: &str) -> bool {
    let Some(mut called) = page::show(address) else {
        return false;
    };
    let until = Instant::now() + Duration::from_secs(8);
    while Instant::now() < until {
        if alive(address) == Some(true) {
            return true;
        }
        if matches!(called.try_wait(), Ok(Some(s)) if !s.success()) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    false
}

/// The candidates side by side, numbered, where no page is seen. None where none can be made.
fn picture(film: &Film, plans: &[(Edit, Plan)], path: &str) -> Option<String> {
    let candidates: Vec<super::choices::Candidate> = plans
        .iter()
        .enumerate()
        .map(|(i, (e, p))| super::choices::Candidate {
            plan: p,
            room: plan::room(&e.safe()),
            why: film
                .question
                .openings
                .get(i)
                .map_or(String::new(), |o| o.why.clone()),
        })
        .collect();
    let png = super::choices::draw(
        &film.src,
        &candidates,
        &film.h.language,
        &mut held(&film.letters),
    )?;
    let mark = |name: &str| Cache::about(name, true);
    // beside the film: one of an earlier question is replaced, a picture of somebody else's is not
    let stem = format!("{}_question", ffskill::captions::splitext_root(path));
    let beside = std::iter::once(format!("{stem}.png"))
        .chain((2..100).map(|n| format!("{stem}-{n}.png")))
        .find(|n| {
            !std::path::Path::new(n).exists()
                || mark(n).get("question picture", &Value::Null).is_some()
        });
    // where the film's folder takes nothing, with what is kept about it
    let kept = film.cache.place("question picture", &Value::Null);
    let kept = kept.map(|p| p.with_extension("png").to_string_lossy().into_owned());
    let name = beside
        .into_iter()
        .filter(|n| ffskill::bounds::allowed(n))
        .chain(kept)
        .find(|n| ffskill::files::whole_bytes(n, &png).is_ok())?;
    mark(&name).put("question picture", &Value::Null, &json!(true));
    Some(name)
}

/// Start the program that holds the page; it goes on when this one has returned.
fn start(a: &Parsed, whole: &Value) -> Result<String, String> {
    let me = ffskill::os::own_program();
    let mut c = Command::new(me);
    c.args(["review", &a.input, "--ask", &whole["ask"].to_string()]);
    c.args(["--edit", &whole["edit"].to_string()]);
    for k in ["captions", "language", "model"] {
        if let Some(v) = whole[k].as_str() {
            c.args([format!("--{k}"), v.to_string()]);
        }
    }
    if let Some(port) = a.int("port") {
        c.args(["--port", &port.to_string()]);
    }
    c.env(HOLDS, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    ffskill::os::stays_behind(&mut c);
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    let mut line = String::new();
    if let Some(out) = child.stdout.take() {
        let _ = BufReader::new(out).read_line(&mut line);
    }
    match line.trim() {
        l if l.starts_with("http://") => Ok(l.to_string()),
        _ => Err("it ended at once".into()),
    }
}

/// `ffmpeg-skill review FILE --answer`: what was chosen, or that nobody has yet.
pub fn answer(a: &Parsed, path: &str) -> ! {
    let kept = Kept::of(path);
    let again = |why: &str| -> ! {
        die_hint(
            why,
            format!(
                "ask with ffmpeg-skill review {} {EXAMPLE}",
                shell_quote(&a.input)
            ),
        )
    };
    let Some(mut k) = kept.get().filter(|k| k["ask"].is_object()) else {
        again("nothing was asked about this film")
    };
    let text = |k: &Value| k.as_str().map(String::from);
    let ask = Ask {
        file: text(&k["captions"]),
        language: text(&k["language"]),
        model: text(&k["model"]),
        within: vec![],
    };
    let fits = |k: &Value| {
        if state_of(path, &ask) != k["of"] {
            again(
                "the film or its captions changed after the question: an answer to it would not fit",
            )
        }
    };
    fits(&k);
    if let Some(said) = a.str("answer").filter(|s| s != "wait") {
        // said in the chat
        let made = Question::from_json(&k["ask"]).and_then(|q| {
            let pick = q.picked(&said)?;
            let film = Film::new(Source::open(path), &ask, Edit::from_json(&k["edit"])?, q)?;
            film.told(&pick)
        });
        k["answer"] = made.unwrap_or_else(|e| die(format!("--answer {said}: {e}")));
        k["state"] = json!("answered");
        // the page is no longer waited for
        k["address"] = Value::Null;
        if !kept.change_where("id", &k["id"].clone(), |now| *now = k.clone()) {
            again("another question took the place of this one, so this answer was not kept")
        }
    }
    let until =
        Instant::now() + Duration::from_secs_f64(a.float("wait").unwrap_or(0.0).clamp(0.0, 3600.0));
    let mut look = 0;
    loop {
        match k["state"].as_str() {
            Some("answered") => break,
            Some("closed") => say(&json!({
                "status": "closed",
                "why": "the page was closed without an answer: ask in the chat, or take your own recommendation",
                "next": format!(
                    "{} {}",
                    next(&a.input),
                    Question::from_json(&k["ask"]).map_or("1".into(), |q| q.example())
                ),
            })),
            _ if look % 10 == 0 && k["address"].as_str().and_then(alive).is_none() => {
                again("the page with the question is gone, and nobody had answered")
            }
            _ if Instant::now() >= until => say(&waiting(&k, &a.input)),
            _ => std::thread::sleep(Duration::from_millis(300)),
        }
        look += 1;
        match kept.get() {
            Some(now) if now["id"] == k["id"] => k = now,
            _ => again("another question took the place of this one"),
        }
    }
    // it may have changed while this waited
    fits(&k);
    let mut told = json!({"status": "answered"});
    if let (Some(t), Some(all)) = (told.as_object_mut(), k["answer"].as_object()) {
        t.extend(all.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
    let options: String = page::replay(&ask, None)
        .iter()
        .map(|w| format!(" {}", shell_quote(w)))
        .collect();
    told["next"] = json!(format!(
        "ffmpeg-skill make short {}{options} --edit {}",
        shell_quote(&a.input),
        shell_quote(&told["edit"].to_string())
    ));
    say(&told);
}

#[cfg(test)]
mod tests {
    use super::*;
    use editing::facts::Word;

    fn heard() -> Heard {
        let word = |(i, t): (usize, &str)| Word {
            text: t.into(),
            start: i as f64,
            end: i as f64 + 0.6,
            sure: 1.0,
        };
        let words = ["one", "two", "three.", "four", "so", "five."];
        Heard::new(
            words.into_iter().enumerate().map(word).collect(),
            vec![],
            "en".into(),
            "a test".into(),
            true,
        )
    }

    fn question(v: Value) -> Result<Question, String> {
        Question::from_json(&v)
    }

    #[test]
    fn a_choice_is_an_edit_of_exactly_those_words() {
        let q = question(
            json!({"opening": [{"title": "Four", "from": 4}, {"from": 1}], "unsure": [5]}),
        )
        .unwrap();
        let h = heard();
        q.fits(&Edit::default(), &h).unwrap();
        let stays = |said: &str| {
            let e = q.edit(&Edit::default(), &h, 6.0, &q.picked(said).unwrap());
            let words = plan::chosen(&h, &e);
            let list = (0..6).filter(|i| words[*i]).map(|i| i + 1);
            (e.title, list.collect::<Vec<_>>())
        };
        assert_eq!(stays("1"), (Some("Four".into()), vec![4, 6]));
        assert_eq!(stays("2"), (None, vec![1, 2, 3, 4, 6]));
        assert_eq!(
            stays(r#"{"opening": 2, "cut": []}"#).1,
            vec![1, 2, 3, 4, 5, 6]
        );
    }

    #[test]
    fn what_is_no_question_is_refused() {
        for v in [
            json!({}),
            json!([]),
            json!({"opening": [{"from": 1}]}),
            json!({"opening": [{"from": 1}, {"from": 0}]}),
            json!({"opening": [{"from": 1}, {"from": 2, "titel": "x"}]}),
            json!({"unsure": [[3, 2]]}),
            json!({"unsure": [1, 2, 3, 4, 5, 6]}),
            json!({"unsure": ["so"]}),
        ] {
            assert!(question(v.clone()).is_err(), "{v}");
        }
        let q = question(json!({"unsure": [[5, 7]]})).unwrap();
        assert!(q.fits(&Edit::default(), &heard()).is_err());
        let first = Edit {
            keep: Some(vec![1]),
            ..Edit::default()
        };
        let q = question(json!({"unsure": [5]})).unwrap();
        assert!(q.fits(&first, &heard()).is_err() && q.picked(r#"{"cut": []}"#).is_ok());
        let q = question(json!({"opening": [{"from": 1}, {"from": 2}], "unsure": [5]})).unwrap();
        for said in ["3", "0", "so", r#"{"opening": 1, "cut": [4]}"#, "[1]"] {
            assert!(q.picked(said).is_err(), "{said}");
        }
    }
}
