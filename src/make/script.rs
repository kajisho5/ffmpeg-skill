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
/// sentences to keep, and then both takes of one stay where both are named.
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

    let mut words = h.words.clone();
    for (n, text) in s.in_place(said.len(), &h.language).into_iter().enumerate() {
        let i = at[n];
        // a take is written as it was heard, for whoever wants it back
        if text == words[i].text || takes.iter().any(|run| run.contains(&n)) {
            continue;
        }
        e.fix
            .push(((words[i].start + words[i].end) / 2.0, text.clone()));
        words[i].text = text;
    }
    // what is to stay whole stays whole
    let stays = |t: &(f64, f64)| picked || e.protect.iter().any(|p| pace::meets(p, t));
    let takes = takes
        .iter()
        .map(|run| (said[run.start].start, said[run.end - 1].end));
    let (both, out): (Vec<_>, Vec<_>) = takes.partition(stays);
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
