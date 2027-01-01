//! `--script`: captions spelled as in the script that was read out, at the times at which it is heard. What
//! the speech model hears is right about when and often wrong about names and spelling, the script the other
//! way round: the letters of both are laid side by side, and every word of the script takes the time of the
//! letters it meets.

use crate::heard::Word;
use editing::breaks;
use std::collections::HashMap;

/// Letters a match is looked for in at once, by both sides' product.
const AT_ONCE: usize = 60_000_000;
/// Said without the script, so many words get a caption of their own; a single one where it is so long, in
/// seconds.
const ADDED: (f64, usize) = (0.5, 2);
/// So many words of the script in a row of which no letter was heard were not said; letters, where words
/// have no space between them.
const SKIPPED: (usize, usize) = (3, 6);

/// Said and not in the script, as it was heard; `shown`: it has a place in the captions.
pub struct Added {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub shown: bool,
}

pub struct Opposite {
    pub start: f64,
    pub end: f64,
    pub script: String,
    pub heard: String,
    /// The captions say what was heard; false: one word stands for another, and the script's is in them.
    pub as_heard: bool,
}

/// One word of the two, or the few that stand for each other.
pub struct Row {
    /// Which of the words that were heard it is, or the one before it: several can have the same time.
    at: usize,
    pub start: f64,
    pub end: f64,
    pub heard: String,
    pub script: String,
    /// What the captions have of it; empty: nothing.
    pub caption: String,
    pub why: &'static str,
}

pub struct Spelled {
    /// Every word of the script and of the voice, in the order of time.
    pub rows: Vec<Row>,
    pub words: Vec<Word>,
    /// What the script has and nobody said.
    pub unsaid: Vec<String>,
    /// What was said and the script does not have.
    pub added: Vec<Added>,
    /// Sentences of which the script says the opposite of what was heard.
    pub opposite: Vec<Opposite>,
    /// How much of the script was heard, letter for letter, 0 to 1.
    pub heard: f64,
    /// How much of what was heard the script has, 0 to 1.
    pub written: f64,
}

/// The letters that count of a text: no marks, no spaces, no capitals, wide Latin as narrow.
fn letters(text: &str) -> Vec<char> {
    text.chars()
        .map(|c| match c {
            '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
            c => c,
        })
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        // hiragana and katakana are the same sounds
        .map(|c| match c {
            '\u{30a1}'..='\u{30f6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            c => c,
        })
        .collect()
}

/// The places that occur once in each, `k` letters long, in the same order in both.
fn anchors(a: &[char], b: &[char], k: usize) -> Vec<(usize, usize)> {
    if a.len() < k || b.len() < k {
        return vec![];
    }
    let once = |s: &[char]| {
        let mut at: HashMap<Vec<char>, Option<usize>> = HashMap::new();
        for (i, w) in s.windows(k).enumerate() {
            at.entry(w.to_vec())
                .and_modify(|v| *v = None)
                .or_insert(Some(i));
        }
        at
    };
    let (mut of_a, of_b) = (once(a), once(b));
    let mut both: Vec<(usize, usize)> = of_a
        .drain()
        .filter_map(|(w, i)| Some((i?, (*of_b.get(&w)?)?)))
        .collect();
    both.sort_unstable();
    // the longest run that rises in both
    let (mut tails, mut before): (Vec<usize>, Vec<Option<usize>>) =
        (vec![], vec![None; both.len()]);
    for i in 0..both.len() {
        let at = tails.partition_point(|t| both[*t].1 < both[i].1);
        before[i] = at.checked_sub(1).map(|p| tails[p]);
        match at < tails.len() {
            true => tails[at] = i,
            false => tails.push(i),
        }
    }
    let mut out = vec![];
    let mut at = tails.last().copied();
    while let Some(i) = at {
        out.push(both[i]);
        at = before[i];
    }
    out.reverse();
    out
}

