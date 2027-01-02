//! `make short --script`: the captions as the text that was read out spells them, at the times of the voice, and of
//! what was said twice only the last take.

use editing::breaks;
use editing::edit::Edit;
use editing::facts::{Heard, Word};
use editing::{pace, plan};
use ffskill::runner::basename;
use ffskill::state::note;
use ffskill::tools::caption;
use std::ops::Range;

/// A take is at least so long, in seconds and words: "I, I think" is no second take of anything.
const TAKE: (f64, usize) = (0.8, 3);

/// What the script says about a recording.
pub struct Read {
    /// The words that were heard, each with what the captions write for it; empty: nothing.
    pub words: Vec<Word>,
    /// Takes that are said again later, and so taken out.
    pub out: Vec<(f64, f64)>,
    /// Those that stay all the same: they were asked for. Their captions are as they were heard.
    pub both: Vec<(f64, f64)>,
}

impl Read {
    /// The sentences that are nothing but a take said again later, by number.
    pub fn said_again(&self, h: &Heard) -> Vec<usize> {
        let in_one = |w: &Word| {
            let middle = (w.start + w.end) / 2.0;
            let mut all = self.out.iter().chain(&self.both);
            all.any(|t| t.0 <= middle && middle <= t.1)
        };
        let all = h.sentences.iter().enumerate();
        all.filter(|(_, s)| h.words[s.from..s.to].iter().all(in_one))
            .map(|(i, _)| i + 1)
            .collect()
    }
}

/// Lay `file` beside what was heard, and write into the edit what follows from it. `picked`: the caller named the
/// sentences to keep, and a take that is one of those stays. One that is only the beginning of a sentence has no number.
pub fn read(file: &str, h: &mut Heard, e: &mut Edit, picked: bool) -> Read {
    let stays = plan::chosen(h, e);
    let at: Vec<usize> = (0..h.words.len()).filter(|i| stays[*i]).collect();
    let said: Vec<Word> = at.iter().map(|i| h.words[*i].clone()).collect();
    let part = at.len() < h.words.len() || !e.only.is_empty();
    let s = caption::beside_script(file, &said, &h.language, part, part);

    let least = match breaks::unspaced(&h.language) {
        true => 1,
        false => TAKE.1,
    };
    let long = |run: &Range<usize>| said[run.end - 1].end - said[run.start].start;
    let mut takes = s.takes();
    takes.retain(|run| run.len() >= least && long(run) >= TAKE.0);

    // a word that somebody corrected already keeps that, and so does what the script writes together with it
    let mut words = h.words.clone();
    let mut settled = vec![false; said.len()];
    for (t, text) in &e.fix {
        let Some(i) = plan::at(&h.words, *t) else {
            continue;
        };
        words[i].text = text.clone();
        if let Ok(n) = at.binary_search(&i) {
            s.with(n).iter().for_each(|n| settled[*n] = true);
        }
    }
    for (n, text) in s.in_place(said.len(), &h.language).into_iter().enumerate() {
        let i = at[n];
        // a take is written as it was heard, for whoever wants it back
        if settled[n] || text == words[i].text || takes.iter().any(|run| run.contains(&n)) {
            continue;
        }
        e.fix
            .push(((words[i].start + words[i].end) / 2.0, text.clone()));
        words[i].text = text;
    }
    let mut named = vec![false; h.words.len()];
    for s in h.sentences.iter().filter(|_| picked) {
        let mut its = (s.from..s.to).filter_map(|i| at.binary_search(&i).ok());
        let whole = its.all(|n| takes.iter().any(|run| run.contains(&n)));
        named[s.from..s.to].fill(whole);
    }
    let (mut both, mut out) = (vec![], vec![]);
    for run in &takes {
        let run: Vec<usize> = run.clone().collect();
        for part in run.chunk_by(|x, y| named[at[*x]] == named[at[*y]]) {
            let t = (said[part[0]].start, said[part[part.len() - 1]].end);
            // what is to stay whole stays whole
            let held = e.protect.iter().any(|p| pace::meets(p, &t));
            match named[at[part[0]]] || held {
                true => both.push(t),
                false => out.push(t),
            }
        }
    }
    e.cut.extend(&out);

    // somebody who broke off and went on with something else: the script does not say which of it is meant
    let more: Vec<String> = s
        .added
        .iter()
        .filter(|a| a.shown)
        .map(|a| format!("{:.2}-{:.2}", a.start, a.end))
        .collect();
    if !more.is_empty() {
        note(format!(
            "what the script does not have stays in the clip; to take it out: --cut {}",
            more.join(",")
        ));
    }
    h.from = format!("{}, at the times {} heard", basename(file), h.from);
    Read { words, out, both }
}