/// For every letter of `b` the letter of `a` it stands for, and whether it is the same one. `begins`: where
/// in all of `a` a word begins, and in all of `b` a piece; of two equal ways the one that leaves out whole ones.
fn beside(
    a: &[char],
    b: &[char],
    from: (usize, usize),
    begins: (&[bool], &[bool]),
    out: &mut [Option<(usize, bool)>],
) {
    if a.is_empty() || b.is_empty() {
        return;
    }
    if a.len() * b.len() > AT_ONCE {
        for k in [16, 10, 6, 4] {
            let found = anchors(a, b, k);
            if found.is_empty() {
                continue;
            }
            let mut last = (0, 0);
            for (i, j) in found {
                if i < last.0 || j < last.1 {
                    continue;
                }
                beside(
                    &a[last.0..i],
                    &b[last.1..j],
                    (from.0 + last.0, from.1 + last.1),
                    begins,
                    out,
                );
                for n in 0..k {
                    out[from.1 + j + n] = Some((from.0 + i + n, true));
                }
                last = (i + k, j + k);
            }
            return beside(
                &a[last.0..],
                &b[last.1..],
                (from.0 + last.0, from.1 + last.1),
                begins,
                out,
            );
        }
        // two long texts without a place of their own: as much at once as there is room for, of which the last
        // part is looked at again with what follows
        let size = (AT_ONCE as f64).sqrt() as usize;
        let (mut i, mut j) = (0, 0);
        while i < a.len() && j < b.len() {
            let (to_a, to_b) = ((i + size).min(a.len()), (j + size).min(b.len()));
            let here = (from.0 + i, from.1 + j);
            beside(&a[i..to_a], &b[j..to_b], here, begins, out);
            if to_a == a.len() && to_b == b.len() {
                return;
            }
            let sure = from.1 + j + (to_b - j) * 3 / 4;
            let last = (here.1..sure).rev().find_map(|n| Some((n, out[n]?.0)));
            let (next_b, next_a) = match last {
                Some((n, m)) => (n + 1, m + 1),
                None => (sure, here.0 + (to_a - i) * 3 / 4),
            };
            out[next_b..from.1 + to_b].fill(None);
            (i, j) = ((next_a - from.0).max(i + 1), (next_b - from.1).max(j + 1));
        }
        return;
    }
    // The same letter +8, another one -4; a run of letters of one side only -8 and -4 for each, so that
    // what belongs together stays together, and +1 where a run begins or ends with a whole word or piece. Three ways to come to a place: a pair, one of `a`, one of `b`.
    const FAR: i32 = i32::MIN / 2;
    let wide = b.len() + 1;
    let mut way = vec![0u8; (a.len() + 1) * wide];
    let best = |of: [i32; 3]| {
        let k = (1..3).fold(0, |k, n| if of[n] > of[k] { n } else { k });
        (of[k], k as u8)
    };
    let alone = |from: usize, of: [i32; 3]| {
        let mut with = of.map(|x| x - 12);
        with[from] += 8;
        best(with)
    };
    let mut row: Vec<[i32; 3]> = vec![[FAR; 3]; wide];
    row[0][0] = 0;
    let word = |i: usize| i32::from(begins.0[from.0 + i - 1]);
    let whole = |j: usize| i32::from(begins.1[from.1 + j - 1]);
    // the run of `b` begins at letter j
    let opens = |j: usize, [x, y, z]: [i32; 3]| alone(2, [x + whole(j), y + whole(j), z]);
    for j in 1..wide {
        let (x, k) = opens(j, row[j - 1]);
        row[j][2] = x;
        way[j] = k << 4;
    }
    for i in 1..=a.len() {
        let mut corner = row[0];
        let (x, k) = alone(1, row[0]);
        row[0] = [FAR, x, FAR];
        way[i * wide] = k << 2;
        for j in 1..wide {
            let (pair, of_pair) = best([corner[0], corner[1] + word(i), corner[2] + whole(j)]);
            corner = row[j];
            let same = if a[i - 1] == b[j - 1] { 8 } else { -4 };
            let [x, y, z] = row[j];
            let (of_a, from_a) = alone(1, [x + word(i), y, z + word(i)]);
            let (of_b, from_b) = opens(j, row[j - 1]);
            row[j] = [pair + same, of_a, of_b];
            way[i * wide + j] = of_pair | from_a << 2 | from_b << 4;
        }
    }
    let (mut i, mut j) = (a.len(), b.len());
    let mut at = best(row[j]).1;
    while i > 0 || j > 0 {
        let before = way[i * wide + j] >> (2 * at) & 3;
        match at {
            0 => {
                (i, j) = (i - 1, j - 1);
                out[from.1 + j] = Some((from.0 + i, a[i] == b[j]));
            }
            1 => i -= 1,
            _ => j -= 1,
        }
        at = before;
    }
}

/// The script's words, and which piece of it each belongs to: a sentence, a line, what stands in brackets.
fn pieces(script: &str, language: &str) -> Vec<(String, usize)> {
    let mut out = vec![];
    let mut piece = 0;
    for line in script.lines() {
        let mut open = false;
        for w in breaks::words(line, language) {
            // the space behind a word is the writer's own where words have none between them
            let w = match breaks::unspaced(language) {
                true => w.trim_start(),
                false => w.trim(),
            };
            if w.is_empty() {
                continue;
            }
            if !open && w.starts_with(['(', '[', '（', '［', '【', '〔']) {
                open = true;
                piece += 1;
            }
            out.push((w.to_string(), piece));
            let bare = w
                .trim_end()
                .trim_end_matches(['"', '\'', '”', '’', '」', '』']);
            let closes = bare.contains([')', ']', '）', '］', '】', '〕']);
            if open && closes || bare.ends_with(['.', '!', '?', '…', '。', '！', '？', '｡'])
            {
                open = open && !closes;
                piece += 1;
            }
        }
        piece += 1;
    }
    out
}

/// How often these words say "not": a caption without it says the opposite. What is not in the table is named
/// with the other words that were left out, only not as what it is.
fn negations(words: &[&str], language: &str) -> usize {
    let list: &[&str] = match language.split(['-', '_']).next().unwrap_or("") {
        "en" => &[
            "not", "no", "never", "none", "nobody", "nothing", "neither", "nor", "without",
            "cannot",
        ],
        "es" => &[
            "no", "nunca", "jamás", "nada", "nadie", "sin", "ni", "tampoco",
        ],
        "pt" => &["não", "nunca", "nada", "ninguém", "sem", "nem"],
        "fr" => &["pas", "jamais", "rien", "sans", "aucun", "aucune"],
        "de" => &[
            "nicht", "kein", "keine", "keinen", "keiner", "keinem", "nie", "niemals", "ohne",
        ],
        "it" => &["non", "mai", "senza", "nessuno", "niente"],
        "nl" => &["niet", "geen", "nooit", "zonder"],
        "ru" => &["не", "нет", "никогда", "без"],
        "ko" => &["안", "못", "않", "없", "아니"],
        "zh" | "yue" => &[
            "不", "没", "沒", "未", "别", "別", "无", "無", "非", "勿", "莫",
        ],
        "ja" => &[
            "ない",
            "無い",
            "なかった",
            "なく",
            "無く",
            "なけれ",
            "ません",
            "ずに",
        ],
        _ => &[],
    };
    if breaks::unspaced(language) || language.starts_with("ko") {
        let all: String = words.concat();
        return list.iter().map(|n| all.matches(n).count()).sum();
    }
    let not = |w: &&&str| {
        let w = w.to_lowercase().replace('’', "'");
        let w = w.trim_matches(|c: char| !c.is_alphanumeric());
        list.contains(&w) || w.ends_with("n't")
    };
    words.iter().filter(not).count()
}

/// Whether the two can be the same said aloud though they share no letter: a number and its words, signs and
/// the kana they are read as. A heading or something in brackets is not read aloud.
fn read_as(written: &str, heard: &str) -> bool {
    let (w, h) = (letters(written), letters(heard));
    if w.is_empty()
        || h.is_empty()
        || written
            .trim_start()
            .starts_with(['#', '(', '[', '（', '［', '【', '〔'])
    {
        return false;
    }
    let digits = w.iter().filter(|c| c.is_numeric()).count();
    let number =
        digits * 2 >= w.len() && !h.iter().any(|c| c.is_numeric()) && h.len() <= digits * 12;
    let han = |c: &char| matches!(*c, '\u{3400}'..='\u{9fff}' | '々');
    let kana = |c: &char| matches!(*c, '\u{3041}'..='\u{30ff}');
    let signs = w.iter().filter(|c| han(c)).count();
    let sounds =
        h.iter().all(kana) && signs > 0 && (w.len()..=w.len() + signs * 3).contains(&h.len());
    number || sounds
}

/// A word with its time; one with a space in it, a dash behind it, as the two that are drawn.
pub fn apart(w: &Word) -> Vec<(f64, f64, String)> {
    let parts: Vec<&str> = w.text.split_whitespace().collect();
    let all = parts
        .iter()
        .map(|p| p.chars().count())
        .sum::<usize>()
        .max(1) as f64;
    let mut at = w.start;
    let time = |p: &&str| {
        let from = at;
        at += (w.end - w.start) * p.chars().count() as f64 / all;
        (from, at, p.to_string())
    };
    parts.iter().map(time).collect()
}

/// A run of words without a time of their own shares out what there is between its neighbours, by letters;
/// where that is nothing, the neighbour before (or behind) gives some of its own.
fn filled(mut words: Vec<(Word, usize, bool)>) -> Vec<Word> {
    let long = |w: &(Word, usize, bool)| w.1.max(1) as f64;
    let mut i = 0;
    while i < words.len() {
        if words[i].2 {
            i += 1;
            continue;
        }
        let mut end = i;
        while end < words.len() && !words[end].2 {
            end += 1;
        }
        let needed = words[i..end].iter().map(long).sum::<f64>() * 0.06;
        let after = words.get(end).map(|w| w.0.start);
        let before = i.checked_sub(1).map(|b| words[b].0.end);
        let (mut a, mut b) = match (before, after) {
            (Some(x), Some(y)) => (x, y.max(x)),
            (Some(x), None) => (x, x + needed),
            (None, Some(y)) => ((y - needed).max(0.0), y),
            (None, None) => (0.0, needed),
        };
        let (mut first, mut last) = (i, end);
        if b - a < needed {
            if before.is_some() {
                first = i - 1;
                a = words[first].0.start;
            } else if end < words.len() {
                last = end + 1;
                b = words[end].0.end;
            }
        } else {
            // said without a pause: not spread over a long silence
            b = b.min(a + needed * 3.0);
        }
        let each = (b - a) / words[first..last].iter().map(long).sum::<f64>();
        let mut at = a;
        for w in &mut words[first..last] {
            (w.0.start, w.0.end) = (at, at + long(w) * each);
            at = w.0.end;
            w.2 = true;
        }
        i = end;
    }
    words.into_iter().map(|w| w.0).collect()
}

/// The marks a word ends with.
fn marks(text: &str) -> &str {
    let bare = text.trim_end_matches(|c: char| !c.is_alphanumeric());
    &text[bare.len()..]
}

fn in_order(x: (f64, usize), y: (f64, usize)) -> std::cmp::Ordering {
    x.0.total_cmp(&y.0).then(x.1.cmp(&y.1))
}

fn only_heard(at: usize, w: &Word, shown: bool, why: &'static str) -> Row {
    let text = w.text.trim().to_string();
    Row {
        at,
        start: w.start,
        end: w.end,
        caption: if shown { text.clone() } else { String::new() },
        heard: text,
        script: String::new(),
        why,
    }
}

/// A piece of the script, the words that were heard of it (the first and the last), and its word in the captions.
type Piece<'a> = (&'a str, Option<(usize, usize)>, Option<usize>);

/// The words of the script beside what was heard of them. Those that share a word are in one row.
fn in_both(
    heard: &[Word],
    free: &[bool],
    words: &[Word],
    gap: &str,
    pieces: Vec<Piece>,
) -> Vec<Row> {
    let mut groups: Vec<(Vec<Piece>, Option<(usize, usize)>)> = vec![];
    for p in pieces {
        let (_, its, shows) = p;
        let sign = letters(p.0).is_empty();
        match groups.last_mut() {
            Some((all, _)) if sign && shows == all[all.len() - 1].2 => {
                all.push(p);
            }
            Some((all, Some(whole))) if its.is_some_and(|i| i.0 <= whole.1) => {
                whole.1 = whole.1.max(its.map_or(0, |i| i.1));
                all.push(p);
            }
            _ => groups.push((vec![p], its)),
        }
    }
    let mut rows: Vec<Row> = vec![];
    for (all, whole) in groups {
        let join = |words: Vec<&str>| {
            let words: Vec<&str> = words.iter().map(|w| w.trim()).collect();
            words.join(gap)
        };
        let script = join(all.iter().map(|p| p.0).collect());
        let mut its: Vec<usize> = all.iter().filter_map(|p| p.2).collect();
        its.dedup();
        let caption = join(its.iter().map(|n| words[*n].text.as_str()).collect());
        let sound: Vec<&Word> = whole
            .map(|(a, b)| (a..=b).filter(|n| !free[*n]).map(|n| &heard[n]).collect())
            .unwrap_or_default();
        let sound_text = join(sound.iter().map(|w| w.text.as_str()).collect());
        let before = rows.last().map_or(0.0, |r| r.end);
        let (start, end) = match (&sound[..], &its[..]) {
            ([a, ..], _) => (a.start, sound.iter().map(|w| w.end).fold(a.end, f64::max)),
            (_, [a, ..]) => (words[*a].start, words[its[its.len() - 1]].end),
            _ => (before, before),
        };
        let why = match (sound.is_empty(), its.is_empty()) {
            (_, true) => "not_said",
            (true, false) => "not_heard",
            _ if letters(&sound_text) == letters(&script) => "same",
            _ if letters(&sound_text) == letters(&caption) => "as_heard",
            _ => "as_written",
        };
        let at = whole.map(|w| w.0).or(rows.last().map(|r| r.at));
        rows.push(Row {
            at: at.unwrap_or(0),
            start,
            end,
            heard: sound_text,
            script,
            caption,
            why,
        });
    }
    rows
}

/// `script` at the times of `heard`. `spoken_only`: every word nobody said is left out, however few they are.
pub fn spelled(heard: &[Word], script: &str, language: &str, spoken_only: bool) -> Spelled {
    // an um is no word of the script, wrongly heard, unless the script has it
    let ums = crate::heard::ums(language);
    let whole = |t: &str| letters(t).iter().collect::<String>();
    let its: Vec<String> = pieces(script, language)
        .iter()
        .map(|p| whole(&p.0))
        .collect();
    let is_um = |w: &&Word| {
        let w = whole(&w.text);
        ums.contains(&w.as_str()) && !its.contains(&w)
    };
    let (out, rest): (Vec<_>, Vec<_>) = heard.iter().enumerate().partition(|w| is_um(&w.1));
    let (at, rest): (Vec<usize>, Vec<Word>) = rest.into_iter().map(|w| (w.0, w.1.clone())).unzip();
    let mut all = beside_each_other(&rest, script, language, spoken_only);
    for r in &mut all.rows {
        r.at = at.get(r.at).copied().unwrap_or(0);
    }
    all.rows.extend(
        out.into_iter()
            .map(|w| only_heard(w.0, w.1, false, "hesitation")),
    );
    all.rows
        .sort_by(|x, y| in_order((x.start, x.at), (y.start, y.at)));
    all
}

fn beside_each_other(heard: &[Word], script: &str, language: &str, spoken_only: bool) -> Spelled {
    // every letter that was heard: whose it is, and its share of that word's time
    let (mut a, mut of_a) = (vec![], vec![]);
    for (n, w) in heard.iter().enumerate() {
        let its = letters(&w.text);
        let each = (w.end - w.start) / its.len().max(1) as f64;
        for (i, c) in its.into_iter().enumerate() {
            a.push(c);
            of_a.push((
                n,
                w.start + i as f64 * each,
                w.start + (i + 1) as f64 * each,
            ));
        }
    }
    let mut pieces = pieces(script, language);
    let (mut b, mut spans) = (vec![], vec![]);
    for (w, _) in &pieces {
        let from = b.len();
        b.extend(letters(w));
        spans.push(from..b.len());
    }
    let mut met = vec![None; b.len()];
    let mut begins = vec![false; b.len()];
    let mut last = None;
    for ((_, p), span) in pieces.iter().zip(&spans) {
        if !span.is_empty() && last.replace(*p) != Some(*p) {
            begins[span.start] = true;
        }
    }
    let first = |i: usize| i == 0 || of_a[i].0 != of_a[i - 1].0;
    let words_begin: Vec<bool> = (0..a.len()).map(first).collect();
    beside(&a, &b, (0, 0), (&words_begin, &begins), &mut met);

    // a piece of which next to nothing was heard was not said
    let count = pieces.last().map_or(0, |p| p.1 + 1);
    let mut each = vec![(0usize, 0usize); count];
    for ((_, p), span) in pieces.iter().zip(&spans) {
        each[*p].0 += met[span.clone()]
            .iter()
            .filter(|m| matches!(m, Some((_, true))))
            .count();
        each[*p].1 += span.len();
    }
    // letters of an alphabet meet by chance far more often than the signs of Chinese or Japanese
    let least = if breaks::unspaced(language) { 0.2 } else { 0.5 };
    let said = |p: usize| each[p].1 > 0 && each[p].0 as f64 >= least * each[p].1 as f64;
    // whose letters are left: the words nobody has a use for so far
    let mut free: Vec<bool> = heard.iter().map(|w| !letters(&w.text).is_empty()).collect();
    // where each piece is in what was heard: its first and its last word
    let mut place: Vec<Option<(usize, usize)>> = vec![None; count];
    for ((_, p), span) in pieces.iter().zip(&spans).filter(|x| said(x.0.1)) {
        for (i, _) in met[span.clone()].iter().flatten() {
            let n = of_a[*i].0;
            free[n] = false;
            place[*p] = Some(place[*p].map_or((n, n), |(x, y)| (x.min(n), y.max(n))));
        }
    }
    // What stands in the place of a piece that was not met. `$99` and "ninety-nine dollars" have no letter in
    // common, nor have signs and the sounds they are read as: there the script is believed.
    let mut instead: Vec<Option<(usize, usize)>> = vec![None; count];
    let gone: Vec<usize> = (0..count).filter(|p| each[*p].1 > 0 && !said(*p)).collect();
    for p in &gone {
        let before = place[..*p].iter().rev().flatten().next();
        let after = place[*p..].iter().flatten().next();
        let (from, to) = (
            before.map_or(0, |x| x.1 + 1),
            after.map_or(heard.len(), |x| x.0),
        );
        let run = from..to.max(from);
        let alone = place[..*p]
            .iter()
            .rev()
            .zip((0..*p).rev())
            .find(|x| each[x.1].1 > 0);
        let next = (*p + 1..count).find(|n| each[*n].1 > 0);
        let alone = alone.is_none_or(|x| x.0.is_some()) && next.is_none_or(|n| place[n].is_some());
        let its = pieces.iter().filter(|w| w.1 == *p);
        let its: String = its.map(|w| w.0.as_str()).collect();
        let sound: String = heard[run.clone()].iter().map(|w| w.text.as_str()).collect();
        if alone && run.clone().all(|n| free[n]) && !run.is_empty() && read_as(&its, &sound) {
            instead[*p] = Some((from, to - 1));
            free[run].fill(false);
        }
    }

    // nor was a part of a sentence of which nothing was heard, the rest of it or not
    let met_by = |n: usize| met[spans[n].clone()].iter().flatten().count();
    let mut skipped = vec![false; pieces.len()];
    let mut denied = vec![false; pieces.len()]; // a "not" that is only in the script
    let mut n = 0;
    while n < pieces.len() {
        let of = pieces[n].1;
        let silent = |m: &usize| {
            pieces[*m].1 == of && (spans[*m].is_empty() || met_by(*m) * 3 < spans[*m].len())
        };
        let end = (n..pieces.len())
            .find(|m| !silent(m))
            .unwrap_or(pieces.len());
        let words = (n..end).filter(|m| !spans[*m].is_empty()).count();
        let letters: usize = spans[n..end].iter().map(|s| s.len()).sum();
        let enough = match breaks::unspaced(language) {
            true => letters >= SKIPPED.1,
            false => words >= SKIPPED.0,
        };
        // A word that was heard between the neighbours and is in nobody's place is this one, heard wrongly.
        let misheard = || {
            let whose = |m: usize| met[spans[m].clone()].iter().flatten().map(|x| of_a[x.0].0);
            let from = (0..n).filter(|m| said(pieces[*m].1)).flat_map(whose).max();
            let to = (end..pieces.len())
                .filter(|m| said(pieces[*m].1))
                .flat_map(whose)
                .min();
            let to = to.unwrap_or(heard.len());
            (from.map_or(0, |x| x + 1)..to).any(|w| free[w])
        };
        if said(of) && enough {
            skipped[n..end].fill(true);
        } else if said(of) && words > 0 && !misheard() {
            skipped[n..end].fill(spoken_only);
            // a caption with a "not" nobody said tells whoever reads it the opposite
            for m in (n..end).filter(|m| negations(&[pieces[*m].0.as_str()], language) > 0) {
                (skipped[m], denied[m]) = (true, true);
            }
        }
        n = end.max(n + 1);
    }

    // a number read out in the middle of a sentence, which shares no letter with what was heard of it
    let mut read: Vec<Option<(usize, usize)>> = vec![None; pieces.len()];
    for n in 0..pieces.len() {
        let whose = |m: usize| {
            let same = met[spans[m].clone()].iter().flatten().filter(|x| x.1);
            same.map(|x| of_a[x.0].0)
        };
        if !said(pieces[n].1) || skipped[n] || whose(n).next().is_some() {
            continue;
        }
        let from = (0..n).rev().find(|m| !spans[*m].is_empty());
        let to = (n + 1..pieces.len()).find(|m| !spans[*m].is_empty());
        let (from, to) = (from.map(|m| whose(m).max()), to.map(|m| whose(m).min()));
        let (Some(from), Some(to)) = (
            from.map_or(Some(0), |x| x.map(|x| x + 1)),
            to.unwrap_or(Some(heard.len())),
        ) else {
            continue;
        };
        if from < to {
            let sound: String = heard[from..to].iter().map(|w| w.text.as_str()).collect();
            if read_as(&pieces[n].0, &sound) {
                read[n] = Some((from, to - 1));
                free[from..to].fill(false);
            }
        }
    }

    // in Chinese it is one sign of a word, and the rest of the word was said
    let written: Vec<String> = pieces.iter().map(|w| w.0.clone()).collect();
    let mut lost: Vec<String> = vec![String::new(); pieces.len()];
    if matches!(language.split(['-', '_']).next(), Some("zh" | "yue")) {
        for n in 0..pieces.len() {
            if !said(pieces[n].1) || skipped[n] || read[n].is_some() {
                continue;
            }
            let (mut at, mut kept) = (spans[n].start, String::new());
            for c in written[n].chars() {
                let its = letters(&c.to_string()).len();
                let heard = met[at..at + its].iter().any(|m| m.is_some());
                at += its;
                match its == 1 && !heard && negations(&[&c.to_string()], language) > 0 {
                    true => lost[n].push(c),
                    false => kept.push(c),
                }
            }
            // none of the word was heard: another one may stand in its place
            if letters(&kept).is_empty() || met_by(n) == 0 {
                lost[n].clear();
            } else {
                pieces[n].0 = kept;
            }
        }
    }

    let mut unsaid: Vec<String> = vec![];
    let mut last = None;
    let mut words: Vec<(Word, usize, bool)> = vec![];
    let mut whose = vec![]; // the word that was heard each of them stands for, or the one before it
    let gap = if breaks::unspaced(language) { "" } else { " " };
    let mut unbroken = false; // the word before this one was not said either
    let mut shows = vec![None; pieces.len()]; // the word of the captions each piece is in
    let mut behind = 0; // letters of a piece that came before, for one that has its time as a whole
    for (n, (((text, p), span), read)) in pieces.iter().zip(&spans).zip(&read).enumerate() {
        if skipped[n] || gone.contains(p) && instead[*p].is_none() {
            match unsaid.last_mut().filter(|_| unbroken && last == Some(*p)) {
                Some(u) => *u = format!("{u}{gap}{text}"),
                None => unsaid.push(text.clone()),
            }
            // the sentence ends with the word before it then
            if let Some((w, ..)) = words
                .last_mut()
                .filter(|_| (spoken_only || denied[n]) && last == Some(*p))
            {
                let (here, there) = (marks(text.trim_end()), marks(w.text.trim_end()));
                if here.contains(['.', '!', '?', '…', '。', '！', '？', '｡']) {
                    let bare = w.text.trim_end().len() - there.len();
                    w.text = format!("{}{here}", &w.text[..bare]);
                }
            }
            (last, unbroken) = (Some(*p), true);
            continue;
        }
        if span.is_empty() {
            // a dash, a quotation mark: it belongs to the word before it
            if let Some((w, ..)) = words.last_mut() {
                w.text = format!("{}{gap}{text}", w.text);
                shows[n] = Some(words.len() - 1);
            }
            continue;
        }
        unbroken = false;
        if !lost[n].is_empty() {
            unsaid.push(lost[n].clone());
        }
        let time = match instead[*p] {
            Some((x, y)) => {
                behind = if last == Some(*p) { behind } else { 0 };
                let each = (heard[y].end - heard[x].start) / each[*p].1 as f64;
                let at = heard[x].start + behind as f64 * each;
                behind += span.len();
                Some((at, at + span.len() as f64 * each))
            }
            None if read.is_some() => read.map(|(x, y)| (heard[x].start, heard[y].end)),
            None => {
                let mut its = met[span.clone()].iter().flatten().map(|m| m.0);
                let first = its.next();
                first.map(|x| (of_a[x].1, of_a[its.next_back().unwrap_or(x)].2))
            }
        };
        last = Some(*p);
        let its = met[span.clone()].iter().flatten().map(|m| of_a[m.0].0);
        let its = instead[*p].map(|x| x.0).or(read.map(|x| x.0)).or(its.min());
        whose.push(its.unwrap_or(whose.last().copied().unwrap_or(0)));
        let (start, end) = time.unwrap_or_default();
        let word = Word {
            text: text.clone(),
            start,
            end,
            sure: 1.0,
        };
        shows[n] = Some(words.len());
        words.push((word, span.len(), time.is_some()));
    }
    for u in &mut unsaid {
        u.truncate(u.trim_end().len());
    }
    let words = filled(words);
    let mut rows = in_both(
        heard,
        &free,
        &words,
        gap,
        (0..pieces.len())
            .map(|n| {
                let p = pieces[n].1;
                let its = met[spans[n].clone()].iter().flatten().map(|m| of_a[m.0].0);
                let met = its.clone().min().zip(its.max());
                let gone = skipped[n] || gone.contains(&p) && instead[p].is_none();
                let heard = instead[p].or(read[n]).or(met).filter(|_| !gone);
                (written[n].as_str(), heard, shows[n])
            })
            .collect(),
    );

    let mut words: Vec<(usize, Word)> = whose.into_iter().zip(words).collect();

    // what was said between the lines
    let mut added = vec![];
    let mut besides = vec![false; heard.len()]; // in none of the script's words, and news
    let mut i = 0;
    while i < heard.len() {
        let to = (i..heard.len()).find(|n| !free[*n]).unwrap_or(heard.len());
        if to > i {
            let run: Vec<&Word> = heard[i..to].iter().collect();
            let from = run.first().map_or(0.0, |w| w.start);
            let end = run.last().map_or(0.0, |w| w.end);
            let bare = |w: &Word| letters(&w.text);
            // said twice, as one does who starts again
            let same = |x: &[Word]| {
                x.len() == run.len() && x.iter().zip(&run).all(|(x, y)| bare(x) == bare(y))
            };
            let again = same(&heard[to..heard.len().min(to + run.len())])
                || i.checked_sub(run.len()).is_some_and(|n| same(&heard[n..i]));
            if again {
                rows.extend((i..to).map(|n| only_heard(n, &heard[n], false, "said_twice")));
            }
            if !again {
                let text: Vec<&str> = run.iter().map(|w| w.text.trim()).collect();
                let not = negations(&text, language) > 0;
                let shown = end - from >= ADDED.0 || run.len() >= ADDED.1 || not;
                besides[i..to].fill(true);
                added.push(Added {
                    start: from,
                    end,
                    text: text.join(gap),
                    shown,
                });
                rows.extend((i..to).map(|n| only_heard(n, &heard[n], shown, "not_in_script")));
                if shown {
                    words.extend((i..to).map(|n| (n, heard[n].clone())));
                }
            }
        }
        i = to + 1;
    }
    words.sort_by(|x, y| in_order((x.1.start, x.0), (y.1.start, y.0)));
    let mut words: Vec<Word> = words.into_iter().map(|w| w.1).collect();
    for i in 1..words.len() {
        let before = words[i - 1].end;
        if words[i].start < before {
            words[i - 1].end = words[i].start.max(words[i - 1].start);
        }
    }
    // letters that met by chance in what was not said do not count
    let same = (0..count).filter(|p| said(*p)).map(|p| each[p].0);
    let same = same.sum::<usize>() as f64;
    // one side says "not" and the other does not
    let mut opposite = vec![];
    for p in (0..count).filter(|p| said(*p)) {
        let Some((from, to)) = place[p] else { continue };
        let heard: Vec<(&Word, bool)> = (from..=to)
            .filter(|n| !free[*n] || besides[*n])
            .map(|n| (&heard[n], besides[n]))
            .collect();
        let its = |with: &dyn Fn(usize) -> bool| -> Vec<usize> {
            let its = (0..pieces.len()).filter(|n| pieces[*n].1 == p && with(*n));
            its.collect()
        };
        let shown: Vec<&str> = its(&|n| !skipped[n])
            .into_iter()
            .map(|n| pieces[n].0.as_str())
            .collect();
        let its: Vec<&str> = its(&|n| !skipped[n] || denied[n])
            .into_iter()
            .map(|n| written[n].as_str())
            .collect();
        let sound: Vec<&str> = heard.iter().map(|w| w.0.text.as_str()).collect();
        let nots = negations(&sound, language);
        if negations(&its, language) != nots {
            let more: Vec<&str> = heard
                .iter()
                .filter(|w| w.1)
                .map(|w| w.0.text.as_str())
                .collect();
            let shown = negations(&shown, language) + negations(&more, language);
            let line = |words: &[&str]| {
                let words: Vec<&str> = words.iter().map(|w| w.trim()).collect();
                words.join(gap)
            };
            opposite.push(Opposite {
                start: heard[0].0.start,
                end: heard[heard.len() - 1].0.end,
                script: line(&its),
                heard: line(&sound),
                as_heard: shown == nots,
            });
        }
    }

    Spelled {
        rows,
        words,
        unsaid,
        added,
        opposite,
        heard: same / b.len().max(1) as f64,
        written: same / a.len().max(1) as f64,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A word every half second, 0.4 s long.
    fn said(text: &str) -> Vec<Word> {
        let word = |(i, w): (usize, &str)| Word {
            text: w.into(),
            start: i as f64 * 0.5,
            end: i as f64 * 0.5 + 0.4,
            sure: 1.0,
        };
        text.split(' ').enumerate().map(word).collect()
    }

    #[test]
    fn a_single_word_nobody_said_goes_when_asked() {
        let text = |s: &Spelled| {
            let all: Vec<&str> = s.words.iter().map(|w| w.text.as_str()).collect();
            all.join(" ")
        };
        let heard = said("my fellow Americans ask not what you can do");
        let script = "My dear fellow Americans, ask not really what you can actually do today!";
        let s = spelled(&heard, script, "en", true);
        assert_eq!(text(&s), "My fellow Americans, ask not what you can do!");
        assert_eq!(s.unsaid, ["dear", "really", "actually", "today!"]);
        let times = |s: &Spelled| s.words.iter().map(|w| w.start).collect::<Vec<_>>();
        assert_eq!(times(&s), heard.iter().map(|w| w.start).collect::<Vec<_>>());
        // the script decides otherwise
        let s = spelled(&heard, script, "en", false);
        assert_eq!(text(&s), script);
        // heard wrongly is not unsaid: another word stands in its place, or a number in words
        for (heard, script) in [
            ("we met bob yesterday", "We met Xiu yesterday."),
            ("it is ninety nine dollars today", "It is $99 today."),
            ("they where going home", "They were going home."),
        ] {
            let s = spelled(&said(heard), script, "en", true);
            assert!(
                s.unsaid.is_empty() && text(&s).contains(script),
                "{:?} {}",
                s.unsaid,
                text(&s)
            );
        }
        let heard = said("今日 は カメラ を 試し ます");
        let s = spelled(&heard, "今日は新しいカメラを試します。", "ja", true);
        assert_eq!(
            s.words.iter().map(|w| w.text.as_str()).collect::<String>(),
            "今日はカメラを試します。"
        );
        assert_eq!(s.unsaid.concat(), "新しい");
    }

    fn text(s: &Spelled) -> String {
        let all: Vec<&str> = s.words.iter().map(|w| w.text.as_str()).collect();
        all.join(" ")
    }

    #[test]
    fn the_script_spells_and_the_sound_times() {
        let heard = said("we met Mona lease a in Parris yesterday");
        let s = spelled(
            &heard,
            "We met Mona Lisa, in Paris -- yesterday!",
            "en",
            false,
        );
        assert_eq!(text(&s), "We met Mona Lisa, in Paris -- yesterday!");
        let at = |t: &str| {
            s.words
                .iter()
                .find(|w| w.text.starts_with(t))
                .unwrap()
                .start
        };
        assert_eq!((at("We"), at("Mona"), at("Lisa")), (0.0, 1.0, 1.5));
        assert_eq!((at("in"), at("Paris"), at("yesterday")), (2.5, 3.0, 3.5));
        assert!(s.unsaid.is_empty() && s.added.is_empty());
    }

    #[test]
    fn what_nobody_said_is_left_out_and_named() {
        let heard = said("welcome back everyone today we bake bread");
        let script = "# Episode 4\n(waves at the camera)\nWelcome back, everyone.\nBuy our new knife set.\nToday we bake bread.";
        let s = spelled(&heard, script, "en", false);
        assert_eq!(text(&s), "Welcome back, everyone. Today we bake bread.");
        assert_eq!(
            s.unsaid,
            [
                "# Episode 4",
                "(waves at the camera)",
                "Buy our new knife set."
            ]
        );
    }

    #[test]
    fn what_was_said_besides_keeps_its_caption() {
        let heard = said("um welcome back oh look the cat jumped up today we bake");
        let s = spelled(&heard, "Welcome back. Today we bake.", "en", false);
        assert_eq!(
            text(&s),
            "Welcome back. oh look the cat jumped up Today we bake."
        );
        let more = &s.added[0];
        assert_eq!((more.start, more.end, more.shown), (1.5, 4.4, true));
        assert_eq!(
            (s.added.len(), more.text.as_str()),
            (1, "oh look the cat jumped up")
        );
    }

    #[test]
    fn the_rest_of_a_sentence_that_nobody_said_is_left_out_too() {
        let heard = said("welcome back everyone today we bake bread");
        let script = "Welcome back everyone today we bake bread and buy a knife.";
        let s = spelled(&heard, script, "en", false);
        assert_eq!(text(&s), "Welcome back everyone today we bake bread");
        assert_eq!(s.unsaid, ["and buy a knife."]);
        assert_eq!(s.words[6].end, heard[6].end);
        let s = spelled(
            &said("今日は パンを 焼きます"),
            "今日は新しい道具を買ってパンを焼きます。",
            "ja",
            false,
        );
        let all: String = s.words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(
            (all.as_str(), s.unsaid.len()),
            ("今日はパンを焼きます。", 1)
        );
    }

    #[test]
    fn two_words_the_script_does_not_have_are_kept() {
        let heard = said("welcome back everyone thank you today we we bake um bread");
        let s = spelled(
            &heard,
            "Welcome back everyone. Today we bake bread.",
            "en",
            false,
        );
        assert_eq!(
            text(&s),
            "Welcome back everyone. thank you Today we bake bread."
        );
        assert_eq!(s.added.len(), 1);
        let more = &s.added[0];
        assert_eq!(
            (more.start, more.end, more.text.as_str(), more.shown),
            (1.5, 2.4, "thank you", true)
        );
    }

    #[test]
    fn the_same_line_a_thousand_times_is_followed_past_a_word_that_is_missing() {
        let script = "red blue green yellow.\n".repeat(1000);
        let mut heard = said("red blue green yellow ".repeat(1000).trim_end());
        heard.remove(400);
        let s = spelled(&heard, &script, "en", false);
        assert!(
            s.heard > 0.99 && s.written > 0.99,
            "{} {}",
            s.heard,
            s.written
        );
    }

    #[test]
    fn words_that_were_swallowed_still_have_room() {
        let s = spelled(&said("I go home"), "I am going to go home", "en", false);
        assert!(s.words.iter().all(|w| w.end > w.start), "{:?}", s.words);
        assert!(s.words.windows(2).all(|w| w[0].end <= w[1].start + 1e-9));
    }

    #[test]
    fn japanese_with_other_signs_for_the_same_sound() {
        let mut heard = said("きょうは 新しい カメラ お ためし ます");
        heard[3].text = "を".into();
        let s = spelled(&heard, "今日は、新しいカメラを試します。", "ja", false);
        let all: String = s.words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(all, "今日は、新しいカメラを試します。");
        let at = s
            .words
            .iter()
            .find(|w| w.text.starts_with("新しい"))
            .unwrap();
        assert_eq!(at.start, 0.5);
        assert!(s.unsaid.is_empty());
    }

    #[test]
    fn a_title_that_says_the_same_is_not_what_was_said() {
        let heard = said("how to bake bread at home");
        let s = spelled(
            &heard,
            "# How to bake bread\nHow to bake bread at home.",
            "en",
            false,
        );
        assert_eq!(text(&s), "How to bake bread at home.");
        assert_eq!((s.words[0].start, s.unsaid.len()), (0.0, 1));
    }

    #[test]
    fn a_number_and_what_it_is_read_as() {
        let heard = said("how much is it ninety-nine dollars order today");
        let s = spelled(&heard, "How much is it?\n$99.\nOrder today.", "en", false);
        assert_eq!(text(&s), "How much is it? $99. Order today.");
        assert_eq!((s.words[4].start, s.words[4].end), (2.0, 2.9));
        let s = spelled(
            &said("みなさん かんぱい ありがとう"),
            "みなさん。\n乾杯！\nありがとう。",
            "ja",
            false,
        );
        assert!(s.unsaid.is_empty(), "{:?}", s.unsaid);
        let at: Vec<_> = s
            .words
            .iter()
            .filter(|w| "乾杯！".contains(w.text.as_str()))
            .collect();
        let end = at[at.len() - 1].end;
        assert!(
            at[0].start == 0.5 && (end - 0.9).abs() < 1e-9,
            "{:?}",
            s.words
        );
        // something else in that place is heard, and the script's line is not
        let heard = said("how much is it nobody knows order today");
        let s = spelled(
            &heard,
            "How much is it?\nBuy a knife.\nOrder today.",
            "en",
            false,
        );
        assert_eq!(text(&s), "How much is it? nobody knows Order today.");
        assert_eq!((s.unsaid.len(), s.added.len()), (1, 1));
    }

    #[test]
    fn a_space_the_writer_left_stays() {
        let line = "新しい iPhone を買った。Hello, world";
        let s = spelled(
            &said("新しい iphone を 買った hello world"),
            line,
            "ja",
            false,
        );
        let all: String = s.words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(all, line);
        let w = Word {
            text: "Paris --".into(),
            start: 1.0,
            end: 2.4,
            sure: 1.0,
        };
        let parts = apart(&w);
        assert_eq!(
            (parts.len(), parts[0].1, parts[1].2.as_str()),
            (2, parts[1].0, "--")
        );
    }

    #[test]
    fn another_text_is_not_this_script() {
        let heard = said("ask not what your country can do for you ask what you can do for it");
        let other =
            "The recipe needs two eggs and a cup of flour. Mix it well and bake for an hour.";
        let s = spelled(&heard, other, "en", false);
        assert_eq!((s.heard, s.written), (0.0, 0.0));
        // a clip of a long speech: little of the script, all of what was heard
        let s = spelled(
            &heard[..9],
            &format!("{other} Ask not what your country can do for you."),
            "en",
            false,
        );
        assert!(s.heard < 0.5 && s.written > 0.99);
    }

    #[test]
    fn an_hour_is_laid_side_by_side() {
        let words = [
            "river", "stone", "cloud", "maple", "ember", "violet", "harbor", "signal",
        ];
        let mut n = 7u64;
        let mut all = vec![];
        for _ in 0..9000 {
            n = n
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            all.push(words[(n >> 33) as usize % 8]);
        }
        let script = all.join(" ");
        let mut heard = said(&script);
        heard.remove(4000);
        let s = spelled(&heard, &script, "en", false);
        assert_eq!(s.words.len(), 9000);
        assert_eq!(s.words[8999].start, 4499.5);
        assert!(s.heard > 0.99);
    }
}
