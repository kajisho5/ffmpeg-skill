//! `--script`: captions spelled as in the script that was read out, at the times at which it is heard. What
//! the speech model hears is right about when and often wrong about names and spelling, the script the other
//! way round: the letters of both are laid side by side, and every word of the script takes the time of the
//! letters it meets.

use crate::heard::Word;
use editing::breaks;
use pinyin::ToPinyin;
use std::collections::HashMap;
use std::ops::{Range, RangeInclusive};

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
    /// The same with the spaces a text without spaces between its words has all the same.
    written: String,
    /// Which of the words that were heard these are.
    its: Vec<usize>,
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

impl Spelled {
    /// For each of the `count` words that were heard, what the captions write in its place. What the script has and
    /// nobody heard, as far as it is written, goes with the word before it.
    pub fn in_place(&self, count: usize, language: &str) -> Vec<String> {
        let gap = if breaks::unspaced(language) { "" } else { " " };
        let mut out = vec![String::new(); count];
        let mut last: Option<usize> = None;
        let mut first = String::new();
        for r in self.rows.iter().filter(|r| !r.written.trim().is_empty()) {
            match (r.its.first(), last) {
                (Some(i), _) => {
                    out[*i] = format!("{}{}", std::mem::take(&mut first), r.written);
                    last = Some(*i);
                }
                (None, Some(i)) => out[i] = format!("{}{gap}{}", out[i], r.written),
                (None, None) => first = format!("{first}{}{gap}", r.written),
            }
        }
        out
    }

    /// The words that were heard which the script writes together with word `n`, itself among them.
    pub fn with(&self, n: usize) -> &[usize] {
        let row = self.rows.iter().find(|r| r.its.contains(&n));
        row.map_or(&[], |r| &r.its)
    }

    /// The words that were said again right after, one run for each time.
    pub fn takes(&self) -> Vec<Range<usize>> {
        let its = self.rows.iter().filter(|r| r.why == "said_twice");
        let mut all: Vec<usize> = its.flat_map(|r| r.its.clone()).collect();
        all.sort_unstable();
        let runs = all.chunk_by(|x, y| y - x == 1);
        runs.map(|run| run[0]..run[run.len() - 1] + 1).collect()
    }
}

/// How many words somebody says before they start again, at most.
const LONGEST: usize = 150;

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

/// All of one side's letters: where a word begins, or a piece, and how each sounds (0: nothing is known).
struct Side {
    begins: Vec<bool>,
    sounds: Vec<u32>,
}

/// How each Chinese sign is said, without its tone. The model often writes 識別 for 识别, or another sign of the
/// same sound: those belong together. Signs of any other language are not said like this.
fn sounds(of: &[char], language: &str) -> Vec<u32> {
    let chinese = matches!(language.split('-').next(), Some("zh" | "yue"));
    let one = |c: &char| {
        let said = c.to_pinyin().filter(|_| chinese)?.plain();
        Some(said.bytes().fold(0, |n, b| n * 31 + u32::from(b)))
    };
    of.iter().map(|c| one(c).unwrap_or(0)).collect()
}

/// For every letter of `b` the letter of `a` it stands for, and whether it is the same one. Of two equal ways
/// the one that leaves out whole words.
fn beside(
    a: &[char],
    b: &[char],
    from: (usize, usize),
    sides: (&Side, &Side),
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
                    sides,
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
                sides,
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
            beside(&a[i..to_a], &b[j..to_b], here, sides, out);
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
    // The same letter +8, another of the same sound +6, any other -4; a run of letters of one side only -8 and -4 for each, so that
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
    let word = |i: usize| i32::from(sides.0.begins[from.0 + i - 1]);
    let whole = |j: usize| i32::from(sides.1.begins[from.1 + j - 1]);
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
            let sound = sides.0.sounds[from.0 + i - 1];
            let same = match a[i - 1] == b[j - 1] {
                true => 8,
                false if sound != 0 && sound == sides.1.sounds[from.1 + j - 1] => 6,
                false => -4,
            };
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
fn pieces(script: &str, language: &str, numbers: bool) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = vec![];
    let mut piece = 0;
    for line in script.lines() {
        let mut open = false;
        let begin = out.len();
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
            let here = &out[begin..];
            let inside = here.len() > 1 && here[here.len() - 2].1 == here[here.len() - 1].1;
            match here.last() {
                Some(last) if numbered(&last.0, w) && (inside || numbers) => {
                    piece = last.1;
                    let last = out.len() - 1;
                    out[last].0 = format!("{} {w}", out[last].0);
                }
                _ => out.push((w.to_string(), piece)),
            }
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
    if !breaks::unspaced(language) {
        return out;
    }
    // ませ|ん and 特|别来 are one word each: half of it says something else
    let all: Vec<&str> = out.iter().map(|p| p.0.as_str()).collect();
    let (mut whole, others) = nots_and_others(&all, language);
    whole.extend(others);
    whole.retain(|(x, y)| x < y && out[*x].1 == out[*y].1);
    let mut joined: Vec<(String, usize)> = vec![];
    for (n, (text, piece)) in out.into_iter().enumerate() {
        match joined.last_mut() {
            Some(last) if whole.iter().any(|(x, y)| (x + 1..=*y).contains(&n)) => {
                last.0.push_str(&text);
            }
            _ => joined.push((text, piece)),
        }
    }
    joined
}

/// Whether "No." is read aloud somewhere, so that one at the beginning of a sentence is no answer either.
fn numbers(heard: &[Word]) -> bool {
    let is =
        |w: &Word| ["number", "numbers"].contains(&&*letters(&w.text).iter().collect::<String>());
    heard.iter().any(is)
}

/// "No. 5" in the middle of a sentence: the first is neither a "no" nor the end of one. "No. 20 years later" is.
fn numbered(word: &str, next: &str) -> bool {
    let next = next.trim_start_matches(|c: char| !c.is_alphanumeric());
    let word = word
        .trim()
        .trim_start_matches(|c: char| !c.is_alphanumeric());
    word.eq_ignore_ascii_case("no.") && next.starts_with(|c: char| c.is_numeric())
}

/// Where these words say "not", from which word to which: a caption without it says the opposite. What is not in
/// the table is named with the other words that were left out, only not as what it is.
fn nots(words: &[&str], language: &str) -> Vec<(usize, usize)> {
    nots_and_others(words, language).0
}

/// From which word to which.
type Places = Vec<(usize, usize)>;

/// And the words that only look as if they said it: 特别, 店内.
fn nots_and_others(words: &[&str], language: &str) -> (Places, Places) {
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
        "zh" | "yue" => &[
            "不", "没", "沒", "未", "别", "別", "无", "無", "非", "勿", "莫",
        ],
        "ja" => &[
            "ない",
            "無い",
            "なかっ",
            "なく",
            "無く",
            "なけれ",
            "ません",
            "ずに",
        ],
        _ => &[],
    };
    // the same signs in words that are no "not"
    let other: &[&str] = match language.split(['-', '_']).next().unwrap_or("") {
        "zh" | "yue" => &[
            "非常",
            "非洲",
            "除非",
            "特别",
            "特別",
            "分别",
            "分別",
            "区别",
            "區別",
            "个别",
            "個別",
            "级别",
            "級別",
            "性别",
            "性別",
            "类别",
            "類別",
            "告别",
            "告別",
            "识别",
            "識別",
            "别人",
            "別人",
            "别的",
            "別的",
            "别墅",
            "別墅",
            "不过",
            "不過",
            "不管",
            "不仅",
            "不僅",
            "不但",
            "不断",
            "不斷",
            "不久",
            "差不多",
            "对不起",
            "對不起",
            "不好意思",
            "未来",
            "未來",
            "无论",
            "無論",
            "无数",
            "無數",
            "莫名",
        ],
        "ja" => &[
            "少な",
            "危な",
            "切な",
            "汚な",
            "きたな",
            "もったいな",
            "とんでもな",
            "さりげな",
            "すくな",
            "あぶな",
            "まちがいな",
            "かも知れな",
            "かも知れませ",
            "かもしれな",
            "かもしれませ",
            "間違いな",
            "すみませ",
            "すいませ",
            "申し訳な",
            "申し訳ありませ",
            "申し訳ございませ",
        ],
        _ => &[],
    };
    if breaks::unspaced(language) {
        let all: Vec<(char, usize)> = words
            .iter()
            .enumerate()
            .flat_map(|(n, w)| w.chars().map(move |c| (c, n)))
            .filter(|c| c.0.is_alphanumeric())
            .collect();
        let long = |i: usize, of: &[&str]| {
            let is = |w: &&&str| {
                let its = all[i..].iter().map(|c| c.0);
                w.chars().count() <= all.len() - i && its.zip(w.chars()).all(|(x, y)| x == y)
            };
            of.iter().filter(is).map(|w| w.chars().count()).max()
        };
        let (mut out, mut none, mut i) = (vec![], vec![], 0);
        // 不过 is "but" and 不过去 "not go over", but 不过去年 "but last year"; 非常 is "very" and 非常规 "unusual"
        let verb = |i: usize, n: usize| {
            let its: String = all[i..i + n].iter().map(|c| c.0).collect();
            let next = |n: usize| all.get(i + n).map_or(' ', |c| c.0);
            match its.as_str() {
                "不过" | "不過" => {
                    "去来來关關".contains(next(n)) && " 了的吧啊呢吗嗎".contains(next(n + 1))
                }
                "非常" => match next(n) {
                    '规' | '規' => !"范範".contains(next(n + 1)),
                    '务' | '務' => !"实實".contains(next(n + 1)),
                    '任' => next(n + 1) != '性',
                    _ => false,
                },
                _ => false,
            }
        };
        while i < all.len() {
            let word = long(i, other).filter(|n| !verb(i, *n));
            i += match (word, long(i, list)) {
                (Some(n), _) => {
                    none.push((all[i].1, all[i + n - 1].1));
                    n
                }
                (_, Some(n)) => {
                    out.push((all[i].1, all[i + n - 1].1));
                    n
                }
                _ => 1,
            };
        }
        return (out, none);
    }
    let korean = language.split(['-', '_']).next() == Some("ko");
    let not = |w: &str| {
        let w = w.to_lowercase().replace('’', "'");
        let w = w.trim_matches(|c: char| !c.is_alphanumeric());
        if korean {
            let sure = ["틀림없", "끊임없", "어김없"].iter().any(|x| w.contains(x));
            // 안 is written with the verb behind it as often as not, and begins names and other words: 안나, 안내
            let verbs = [
                "안가",
                "안갔",
                "안갈",
                "안갑",
                "안간다",
                "안해",
                "안했",
                "안할",
                "안합",
                "안한",
                "안하",
                "안돼",
                "안되",
                "안된",
                "안됐",
                "안됩",
                "안될",
                "안먹",
                "안와",
                "안왔",
                "안올",
                "안옵",
                "안온",
                "안좋",
                "안보여",
                "안보이",
                "안봐",
                "안봤",
                "안볼",
                "안봅",
                "안나와",
                "안나왔",
                "안나오",
                "안나가",
                "안나갔",
                "안써",
                "안썼",
                "안쓴",
                "안쓸",
                "안샀",
                "안사요",
                "안자요",
                "안잤",
                "안맞",
                "안믿",
                "안춥",
                "안덥",
                "안아파",
                "안아프",
                "안어려",
                "안힘들",
                "안비싸",
                "안비쌌",
                "안중요",
                "안괜찮",
                "안그래",
                "안그랬",
                "안들려",
                "안들리",
                "안들었",
                "안걸려",
                "안걸렸",
                "안울",
                "안열",
                "안닫",
                "안팔",
                "안멀",
                "안늦",
                "안끝",
                "안떠",
                "안싫",
                "안바빠",
                "안읽",
                "안만나",
                "안만났",
                "안만들",
                "안마셔",
                "안마셨",
                "안됀",
                "안줘",
                "안줬",
                "안줄",
            ];
            return w == "안"
                || verbs.iter().any(|x| w.starts_with(x))
                || w.starts_with('못') && !NAILS.contains(&w) && !w.starts_with("못질")
                || w.contains('않')
                || w.contains('없') && !sure
                || w.contains("아니") && !w.contains("아니면");
        }
        list.contains(&w) || w.ends_with("n't")
    };
    let number = |n: usize| {
        let before = n.checked_sub(1).map(|n| words[n].trim_end());
        before.is_some_and(|w| !w.ends_with(['.', '!', '?', '…']))
            && words.get(n + 1).is_some_and(|w| numbered(words[n], w))
    };
    let its = words
        .iter()
        .enumerate()
        .filter(|w| not(w.1) && !number(w.0));
    (its.map(|w| (w.0, w.0)).collect(), vec![])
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

/// Whether `kana` can be how `signs` is read, 店内 and てんない, with each "ない" and "ませ" in both of them: 今日 is
/// not なかった.
fn same_word(signs: &str, kana: &str) -> bool {
    let signs = signs.replace('内', "ない");
    let same = |t: &str| signs.matches(t).count() == kana.matches(t).count();
    let signs: Vec<char> = signs.chars().collect();
    let sound: Vec<char> = kana.chars().collect();
    signs.len().max(sound.len()) <= 24
        && ["な", "ませ", "ず", "ぬ"].into_iter().all(same)
        && reads(&signs, &sound)
}

/// Whether `kana` is how `signs` is read: 店内 and てんない, but not 行きました and いきません.
fn reads(signs: &[char], kana: &[char]) -> bool {
    let han = |c: char| matches!(c, '\u{3400}'..='\u{9fff}' | '々');
    match (signs.split_first(), kana.split_first()) {
        (None, None) => true,
        (Some((s, signs)), Some((k, rest))) => {
            s == k && reads(signs, rest)
                || han(*s)
                    && (1..=kana.len().min(4))
                        .take_while(|n| !han(kana[n - 1]))
                        .any(|n| reads(signs, &kana[n..]))
        }
        _ => false,
    }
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
    let text = text.trim_end();
    let bare = text.trim_end_matches(|c: char| !c.is_alphanumeric());
    &text[bare.len()..]
}

/// `text` with the marks of the word behind it that is left out: its own comma or dash goes, `%` or a closing
/// quotation mark stays.
fn closed(text: &str, marks: &str) -> String {
    let stops = |c: char| c.is_whitespace() || ",;:.!?…-–—、，；：。！？｡".contains(c);
    format!("{}{marks}", text.trim_end_matches(stops))
}

/// Moves what was left out between two equal letters to where a word of the script begins and ends: of "might not"
/// with only "might" heard it is "not", not "t no".
fn settled(b: &[char], word: &[bool], met: &mut [Option<(usize, bool)>]) {
    let begins = |n: usize| n == b.len() || word[n];
    let same = |m: &Option<(usize, bool)>| m.is_some_and(|m| m.1);
    let mut from = 0;
    while from < b.len() {
        if met[from].is_some() {
            from += 1;
            continue;
        }
        let to = (from..b.len())
            .find(|n| met[*n].is_some())
            .unwrap_or(b.len());
        if !(begins(from) && begins(to)) {
            let left = (1..=from).take_while(|k| same(&met[from - k]) && b[from - k] == b[to - k]);
            let right = (1..=b.len() - to)
                .take_while(|k| same(&met[to + k - 1]) && b[from + k - 1] == b[to + k - 1]);
            let left = left
                .into_iter()
                .find(|k| begins(from - k) && begins(to - k));
            let right = right
                .into_iter()
                .find(|k| begins(from + k) && begins(to + k));
            match (left, right) {
                (Some(k), _) => (1..=k).for_each(|k| met[to - k] = met[from - k].take()),
                (_, Some(k)) => (0..k).for_each(|k| met[from + k] = met[to + k].take()),
                _ => {}
            }
        }
        from = to + 1;
    }
}

/// From `from` to `to` without a "not" at either end, which is no part of a number; None with one in it.
fn no_not(heard: &[Word], from: usize, to: usize, language: &str) -> Option<(usize, usize)> {
    let is = |n: &usize| !nots(&[heard[*n].text.as_str()], language).is_empty();
    let from = (from..to).find(|n| !is(n))?;
    let to = (from..to).rev().find(|n| !is(n))? + 1;
    (!(from..to).any(|n| is(&n))).then_some((from, to))
}

/// A stretch of a sentence of which the captions have what was heard, as only one of the two says "not" there.
struct Turned {
    pieces: RangeInclusive<usize>,
    heard: Vec<usize>,
}

/// What only the first and what only the second of the two has, where one is a part of the other: of 不会 and 会 it
/// is 不. Otherwise all of both.
fn besides(script: &str, heard: &str, by_word: bool) -> (String, String) {
    let only = |long: &str, part: &str| {
        let bare = long.trim_end_matches(|c: char| !c.is_alphanumeric());
        (!by_word && bare.contains(part)).then(|| bare.replacen(part, "", 1))
    };
    match (only(script, heard), only(heard, script)) {
        (Some(rest), _) => (rest, String::new()),
        (_, Some(rest)) => (String::new(), rest),
        _ => (script.to_string(), heard.to_string()),
    }
}

fn only_heard(at: usize, w: &Word, shown: bool, why: &'static str) -> Row {
    let text = w.text.trim().to_string();
    Row {
        at,
        start: w.start,
        end: w.end,
        caption: if shown { text.clone() } else { String::new() },
        written: if shown { w.text.clone() } else { String::new() },
        its: vec![at],
        heard: text,
        script: String::new(),
        why,
    }
}

/// A piece of the script, the words that were heard of it (the first and the last), and its words in the captions.
#[derive(Clone)]
struct Piece<'a> {
    text: &'a str,
    heard: Option<(usize, usize)>,
    shows: Range<usize>,
}

struct Group<'a> {
    pieces: Vec<Piece<'a>>,
    heard: Option<(usize, usize)>,
}

/// The pieces of the script in order, those that share a word that was heard or is shown together.
fn groups(pieces: Vec<Piece>) -> Vec<Group> {
    let mut groups: Vec<Group> = vec![];
    let mut first = vec![]; // marks before the first word
    for p in pieces {
        if letters(p.text).is_empty() {
            let its = |g: &&mut Group| g.pieces.iter().any(|x| x.shows.contains(&p.shows.start));
            match groups.iter_mut().rev().find(its) {
                Some(g) if !p.shows.is_empty() => g.pieces.push(p),
                _ => first.push(p),
            }
            continue;
        }
        // one word can be in several pieces, with a piece nobody heard between them
        let shares = |g: &Group| {
            let heard = g.heard.zip(p.heard).is_some_and(|(x, y)| y.0 <= x.1);
            let shown = |x: &Piece| x.shows.end > p.shows.start && !p.shows.is_empty();
            heard || g.pieces.iter().any(shown)
        };
        let mut from = groups.len();
        for (n, g) in groups.iter().enumerate().rev() {
            match shares(g) {
                true => from = n,
                false if g.heard.is_some() => break,
                false => {}
            }
        }
        let mut group = Group {
            pieces: vec![],
            heard: p.heard,
        };
        for g in groups.drain(from..) {
            group.pieces.extend(g.pieces);
            group.heard = match (group.heard, g.heard) {
                (Some(x), Some(y)) => Some((x.0.min(y.0), x.1.max(y.1))),
                (x, y) => x.or(y),
            };
        }
        group.pieces.append(&mut first);
        group.pieces.push(p);
        groups.push(group);
    }
    if !first.is_empty() {
        groups.push(Group {
            pieces: first,
            heard: None,
        });
    }
    groups
}

/// Nails, which are written as "cannot" is.
const NAILS: [&str; 8] = [
    "못을",
    "못이",
    "못은",
    "못과",
    "못으로",
    "못에",
    "못처럼",
    "못도",
];

/// The words of the script beside what was heard of them. Word n of a piece is `words[place[n]]` of the captions;
/// each group comes with the word that was heard it stands at.
fn in_both(
    heard: &[Word],
    free: &[bool],
    (words, place): (&[Word], &[usize]),
    gap: &str,
    groups: Vec<(usize, Group)>,
) -> Vec<Row> {
    let mut rows: Vec<Row> = vec![];
    for (at, group) in groups {
        let join = |words: Vec<&str>| {
            let words: Vec<&str> = words.iter().map(|w| w.trim()).collect();
            words.join(gap)
        };
        let script = join(group.pieces.iter().map(|p| p.text).collect());
        let shows = group.pieces.iter().flat_map(|p| p.shows.clone());
        let mut its: Vec<usize> = shows.map(|n| place[n]).collect();
        its.sort_unstable();
        its.dedup();
        let caption = join(its.iter().map(|n| words[*n].text.as_str()).collect());
        let written = match gap {
            "" => its.iter().map(|n| words[*n].text.as_str()).collect(),
            _ => caption.clone(),
        };
        let sound = group.heard.map_or(0..0, |(a, b)| a..b + 1);
        let sound: Vec<usize> = sound.filter(|n| !free[*n]).collect();
        let at = sound.first().copied().unwrap_or(at);
        let theirs = sound.clone();
        let sound: Vec<&Word> = sound.iter().map(|n| &heard[*n]).collect();
        let sound_text = join(sound.iter().map(|w| w.text.as_str()).collect());
        let before = rows.last().map(|r| r.end);
        let before = before.or(heard.get(at).map(|w| w.start)).unwrap_or(0.0);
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
        rows.push(Row {
            at,
            start,
            end,
            heard: sound_text,
            script,
            caption,
            written,
            its: theirs,
            why,
        });
    }
    rows
}

/// The rows of which the captions say "not" and the voice does not, or the other way round. One "not" can be over the
/// border of two rows, or a word further on in one of them.
fn denied_by_one(rows: &[Row], language: &str) -> Vec<usize> {
    let own = |n: &usize| !["said_twice", "hesitation"].contains(&rows[*n].why);
    let its: Vec<usize> = (0..rows.len()).filter(own).collect();
    // signs on both sides of a full stop are no word; "No. 5" needs the number behind it
    let ends = |n: &usize| {
        let text = rows[*n].caption.trim_end();
        breaks::unspaced(language) && text.ends_with(['。', '！', '？', '.', '!', '?', '…', '｡'])
    };
    // where "number" was said, "No. 5" is how it is written, as the pieces of the script have it
    let counted = |n: &usize| {
        let mut words = rows[*n].heard.split_whitespace();
        words.any(|w| ["number", "numbers"].contains(&w.to_lowercase().as_str()))
    };
    let counted = its.iter().any(counted);
    let mut says = vec![[0, 0]; rows.len()];
    for line in its.chunk_by(|x, _| !ends(x)) {
        for side in [0, 1] {
            let text = |n: &usize| match side {
                0 => rows[*n].heard.as_str(),
                _ => rows[*n].caption.as_str(),
            };
            let words: Vec<(usize, &str)> = line
                .iter()
                .flat_map(|n| text(n).split_whitespace().map(move |w| (*n, w)))
                .collect();
            let all: Vec<&str> = words.iter().map(|w| w.1).collect();
            for (x, _) in nots(&all, language) {
                if !(counted && all.get(x + 1).is_some_and(|w| numbered(all[x], w))) {
                    says[words[x].0][side] = 1;
                }
            }
        }
    }
    // the same word in signs and in the kana they are read as
    let read = |r: &Row| {
        let bare = |t: &str| letters(t).iter().collect::<String>();
        let (x, y) = (bare(&r.heard), bare(&r.caption));
        language.starts_with("ja") && (same_word(&x, &y) || same_word(&y, &x))
    };
    let mut open: Vec<usize> = vec![];
    let mut before = 0;
    for n in its {
        let d = match says[n] {
            [x, y] if x != y && !read(&rows[n]) => x - y,
            _ => 0,
        };
        if d != 0 && before + d == 0 {
            open.pop();
            before = 0;
            continue;
        }
        before = d;
        if d != 0 {
            open.push(n);
        }
    }
    open
}

/// The words that are said again right after, by somebody who starts again: at least three of them in a row.
fn tries(heard: &[Word], language: &str) -> Vec<Range<usize>> {
    let sounds: Vec<Vec<char>> = heard.iter().map(|w| letters(&w.text)).collect();
    let least = if breaks::unspaced(language) { 4 } else { 8 };
    let mut out = vec![];
    let mut i = 0;
    while i < heard.len() {
        let again = |long: &usize| {
            let (one, two) = (&sounds[i..i + long], &sounds[i + long..i + 2 * long]);
            one == two && one.iter().map(Vec::len).sum::<usize>() >= least
        };
        let far = ((heard.len() - i) / 2).min(LONGEST);
        match (3..=far).rev().find(again) {
            Some(long) => {
                out.push(i..i + long);
                i += long;
            }
            None => i += 1,
        }
    }
    out
}

/// `script` at the times of `heard`. `spoken_only`: every word nobody said is left out, however few they are.
pub fn spelled(heard: &[Word], script: &str, language: &str, spoken_only: bool) -> Spelled {
    // an um is no word of the script, wrongly heard, unless the script has it
    let ums = crate::heard::ums(language);
    let whole = |t: &str| letters(t).iter().collect::<String>();
    let its: Vec<String> = pieces(script, language, numbers(heard))
        .iter()
        .map(|p| whole(&p.0))
        .collect();
    let is_um = |w: &&Word| {
        let w = whole(&w.text);
        ums.contains(&w.as_str()) && !its.contains(&w)
    };
    let (out, rest): (Vec<_>, Vec<_>) = heard.iter().enumerate().partition(|w| is_um(&w.1));
    let (at, rest): (Vec<usize>, Vec<Word>) = rest.into_iter().map(|w| (w.0, w.1.clone())).unzip();
    let plain = beside_each_other(&rest, script, language, spoken_only);
    // Of a line said twice the letters could meet the first half of one and the second of the other. With the last
    // of them alone they cannot; but where less of the script is heard then, it is the script that says it twice.
    let without = |gone: &[Range<usize>]| {
        let left = (0..rest.len()).filter(|n| !gone.iter().any(|g| g.contains(n)));
        let (its, words): (Vec<usize>, Vec<Word>) = left.map(|n| (at[n], rest[n].clone())).unzip();
        (
            beside_each_other(&words, script, language, spoken_only),
            its,
        )
    };
    let as_much = |s: &(Spelled, Vec<usize>)| s.0.heard >= plain.heard - 1e-9;
    let mut again = tries(&rest, language);
    let mut single = (!again.is_empty()).then(|| without(&again)).filter(as_much);
    if single.is_none() && again.len() > 1 {
        // one after the other: of three that the script has twice any one may go, and no second one with it
        let mut gone = vec![];
        for run in std::mem::take(&mut again) {
            gone.push(run);
            match Some(without(&gone)).filter(as_much) {
                Some(s) => single = Some(s),
                None => _ = gone.pop(),
            }
        }
        again = gone;
    }
    let gone: Vec<(usize, &Word)> = match single {
        Some(_) => again
            .into_iter()
            .flatten()
            .map(|n| (at[n], &rest[n]))
            .collect(),
        None => vec![],
    };
    let (mut all, at) = single.unwrap_or_else(|| (plain, at.clone()));
    for r in &mut all.rows {
        r.at = at.get(r.at).copied().unwrap_or(0);
        r.its = r.its.iter().filter_map(|n| at.get(*n)).copied().collect();
    }
    all.rows.extend(
        out.into_iter()
            .map(|w| only_heard(w.0, w.1, false, "hesitation")),
    );
    all.rows.extend(
        gone.into_iter()
            .map(|(at, w)| only_heard(at, w, false, "said_twice")),
    );
    all.rows.sort_by_key(|r| r.at);
    // what nobody said has no time of its own: it stands between its neighbours
    for i in (1..all.rows.len()).rev() {
        let behind = all.rows[i].start;
        let row = &mut all.rows[i - 1];
        if row.heard.is_empty() && row.start > behind {
            (row.start, row.end) = (behind, behind);
        }
    }
    for i in 1..all.rows.len() {
        let before = all.rows[i - 1].start;
        let row = &mut all.rows[i];
        if row.heard.is_empty() && row.start < before {
            (row.start, row.end) = (before, row.end.max(before));
        }
    }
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
    let pieces = pieces(script, language, numbers(heard));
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
    let of_heard = Side {
        begins: (0..a.len()).map(first).collect(),
        sounds: sounds(&a, language),
    };
    let of_script = Side {
        begins,
        sounds: sounds(&b, language),
    };
    beside(&a, &b, (0, 0), (&of_heard, &of_script), &mut met);
    let mut word = vec![false; b.len()];
    for span in spans.iter().filter(|s| !s.is_empty()) {
        word[span.start] = true;
    }
    settled(&b, &word, &mut met);

    // a piece of which next to nothing was heard was not said
    let count = pieces.last().map_or(0, |p| p.1 + 1);
    let mut each = vec![(0f64, 0usize); count];
    // another sign of the same sound is half of one: two texts that have nothing to do with each other share many
    let share = |n: usize| match met[n] {
        Some((_, true)) => 1.0,
        Some((i, _)) if of_script.sounds[n] != 0 => {
            f64::from(u8::from(of_script.sounds[n] == of_heard.sounds[i])) / 2.0
        }
        _ => 0.0,
    };
    for ((_, p), span) in pieces.iter().zip(&spans) {
        each[*p].0 += span.clone().map(share).sum::<f64>();
        each[*p].1 += span.len();
    }
    // letters of an alphabet meet by chance far more often than the signs of Chinese or Japanese
    let least = if breaks::unspaced(language) { 0.2 } else { 0.5 };
    let said = |p: usize| each[p].1 > 0 && each[p].0 >= least * each[p].1 as f64;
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
        let its = pieces.iter().filter(|w| w.1 == *p);
        let its: Vec<&str> = its.map(|w| w.0.as_str()).collect();
        let (from, to) = match nots(&its, language).is_empty() && from < to {
            true => no_not(heard, from, to, language).unwrap_or((from, from)),
            false => (from, to),
        };
        let its = its.concat();
        let run = from..to.max(from);
        let alone = place[..*p]
            .iter()
            .rev()
            .zip((0..*p).rev())
            .find(|x| each[x.1].1 > 0);
        let next = (*p + 1..count).find(|n| each[*n].1 > 0);
        let alone = alone.is_none_or(|x| x.0.is_some()) && next.is_none_or(|n| place[n].is_some());
        let sound: String = heard[run.clone()].iter().map(|w| w.text.as_str()).collect();
        if alone && run.clone().all(|n| free[n]) && !run.is_empty() && read_as(&its, &sound) {
            instead[*p] = Some((from, to - 1));
            free[run].fill(false);
        }
    }

    // nor was a part of a sentence of which nothing was heard, the rest of it or not
    let mut skipped = vec![false; pieces.len()];
    let mut n = 0;
    while n < pieces.len() {
        let of = pieces[n].1;
        let silent = |m: &usize| {
            pieces[*m].1 == of
                && (spans[*m].is_empty()
                    || met[spans[*m].clone()].iter().flatten().count() * 3 < spans[*m].len())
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
            let here: Vec<usize> = (n..end).flat_map(whose).collect();
            let from = (0..n).filter(|m| said(pieces[*m].1)).flat_map(whose).max();
            let to = (end..pieces.len())
                .filter(|m| said(pieces[*m].1))
                .flat_map(whose)
                .min();
            let to = to.unwrap_or(heard.len());
            (from.map_or(0, |x| x + 1)..to).any(|w| free[w] || here.contains(&w))
        };
        // 不过来年 is "but next year": without its last word it would say "cannot come over"
        let denies = || {
            let stays = |m: &usize| pieces[*m].1 == of && !skipped[*m];
            let text = |m: &usize| pieces[*m].0.as_str();
            let whole: Vec<usize> = (0..pieces.len()).filter(stays).collect();
            let its: Vec<&str> = whole.iter().map(text).collect();
            let outside = |x: &(usize, usize)| whole[x.1] < n || whole[x.0] >= end;
            let had = nots(&its, language).iter().filter(|x| outside(x)).count();
            let left = whole.iter().filter(|m| !(n..end).contains(m));
            let left: Vec<&str> = left.map(text).collect();
            nots(&left, language).len() > had
        };
        if said(of) && words > 0 && (enough || spoken_only && !misheard()) && !denies() {
            skipped[n..end].fill(true);
            // what was said there instead is nobody's then
            let gone: Vec<usize> = (n..end)
                .flat_map(|m| spans[m].clone())
                .filter_map(|m| met[m].take())
                .map(|x| of_a[x.0].0)
                .collect();
            let others = (0..pieces.len()).filter(|m| said(pieces[*m].1));
            let used: Vec<usize> = others
                .flat_map(|m| met[spans[m].clone()].iter().flatten())
                .map(|x| of_a[x.0].0)
                .filter(|w| gone.contains(w))
                .collect();
            for w in gone.into_iter().filter(|w| !used.contains(w)) {
                free[w] = true;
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
        let (from, to) = match nots(&[pieces[n].0.as_str()], language).is_empty() && from < to {
            true => no_not(heard, from, to, language).unwrap_or((from, from)),
            false => (from, to),
        };
        if from < to {
            let sound: String = heard[from..to].iter().map(|w| w.text.as_str()).collect();
            if read_as(&pieces[n].0, &sound) {
                read[n] = Some((from, to - 1));
                free[from..to].fill(false);
            }
        }
    }

    // An um is no word of anybody's, and what was said twice, as one does who starts again, is not news.
    let ums = crate::heard::ums(language);
    let sounds: Vec<Vec<char>> = heard.iter().map(|w| letters(&w.text)).collect();
    let mut hesitating = vec![];
    for n in 0..heard.len() {
        let its: String = sounds[n].iter().collect();
        if free[n] && ums.contains(&its.as_str()) {
            free[n] = false;
            hesitating.push(n);
        }
    }
    let mut order: Vec<usize> = (0..heard.len())
        .filter(|n| !sounds[*n].is_empty() && !hesitating.contains(n))
        .collect();
    let twice = |run: &[usize], order: &[usize]| {
        let at = order.partition_point(|n| *n < run[0]);
        // the `long` words up to `to` are those from there on
        let again = |to: usize, long: usize| {
            let (one, two) = (to.checked_sub(long), order.get(to..to + long));
            let one = one.map(|from| &order[from..to]);
            let pairs = one.zip(two).map(|(x, y)| x.iter().zip(y));
            pairs.is_some_and(|mut p| p.all(|(x, y)| sounds[*x] == sounds[*y]))
        };
        // from the one that stays backwards: each try before it is how the one behind it begins
        let mut left = run.len();
        while let Some(long) = (1..=left).rev().find(|long| again(at + left, *long)) {
            left -= long;
            if left == 0 {
                return true;
            }
        }
        // or onwards
        let mut done = 0;
        while let Some(long) = (1..=run.len() - done)
            .rev()
            .find(|long| again(at + done, *long))
        {
            done += long;
            if done == run.len() {
                return true;
            }
        }
        false
    };

    // Where one of the two says "not" and the other does not, the captions have what was heard.
    let own = |n: usize, read: &[Option<(usize, usize)>]| -> Vec<usize> {
        let (x, y) = instead[pieces[n].1].or(read[n]).unwrap_or((1, 0));
        let its = met[spans[n].clone()].iter().flatten().map(|m| of_a[m.0].0);
        let mut its: Vec<usize> = (x..=y).chain(its).collect();
        its.dedup();
        its
    };
    let spelled_by_word = !breaks::unspaced(language) && !language.starts_with("ko");
    let mut turned: Vec<Turned> = vec![];
    let mut taken = vec![false; heard.len()];
    let mut opposite = vec![];
    for p in (0..count).filter(|p| said(*p)) {
        let Some((mut from, mut to)) = place[p] else {
            continue;
        };
        // a word or two that only the voice has belong to the sentence they are nearer to
        let gap = |x: usize, y: usize| heard[y].start - heard[x].end;
        let before = (0..from)
            .rev()
            .find(|n| !free[*n] && !letters(&heard[*n].text).is_empty());
        let after =
            (to + 1..heard.len()).find(|n| !free[*n] && !letters(&heard[*n].text).is_empty());
        let skips = |of: Option<&usize>| of.is_some_and(|p| gone.contains(p));
        let filled = |p: &usize| each[*p].1 > 0;
        if from - before.map_or(0, |b| b + 1) <= 3 && !skips((0..p).rev().find(filled).as_ref()) {
            let near = |n: &usize| before.is_none_or(|b| gap(*n, from) <= gap(b, *n));
            from = (before.map_or(0, |b| b + 1)..from)
                .find(near)
                .unwrap_or(from);
        }
        if after.unwrap_or(heard.len()) - to - 1 <= 3
            && !skips((p + 1..count).find(filled).as_ref())
        {
            let near = |n: &usize| after.is_none_or(|a| gap(to, *n) < gap(*n, a));
            to = (to + 1..after.unwrap_or(heard.len()))
                .rev()
                .find(near)
                .unwrap_or(to);
        }
        let its: Vec<usize> = (0..pieces.len())
            .filter(|n| pieces[*n].1 == p && !spans[*n].is_empty())
            .collect();
        // what was heard from the piece before these to the one behind them
        let between =
            |x: usize, y: usize, read: &[Option<(usize, usize)>], free: &[bool]| -> Vec<usize> {
                let here: Vec<usize> = its[x..=y].iter().flat_map(|n| own(*n, read)).collect();
                let other = |n: &usize| own(*n, read).into_iter().filter(|w| !here.contains(w));
                let first = its[..x].iter().flat_map(other).max();
                let end = its[y + 1..].iter().flat_map(other).min();
                let here = first.map_or(from, |w| w + 1)..end.unwrap_or(to + 1);
                let here: Vec<usize> = here.filter(|w| order.binary_search(w).is_ok()).collect();
                let runs = here.chunk_by(|x, y| free[*x] == free[*y]);
                runs.filter(|run| !(free[run[0]] && twice(run, &order)))
                    .flatten()
                    .copied()
                    .collect()
            };
        let script: Vec<&str> = its.iter().map(|n| pieces[*n].0.as_str()).collect();
        let sound: Vec<&str> = heard[from..=to].iter().map(|w| w.text.as_str()).collect();
        let voice: Vec<(usize, usize)> = nots(&sound, language)
            .into_iter()
            .map(|(x, y)| (x + from, y + from))
            .collect();
        let mut met_voice = vec![false; voice.len()];
        let mut regions = vec![];
        let mut near = false;
        // each of the voice stands for one of the script: for the one it is the word of, or else for one beside it
        let wanted = nots(&script, language);
        let is = |v: &(usize, usize), its: &[usize]| its.iter().any(|w| (v.0..=v.1).contains(w));
        let owned = |x: usize, y: usize, read: &[Option<(usize, usize)>]| -> Vec<usize> {
            (x..=y).flat_map(|n| own(its[n], read)).collect()
        };
        let mut met_script = vec![false; wanted.len()];
        for (met, (x, y)) in met_script.iter_mut().zip(&wanted) {
            let its = owned(*x, *y, &read);
            let found = (0..voice.len()).find(|n| !met_voice[*n] && is(&voice[*n], &its));
            if let Some(n) = found {
                (*met, met_voice[n]) = (true, true);
            }
        }
        for (x, y) in wanted
            .iter()
            .zip(&met_script)
            .filter(|w| !w.1)
            .map(|w| *w.0)
        {
            let here = between(x, y, &read, &free);
            let found = (0..voice.len()).find(|n| !met_voice[*n] && is(&voice[*n], &here));
            if let Some(n) = found {
                met_voice[n] = true;
                // one that is nobody's yet is this one's from now on
                let (from, to) = voice[n];
                let piece = its[x];
                if free[from..=to].iter().all(|f| *f) && read[piece].or(instead[p]).is_none() {
                    read[piece] = Some((from, to));
                    free[from..=to].fill(false);
                }
                continue;
            }
            // nearly the same word, as "can" and "can't": the script is believed, and both are named
            let letters_of = |w: &str| letters(w).len();
            let heard_as: std::collections::BTreeSet<usize> =
                (x..=y).flat_map(|n| own(its[n], &read)).collect();
            let long: usize = heard_as.iter().map(|w| letters_of(&heard[*w].text)).sum();
            let same = (x..=y).flat_map(|n| &met[spans[its[n]].clone()]);
            let same = same.flatten().filter(|m| m.1).count();
            let wide: usize = (x..=y).map(|n| letters_of(script[n])).sum();
            if spelled_by_word && !heard_as.is_empty() && same * 2 >= wide.max(long) {
                near = true;
                continue;
            }
            regions.push((x, y, true));
        }
        for (v, _) in voice.iter().zip(&met_voice).filter(|v| !v.1) {
            let run: Vec<usize> = (v.0..=v.1)
                .filter(|n| order.binary_search(n).is_ok())
                .collect();
            // said twice: one of them is enough to name it
            let at = order.partition_point(|n| *n < run[0]);
            let same = |from: usize| {
                let its = order.get(from..from + run.len())?;
                let equal = its.iter().zip(&run).all(|(x, y)| sounds[*x] == sounds[*y]);
                equal.then(|| !free[its[0]])
            };
            let before = at.checked_sub(run.len()).and_then(same).is_some();
            let behind = same(at + run.len()) == Some(true);
            if run.iter().all(|n| free[*n]) && (before || behind) {
                continue;
            }
            let has = |n: &usize| own(its[*n], &read).iter().any(|w| (v.0..=v.1).contains(w));
            let x = (0..its.len()).find(has);
            let y = (0..its.len()).rev().find(has);
            match x.zip(y) {
                Some((x, y)) => regions.push((x, y, false)),
                None => regions.push((1, 0, false)), // it is nobody's, and shown as such
            }
        }
        // as far as words are shared, and with the words beside a "not" nobody said that nobody said either
        let wide = |(mut x, mut y, denied): (usize, usize, bool)| loop {
            let here = between(x, y, &read, &free);
            let goes = |n: usize| {
                let its = own(n, &read);
                its.iter().any(|w| here.contains(w)) || denied && its.is_empty()
            };
            if x > 0 && goes(its[x - 1]) {
                x -= 1;
            } else if y + 1 < its.len() && goes(its[y + 1]) {
                y += 1;
            } else {
                break (x, y, denied, here);
            }
        };
        let mut named = near || regions.iter().any(|r| r.0 > r.1);
        regions.retain(|r| r.0 <= r.1);
        regions.sort_unstable();
        let mut stretches: Vec<(usize, usize, bool, Vec<usize>)> = vec![];
        for r in regions {
            let mut next = wide(r);
            while let Some(last) = stretches.pop() {
                if last.1 < next.0 && !last.3.iter().any(|w| next.3.contains(w)) {
                    stretches.push(last);
                    break;
                }
                next = wide((last.0.min(next.0), last.1.max(next.1), last.2 || next.2));
            }
            stretches.push(next);
        }
        // the same word in signs and in the kana they are read as
        stretches.retain(|(x, y, _, here)| {
            let signs: String = (*x..=*y).flat_map(|n| letters(script[n])).collect();
            let kana: String = here.iter().flat_map(|n| sounds[*n].clone()).collect();
            !(language.starts_with("ja") && (same_word(&signs, &kana) || same_word(&kana, &signs)))
        });
        named |= !stretches.is_empty();
        if named {
            let line = |words: &[&str]| {
                let words: Vec<&str> = words.iter().map(|w| w.trim()).collect();
                words.join(if breaks::unspaced(language) { "" } else { " " })
            };
            let whole: Vec<&str> = (0..its.len())
                .filter(|n| !skipped[its[*n]] || stretches.iter().any(|r| (r.0..=r.1).contains(n)))
                .map(|n| script[n])
                .collect();
            opposite.push(Opposite {
                start: heard[from].start,
                end: heard[from..=to].iter().map(|w| w.end).fold(0.0, f64::max),
                script: line(&whole),
                heard: line(&sound),
                as_heard: !near,
            });
        }
        for (x, y, _, mut here) in stretches {
            here.retain(|n| !std::mem::replace(&mut taken[*n], true));
            // an um or the word before it once more, which a letter or two made the "not"
            let (ums, rest): (Vec<usize>, Vec<usize>) = here.into_iter().partition(|n| {
                let its: String = sounds[*n].iter().collect();
                ums.contains(&its.as_str())
            });
            hesitating.extend(ums);
            let mut here = rest;
            if !here.is_empty() && twice(&here, &order) {
                here.drain(..).for_each(|n| free[n] = true);
            }
            for n in &here {
                free[*n] = false;
            }
            skipped[its[x]..=its[y]].fill(true);
            turned.push(Turned {
                pieces: its[x]..=its[y],
                heard: here,
            });
        }
    }

    order.retain(|n| !hesitating.contains(n));

    let mut unsaid: Vec<String> = vec![];
    let mut added = vec![];
    let mut last = None;
    let mut words: Vec<(Word, usize, bool)> = vec![];
    let gap = if breaks::unspaced(language) { "" } else { " " };
    let mut shown = None; // the piece of the script the last of them is in
    let mut unbroken = false; // the word before this one was not said either
    let mut shows = vec![0..0; pieces.len()]; // the words of the captions each piece is in
    let mut behind = 0; // letters of a piece that came before, for one that has its time as a whole
    for (n, (((text, p), span), read)) in pieces.iter().zip(&spans).zip(&read).enumerate() {
        if let Some(t) = turned
            .iter()
            .find(|t| t.pieces.contains(&n) && !t.heard.is_empty())
        {
            if *t.pieces.start() == n {
                let its: Vec<&str> = t.pieces.clone().map(|n| pieces[n].0.trim()).collect();
                let sound: Vec<&str> = t.heard.iter().map(|n| heard[*n].text.trim()).collect();
                let (script, sound) = (its.join(gap), sound.join(gap));
                let (only, more) = besides(&script, &sound, spelled_by_word);
                unsaid.extend(Some(only).filter(|t| !t.is_empty()));
                let (x, y) = (t.heard[0], t.heard[t.heard.len() - 1]);
                if !more.is_empty() {
                    added.push(Added {
                        start: heard[x].start,
                        end: heard[y].end,
                        text: more,
                        shown: true,
                    });
                }
                let from = words.len();
                for n in &t.heard {
                    let mut w = heard[*n].clone();
                    if *n == y {
                        w.text = closed(&w.text, marks(&script));
                    }
                    if *n == x {
                        let opens = |c: char| "¿¡\"'“‘„«「『（([【".contains(c);
                        let bare = script.trim_start_matches(opens);
                        let its = &script[..script.len() - bare.len()];
                        w.text = format!("{its}{}", w.text.trim_start().trim_start_matches(opens));
                    }
                    words.push((w, sounds[*n].len(), true));
                }
                for n in t.pieces.clone() {
                    shows[n] = from..words.len();
                }
                shown = Some(*p);
            }
            (last, unbroken) = (Some(*p), false);
            continue;
        }
        if skipped[n] || gone.contains(p) && instead[*p].is_none() {
            match unsaid.last_mut().filter(|_| unbroken && last == Some(*p)) {
                Some(u) => *u = format!("{u}{gap}{text}"),
                None => unsaid.push(text.clone()),
            }
            // the sentence ends with the word before it then
            let denied = turned.iter().any(|t| t.pieces.contains(&n));
            if let Some((w, ..)) = words
                .last_mut()
                .filter(|_| (spoken_only || denied) && shown == Some(*p))
            {
                let here = marks(text);
                if here.contains(['.', '!', '?', '…', '。', '！', '？', '｡']) {
                    w.text = closed(&w.text, here);
                }
            }
            (last, unbroken) = (Some(*p), true);
            continue;
        }
        if span.is_empty() {
            // a dash, a quotation mark: it belongs to the word before it
            if let Some((w, ..)) = words.last_mut() {
                w.text = format!("{}{gap}{text}", w.text);
                shows[n] = words.len() - 1..words.len();
            }
            continue;
        }
        unbroken = false;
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
        shown = last;
        let (start, end) = time.unwrap_or_default();
        let word = Word {
            text: text.clone(),
            start,
            end,
            sure: 1.0,
        };
        shows[n] = words.len()..words.len() + 1;
        words.push((word, span.len(), time.is_some()));
    }
    for u in &mut unsaid {
        u.truncate(u.trim_end().len());
    }
    let its = groups(
        (0..pieces.len())
            .map(|n| {
                let p = pieces[n].1;
                let mut its = own(n, &read);
                its.retain(|w| !free[*w]);
                let met = its.iter().min().copied().zip(its.iter().max().copied());
                let gone = skipped[n] || gone.contains(&p) && instead[p].is_none();
                let turned = turned
                    .iter()
                    .find(|t| t.pieces.contains(&n) && !t.heard.is_empty());
                Piece {
                    text: &pieces[n].0,
                    heard: match turned {
                        Some(t) => t.heard.first().copied().zip(t.heard.last().copied()),
                        None => met.filter(|_| !gone),
                    },
                    shows: shows[n].clone(),
                }
            })
            .collect(),
    );

    // a word that is in no place of the script was said between its lines
    let mut met = vec![false; heard.len()];
    for (x, y) in its.iter().filter_map(|g| g.heard) {
        met[x..=y].fill(true);
    }
    hesitating.iter().for_each(|n| met[*n] = true);
    for (free, met) in free.iter_mut().zip(met) {
        *free |= !met;
    }
    // what nobody heard stands behind what comes before it, at the beginning before what comes first
    let mut at = its.iter().find_map(|g| g.heard).map_or(0, |h| h.0);
    let mut stands = vec![0; words.len()]; // the word that was heard each word of the captions stands at
    let mut groups = vec![];
    for g in its {
        let here = g.heard.map_or(at, |h| h.0);
        at = g.heard.map_or(at, |h| h.1);
        for n in g.pieces.iter().flat_map(|p| p.shows.clone()) {
            stands[n] = here;
        }
        groups.push((here, g));
    }

    // what was said between the lines
    let um = |n: &usize| only_heard(*n, &heard[*n], false, "hesitation");
    let mut between: Vec<Row> = hesitating.iter().map(um).collect();
    for run in order
        .chunk_by(|x, y| free[*x] == free[*y])
        .filter(|run| free[run[0]])
    {
        if twice(run, &order) {
            between.extend(
                run.iter()
                    .map(|n| only_heard(*n, &heard[*n], false, "said_twice")),
            );
            continue;
        }
        let text: Vec<&str> = run.iter().map(|n| heard[*n].text.trim()).collect();
        let (from, end) = (heard[run[0]].start, heard[run[run.len() - 1]].end);
        let not = !nots(&text, language).is_empty();
        let shown = end - from >= ADDED.0 || run.len() >= ADDED.1 || not;
        added.push(Added {
            start: from,
            end,
            text: text.join(gap),
            shown,
        });
        between.extend(
            run.iter()
                .map(|n| only_heard(*n, &heard[*n], shown, "not_in_script")),
        );
        if shown {
            stands.extend(run);
            words.extend(
                run.iter()
                    .map(|n| (heard[*n].clone(), sounds[*n].len(), true)),
            );
        }
    }
    added.sort_by(|x, y| x.start.total_cmp(&y.start));
    let mut sorted: Vec<usize> = (0..words.len()).collect();
    sorted.sort_by_key(|n| stands[*n]);
    let mut place = vec![0; words.len()];
    for (to, n) in sorted.iter().enumerate() {
        place[*n] = to;
    }
    let mut words = filled(sorted.iter().map(|n| words[*n].clone()).collect());
    for i in 1..words.len() {
        let before = words[i - 1].clone();
        let w = &mut words[i];
        w.start = w.start.max(before.start);
        w.end = w.end.max(w.start);
        words[i - 1].end = before.end.min(words[i].start);
    }
    // an um has a line of its own
    hesitating.iter().for_each(|n| free[*n] = true);
    let mut rows = in_both(heard, &free, (&words, &place), gap, groups);
    rows.extend(between);
    rows.sort_by_key(|r| r.at);
    for r in denied_by_one(&rows, language) {
        let r = &rows[r];
        let its = |o: &&mut Opposite| o.start <= r.end && r.start <= o.end;
        let named: Vec<&mut Opposite> = opposite.iter_mut().filter(its).collect();
        let new = named.is_empty();
        named.into_iter().for_each(|o| o.as_heard = false);
        if new {
            opposite.push(Opposite {
                start: r.start,
                end: r.end,
                script: r.script.clone(),
                heard: r.heard.clone(),
                as_heard: false,
            });
        }
    }
    opposite.sort_by(|x, y| x.start.total_cmp(&y.start));

    // letters that met by chance in what was not said do not count
    let same = (0..count).filter(|p| said(*p)).map(|p| each[p].0);
    let same = same.sum::<f64>();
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
    fn a_long_talk_has_every_take_found() {
        // thirty lines are said once more than the script has them, which has one of them twice itself
        let (mut script, mut voice) = (String::new(), String::new());
        for i in 0..900 {
            let [a, b, c] = [7, 11, 13].map(|by| i * by % 900);
            let line = format!("word{i} goes to place{a} with thing{b} and number{c} now. ");
            script += &line.repeat(if i == 450 { 2 } else { 1 });
            voice += &line.repeat(1 + usize::from(i % 30 == 0) + usize::from(i == 450));
        }
        let s = spelled(&said(voice.trim()), &script, "en", false);
        assert_eq!((s.takes().len(), s.heard), (30, 1.0));
    }

    #[test]
    fn every_try_but_the_last_is_a_take() {
        let of = |voice: &str, script: &str| {
            let s = spelled(&said(voice), script, "en", false);
            let shown: Vec<String> = s.words.iter().map(|w| w.text.clone()).collect();
            let takes: Vec<(usize, usize)> = s.takes().iter().map(|t| (t.start, t.end)).collect();
            (takes, shown.join(" "))
        };
        let script = "Hello there. We build a small RoboT-arm. Now the base.";
        for (voice, takes) in [
            (
                "hello there we build a small robot arm now the base",
                vec![],
            ),
            (
                "hello there we build a small robot arm we build a small robot arm now the base",
                vec![(2, 8)],
            ),
            (
                "hello there we build a small we build a small robot arm now the base",
                vec![(2, 6)],
            ),
            (
                "hello there we build a we build a small we build a small robot arm now the base",
                vec![(2, 9)],
            ),
            (
                "hello there we build a small robot arm we build a small robot arm we build a small robot arm now the base",
                vec![(2, 14)],
            ),
        ] {
            assert_eq!(of(voice, script), (takes, script.to_string()), "{voice}");
        }
        // a word said twice within it does not join the first half of one take to the second of the other
        let (takes, shown) = of(
            "hello there we build a small and and robot arm we build a small and and robot arm now the base",
            "Hello there. We build a small and RoboT-arm. Now the base.",
        );
        assert_eq!(
            (takes, shown.as_str()),
            (
                vec![(2, 10), (14, 15)],
                "Hello there. We build a small and RoboT-arm. Now the base."
            )
        );
        // what the script says twice is said twice
        let twice = "Hello there. We build a small one, we build a small one. Now the base.";
        let (takes, shown) = of(
            "hello there we build a small one we build a small one now the base",
            twice,
        );
        assert_eq!((takes, shown.as_str()), (vec![], twice));
        // the one does not stand in the way of the other
        let both = "We can do it, we can do it. We build a small and RoboT-arm. Now the base.";
        let (takes, shown) = of(
            "we can do it we can do it we build a small and and robot arm we build a small and and robot arm now the base",
            both,
        );
        assert_eq!((takes, shown.as_str()), (vec![(8, 16), (20, 21)], both));
        // what is like it and not the same is no take
        let (takes, shown) = of(
            "hello there we built a tall robot arm we build a small robot arm now the base",
            script,
        );
        assert!(
            takes.is_empty() && shown.contains("built a tall"),
            "{shown}"
        );
    }

    #[test]
    fn the_spelling_has_a_place_at_each_word_that_was_heard() {
        let of = |voice: &str, script: &str| {
            let heard = said(voice);
            spelled(&heard, script, "en", false).in_place(heard.len(), "en")
        };
        let its = of("we met mona lease in parris", "We met Mona Lisa in Paris!");
        assert_eq!(its.len(), 6);
        assert_eq!(its.join(" "), "We met Mona Lisa in Paris!");
        // two words that are one in the script: nothing is lost, and every word that was heard is answered for
        let its = of("a small robot arm here", "A small RoboT-arm here.");
        assert_eq!(its.len(), 5);
        let all: Vec<&str> = its
            .iter()
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .collect();
        assert_eq!(all.join(" "), "A small RoboT-arm here.");
    }

    #[test]
    fn a_number_at_the_beginning_denies_nothing() {
        for only in [false, true] {
            for (heard, script, named) in [
                ("number five leaves now", "No. 5 leaves now.", 0),
                (
                    "it is here number five leaves now",
                    "It is here. No. 5 leaves now.",
                    0,
                ),
                ("bob met nobody five came", "Bob met nobody. 5 came.", 0),
                ("number five somebody came", "Number 5 nobody came.", 1),
            ] {
                let s = spelled(&said(heard), script, "en", only);
                let all: Vec<&str> = s.words.iter().map(|w| w.text.as_str()).collect();
                let all = all.join(" ");
                assert_eq!(s.opposite.len(), named, "{script} {only} {all}");
            }
        }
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
    fn chinese_with_other_signs_for_the_same_sound() {
        let heard = [
            "語音", "識", "別,", "到", "初", "歐", "時", "又", "還", "能",
        ];
        let heard: Vec<Word> = heard
            .iter()
            .enumerate()
            .map(|(n, w)| Word {
                start: n as f64,
                end: n as f64 + 1.0,
                text: w.to_string(),
                sure: 1.0,
            })
            .collect();
        let s = spelled(&heard, "语音识别，导出OTIO还能", "zh", false);
        let at = |sign: &str| {
            let row = s.rows.iter().find(|r| r.script.contains(sign));
            let row = row.expect("every word of the script has a row");
            (row.start, row.end)
        };
        assert_eq!(at("识"), (1.0, 3.0), "识别 is 識別");
        assert_eq!(at("导"), (3.0, 5.0), "导出 is 到初");
        assert_eq!(at("OTIO"), (5.0, 8.0));
        assert_eq!(at("还").0, 8.0);

        // all of it in the other signs is the same text, and another text is not
        let long = said("這個 視頻 說的是 怎樣 讓 觀眾 聽懂 複雜的 問題 請 訂閱 頻道");
        let share = |script: &str| {
            let s = spelled(&long, script, "zh", false);
            s.heard.max(s.written)
        };
        assert!(share("这个视频说的是怎样让观众听懂复杂的问题，请订阅频道。") > 0.6);
        for other in [
            "今天天气很好，我们去公园散步，然后在湖边喝茶。",
            "做红烧肉要先把肉切成小块，放进锅里用小火慢慢炖。",
            "火车晚点了两个小时，大家都坐在候车室里看手机。",
        ] {
            assert!(share(other) < 0.3, "{other}: {}", share(other));
        }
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

    #[test]
    fn the_captions_deny_what_the_voice_denies() {
        // heard, script, language, the captions, whether the sentence is named, and whether also when asked for
        // the spoken words only
        let cases = [
            // the last letter of the word before is no part of the "not"
            (
                "you might go there",
                "You might not go there.",
                "en",
                "You might go there.",
                true,
            ),
            (
                "that is but not true",
                "That is but true.",
                "en",
                "That is but not true.",
                true,
            ),
            // another word was said in its place
            (
                "work in fear",
                "Work without fear.",
                "en",
                "Work in fear.",
                true,
            ),
            (
                "we never ship on friday",
                "We ship on Friday.",
                "en",
                "We never ship on Friday.",
                true,
            ),
            (
                "we won't ship on friday",
                "We will ship on Friday.",
                "en",
                "We won't ship on Friday.",
                true,
            ),
            // with the words around it
            (
                "it is safe to touch",
                "It is not at all safe to touch.",
                "en",
                "It is safe to touch.",
                true,
            ),
            (
                "it is ready to go",
                "It is not yet ready to go.",
                "en",
                "It is ready to go.",
                true,
            ),
            // before the first and behind the last word the two share
            (
                "never touch the wire",
                "Touch the wire.",
                "en",
                "never Touch the wire.",
                true,
            ),
            (
                "don't touch the wire",
                "Touch the wire.",
                "en",
                "don't Touch the wire.",
                true,
            ),
            (
                "touch the wire never",
                "Touch the wire.",
                "en",
                "Touch the wire. never",
                true,
            ),
            // beside a number
            (
                "it is not ninety nine dollars today",
                "It is $99 today.",
                "en",
                "It is not $99 today.",
                true,
            ),
            (
                "it is ninety nine dollars today",
                "It is $99 today.",
                "en",
                "It is $99 today.",
                false,
            ),
            // one of two
            (
                "we do not ship and we will call",
                "We do ship and we will not call.",
                "en",
                "We do not ship and we will call.",
                true,
            ),
            (
                "we cannot ship",
                "We can not ship.",
                "en",
                "We can not ship.",
                false,
            ),
            (
                "i do not know",
                "I don't know.",
                "en",
                "I don't know.",
                false,
            ),
            // Chinese: a sign of a word, which is no "not" in others
            (
                "我 明天 会 来",
                "我明天不会来。",
                "zh",
                "我 明天 会 来。",
                true,
            ),
            (
                "我 明天 不会 来",
                "我明天会来。",
                "zh",
                "我 明天 不会 来。",
                true,
            ),
            (
                "今天 天气 很 好",
                "今天天气非常好。",
                "zh",
                "今天 天气 非常 好。",
                false,
            ),
            (
                "我 喜欢 这个",
                "我特别喜欢这个。",
                "zh",
                "我 特别 喜欢 这个。",
                false,
            ),
            // Japanese: cut in the middle of the word
            (
                "昨日 は 行き まし た",
                "昨日は行きませんでした。",
                "ja",
                "昨日 は 行き まし た。",
                true,
            ),
            (
                "昨日 は 行き ませ ん でし た",
                "昨日は行きました。",
                "ja",
                "昨日 は 行き ませ ん でし た。",
                true,
            ),
            (
                "人 が 少ない です",
                "人が少ないです。",
                "ja",
                "人 が 少ない です。",
                false,
            ),
            // Korean
            (
                "오늘은 빵을 만들어요",
                "안녕하세요 오늘은 빵을 만들어요.",
                "ko",
                "안녕하세요 오늘은 빵을 만들어요.",
                false,
            ),
            ("저는 갑니다", "저는 안 갑니다.", "ko", "저는 갑니다.", true),
        ];
        let mut wrong = vec![];
        for (heard, script, language, want, named) in cases {
            for only in [false, true] {
                let want = match only {
                    // these are in the script alone, and no "not"
                    true => want.replace("特别 ", "").replace("안녕하세요 ", ""),
                    false => want.to_string(),
                };
                let s = spelled(&said(heard), script, language, only);
                let bare = |t: &str| t.split_whitespace().collect::<String>();
                let same = match breaks::unspaced(language) {
                    true => bare(&text(&s)) == bare(&want),
                    false => text(&s) == want,
                };
                let voice = s.opposite.iter().all(|o| o.as_heard);
                if !same || s.opposite.len() != named as usize || !voice {
                    let o: Vec<_> = s
                        .opposite
                        .iter()
                        .map(|o| (&o.script, &o.heard, o.as_heard))
                        .collect();
                    wrong.push(format!("{heard} | {script} | {only}: {} {o:?}", text(&s)));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn a_word_that_is_left_out_takes_nothing_with_it() {
        for (heard, script, want) in [
            // its mark stays with its own sentence
            (
                "are you ready today we bake",
                "Are you ready? Buy our knife set! Today we bake.",
                "Are you ready? Today we bake.",
            ),
            ("you save 50", "You save 50% today!", "You save 50%!"),
            (
                "the big show",
                "The \"big show\" tonight.",
                "The \"big show\".",
            ),
            ("come here", "Come here, now!", "Come here!"),
            // a short word in the place of a long one
            (
                "we met bob yesterday",
                "We met Alexandria yesterday.",
                "We met Alexandria yesterday.",
            ),
        ] {
            let s = spelled(&said(heard), script, "en", true);
            assert_eq!(text(&s), want, "{heard} | {script}");
        }
        // an um the script has in one place is none in another
        let s = spelled(
            &said("um hello everyone um today we bake bread"),
            "Um, hello everyone. Today we bake bread.",
            "en",
            false,
        );
        assert_eq!(text(&s), "Um, hello everyone. Today we bake bread.");
        assert!(s.added.is_empty() && s.rows.iter().any(|r| r.why == "hesitation"));
    }

    #[test]
    fn what_takes_the_place_of_the_script_stands_where_it_stood() {
        let wrong: Vec<String> = [
            (
                "nothing needed goes",
                "Everything not needed goes.",
                "en",
                false,
                "nothing needed goes.",
            ),
            (
                "we should ask nobody",
                "We should ask everybody today!",
                "en",
                true,
                "We should ask nobody!",
            ),
            (
                "we won't ship on friday",
                "We will -- ship on Friday.",
                "en",
                false,
                "We won't -- ship on Friday.",
            ),
            (
                "today nobody knows it",
                "Today everybody really knows it.",
                "en",
                false,
                "Today nobody really knows it.",
            ),
            (
                "we won't ship on friday",
                "We \"will\" ship on Friday.",
                "en",
                false,
                "We \"won't\" ship on Friday.",
            ),
            // what was said twice is not what was said instead
            (
                "it is is safe to touch",
                "It is not safe to touch.",
                "en",
                false,
                "It is safe to touch.",
            ),
            (
                "it is it is safe to touch",
                "It is not safe to touch.",
                "en",
                false,
                "It is safe to touch.",
            ),
            (
                "it is um safe to touch",
                "Um, hello. It is not safe to touch.",
                "en",
                false,
                "It is safe to touch.",
            ),
            // an um between two words does not hide them
            (
                "um hello everyone thank um you today we bake bread",
                "Um, hello everyone. Today we bake bread.",
                "en",
                false,
                "Um, hello everyone. thank you Today we bake bread.",
            ),
            (
                "bus number five leaves now",
                "Bus No. 5 leaves now.",
                "en",
                false,
                "Bus No. 5 leaves now.",
            ),
            (
                "안젤라 씨가 왔어요",
                "안젤라 씨가 왔어요.",
                "ko",
                false,
                "안젤라 씨가 왔어요.",
            ),
            (
                "앤젤라 씨가 왔어요",
                "안젤라 씨가 왔어요.",
                "ko",
                false,
                "안젤라 씨가 왔어요.",
            ),
            (
                "但 关于 价格 我们 下次 再说",
                "不过关于价格，我们下次再说。",
                "zh",
                false,
                "不过关于价格，我们下次再说。",
            ),
            (
                "他 的 操作 很 规范",
                "他的操作非常规范。",
                "zh",
                false,
                "他的操作非常规范。",
            ),
            (
                "无论 天气 怎么样 我们 都 出发",
                "不管天气怎么样，我们都出发。",
                "zh",
                false,
                "不管天气怎么样，我们都出发。",
            ),
            (
                "¿Siempre vienes?",
                "¿Nunca vienes?",
                "es",
                false,
                "¿Siempre vienes?",
            ),
            (
                "number five leaves now",
                "No. 5 leaves now.",
                "en",
                false,
                "No. 5 leaves now.",
            ),
            (
                "is it over? No, 20 years later it still stands",
                "Is it over? No. 20 years later it still stands.",
                "en",
                false,
                "Is it over? No. 20 years later it still stands.",
            ),
            ("저는 안가요", "저는 가요.", "ko", false, "저는 안가요."),
            ("안내 말씀", "안내 말씀.", "ko", false, "안내 말씀."),
            (
                "我 明天 不过去",
                "我明天过去。",
                "zh",
                false,
                "我 明天 不过去。",
            ),
            (
                "人 が すくない です",
                "人が少ないです。",
                "ja",
                false,
                "人 が 少ない です。",
            ),
            (
                "てんない は 広い です",
                "店内は広いです。",
                "ja",
                false,
                "店内 は 広い です。",
            ),
        ]
        .into_iter()
        .filter_map(|(heard, script, language, only, want)| {
            let s = spelled(&said(heard), script, language, only);
            let bare = |t: &str| match breaks::unspaced(language) {
                true => t.split_whitespace().collect::<String>(),
                false => t.to_string(),
            };
            (bare(&text(&s)) != bare(want)).then(|| format!("{heard} | {script}: {}", text(&s)))
        })
        .collect();
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        for (heard, script, language) in [
            ("bus number five leaves now", "Bus No. 5 leaves now.", "en"),
            ("人 が すくない です", "人が少ないです。", "ja"),
            ("てんない は 広い です", "店内は広いです。", "ja"),
            ("앤젤라 씨가 왔어요", "안젤라 씨가 왔어요.", "ko"),
            (
                "但 关于 价格 我们 下次 再说",
                "不过关于价格，我们下次再说。",
                "zh",
            ),
            ("他 的 操作 很 规范", "他的操作非常规范。", "zh"),
            (
                "无论 天气 怎么样 我们 都 出发",
                "不管天气怎么样，我们都出发。",
                "zh",
            ),
            (
                "is it over? No, 20 years later it still stands",
                "Is it over? No. 20 years later it still stands.",
                "en",
            ),
        ] {
            assert!(
                spelled(&said(heard), script, language, false)
                    .opposite
                    .is_empty(),
                "{script}"
            );
        }
        let s = spelled(
            &said("we will not not ship on friday"),
            "We will ship on Friday.",
            "en",
            false,
        );
        assert_eq!(s.opposite.len(), 1, "{}", text(&s));
        let s = spelled(
            &said("um welcome back everyone"),
            "# Episode 4\nWelcome back, everyone.",
            "en",
            false,
        );
        assert!(
            s.rows.windows(2).all(|r| r[0].start <= r[1].start),
            "{:?}",
            s.rows
                .iter()
                .map(|r| (r.start, &r.script))
                .collect::<Vec<_>>()
        );
        let heard = said("thank you welcome back we won't ship on friday");
        let s = spelled(&heard, "Welcome back. We will ship on Friday.", "en", false);
        assert_eq!(
            s.added.iter().map(|a| a.text.as_str()).collect::<Vec<_>>(),
            ["thank you", "won't"]
        );
    }

    /// How often it says "not", one behind the other counted once: said twice or meant twice is the same.
    fn once(words: &[&str], language: &str) -> usize {
        let all: Vec<String> = match breaks::unspaced(language) {
            true => {
                let all = words.concat();
                all.chars()
                    .filter(|c| c.is_alphanumeric())
                    .map(String::from)
                    .collect()
            }
            false => words.iter().map(|w| w.to_string()).collect(),
        };
        let all: Vec<&str> = all.iter().map(|w| w.as_str()).collect();
        let its = nots(&all, language);
        let apart = its.windows(2).filter(|w| w[1].0 > w[0].1 + 1).count();
        apart + usize::from(!its.is_empty())
    }

    /// Scripts and voices made by chance: words left out, put in, said twice, others in their place, ums.
    #[test]
    fn whatever_is_said_nothing_is_lost_and_no_not_is_wrong() {
        let words: [(&str, &[&str], &[&str], &str); 3] = [
            (
                "en",
                &[
                    "we",
                    "ship",
                    "the",
                    "bread",
                    "on",
                    "friday",
                    "might",
                    "that",
                    "but",
                    "to",
                    "it",
                    "is",
                    "safe",
                    "Alexandria",
                    "$99",
                    "everybody",
                    "will",
                    "really",
                    "touch",
                    "a",
                    "50%",
                    "\"big",
                    "show\"",
                    "--",
                    "at",
                    "all",
                ],
                &["not", "never", "nobody", "won't", "without", "cannot"],
                "um",
            ),
            (
                "zh",
                &[
                    "我", "明天", "会", "来", "天气", "非常", "特别", "喜欢", "这个", "不过", "是",
                    "在", "周五", "发货",
                ],
                &["不", "没", "不会", "没有"],
                "呃",
            ),
            (
                "ja",
                &[
                    "今日",
                    "は",
                    "新しい",
                    "カメラ",
                    "を",
                    "試し",
                    "ます",
                    "店内",
                    "で",
                    "行き",
                    "まし",
                    "た",
                    "少ない",
                    "人",
                ],
                &["ません", "行かない", "なかった"],
                "えーと",
            ),
        ];
        let mut seed = 11u64;
        let mut chance = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        let mut wrong = vec![];
        for round in 0..20_000 {
            let (language, plain, denying, um) = words[round % 3];
            let gap = if language == "en" { " " } else { "" };
            let (mut script, mut voice): (Vec<String>, Vec<String>) = (vec![], vec![]);
            for _ in 0..1 + chance(3) {
                let long = 3 + chance(6);
                for n in 0..long {
                    let any = |chance: &mut dyn FnMut(usize) -> usize| match chance(7) {
                        0 => denying[chance(denying.len())].to_string(),
                        _ => plain[chance(plain.len())].to_string(),
                    };
                    // somebody can write the um down as well
                    let w = match chance(25) {
                        0 => um.to_string(),
                        _ => any(&mut chance),
                    };
                    let end = if n + 1 < long {
                        ""
                    } else {
                        [".", "!", "?"][chance(3)]
                    };
                    let end = if language != "en" && !end.is_empty() {
                        "。"
                    } else {
                        end
                    };
                    let said = w.trim_matches(['"', '-', '%', '$']).to_lowercase();
                    match chance(12) {
                        0 => {}
                        1 => voice.push(
                            any(&mut chance)
                                .trim_matches(['"', '-', '%', '$'])
                                .to_lowercase(),
                        ),
                        2 => voice.extend([said.clone(), said]),
                        3 => voice.extend([um.to_string(), said]),
                        4 => voice.extend([
                            any(&mut chance)
                                .trim_matches(['"', '-', '%', '$'])
                                .to_lowercase(),
                            said,
                        ]),
                        _ => voice.push(said),
                    }
                    script.push(format!("{w}{end}"));
                }
            }
            voice.retain(|w| !w.is_empty());
            if voice.is_empty() {
                continue;
            }
            let (script, voice) = (script.join(gap), voice.join(" "));
            let heard = said(&voice);
            let only = chance(2) == 1;
            let s = spelled(&heard, &script, language, only);
            if s.heard.max(s.written) < 0.3 {
                continue; // refused as another text
            }
            let bare = |t: &str| t.split_whitespace().collect::<String>();
            let sorted = |t: String| {
                let mut t: Vec<char> = t.chars().collect();
                t.sort_unstable();
                t
            };
            let all = |of: fn(&Row) -> &str| bare(&s.rows.iter().map(of).collect::<String>());
            let signs = |t: &str| {
                t.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
            };
            let mut odd = vec![];
            let lost = [
                ("heard", sorted(all(|r| &r.heard)) != sorted(bare(&voice))),
                ("script", signs(&all(|r| &r.script)) != signs(&script)),
                ("caption", all(|r| &r.caption) != bare(&text(&s))),
                ("order", {
                    let its: Vec<usize> = s
                        .rows
                        .iter()
                        .filter(|r| !r.heard.is_empty())
                        .map(|r| r.at)
                        .collect();
                    its.windows(2).any(|w| w[0] > w[1])
                        || s.rows.windows(2).any(|r| r[0].start > r[1].start + 1e-9)
                }),
                (
                    "time",
                    s.words
                        .windows(2)
                        .any(|w| w[0].start > w[1].start || w[0].end > w[1].start + 1e-9),
                ),
            ];
            odd.extend(lost.iter().filter(|l| l.1).map(|l| l.0));
            let shown: Vec<&str> = s.words.iter().map(|w| w.text.as_str()).collect();
            let meant: Vec<&str> = s
                .rows
                .iter()
                .filter(|r| !["said_twice", "hesitation"].contains(&r.why))
                .flat_map(|r| r.heard.split(' '))
                .filter(|w| !w.is_empty())
                .collect();
            // whatever is left is named with its time
            let more = denied_by_one(&s.rows, language);
            let named = |r: &usize| {
                let r = &s.rows[*r];
                let here = |o: &&Opposite| o.start <= r.end && r.start <= o.end;
                let mut its = s.opposite.iter().filter(here).peekable();
                its.peek().is_some() && its.all(|o| !o.as_heard)
            };
            if !more.iter().all(named) {
                odd.push("unnamed");
            }
            if !more.is_empty()
                && once(&shown, language) != once(&meant, language)
                // a "not" said twice can stand for the two the script has
                && once(&shown, language) != once(&voice.split(' ').collect::<Vec<_>>(), language)
                && s.opposite.iter().all(|o| o.as_heard)
            {
                odd.push("not");
            }
            if !odd.is_empty() {
                let rows: Vec<String> = s
                    .rows
                    .iter()
                    .map(|r| format!("{}/{}/{}/{}", r.heard, r.script, r.caption, r.why))
                    .collect();
                wrong.push(format!(
                    "{odd:?} {language} {only}\n  voice  {voice}\n  script {script}\n  shown  {}\n  {}",
                    text(&s),
                    rows.join(" | ")
                ));
            }
        }
        wrong.sort_by_key(|w| w.len());
        let mut some = vec![];
        for kind in ["heard", "script", "caption", "order", "time", "not"] {
            for language in ["en", "zh", "ja"] {
                let is = |w: &&String| {
                    let first = w.lines().next().unwrap_or("");
                    first.contains(&format!("\"{kind}\""))
                        && first.contains(&format!(" {language} "))
                };
                let its: Vec<&String> = wrong.iter().filter(is).collect();
                if !its.is_empty() {
                    some.push(format!("== {kind} {language} {}", its.len()));
                    some.extend(its.into_iter().take(3).cloned());
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "{} wrong\n{}",
            wrong.len(),
            some.join("\n")
        );
    }

    #[test]
    fn only_the_sign_that_was_not_said_is_named() {
        let named = |heard: &str, script: &str| {
            let s = spelled(&said(heard), script, "zh", false);
            let added: Vec<String> = s.added.iter().map(|a| a.text.clone()).collect();
            (s.unsaid.concat(), added.concat())
        };
        assert_eq!(
            named("我 明天 会 来", "我明天不会来。"),
            ("不".into(), "".into())
        );
        assert_eq!(
            named("我 明天 不会 来", "我明天会来。"),
            ("".into(), "不".into())
        );
    }

    #[test]
    fn every_word_has_a_row() {
        for (heard, script) in [
            ("we will ship on friday", "We will not -- ship on Friday."),
            ("we will ship on friday", "-- We will ship -- on Friday."),
            (
                "we met bob and the rest yesterday",
                "We met three very old friends yesterday.",
            ),
            ("work in fear", "Work without fear."),
            ("we won't ship on friday", "We will -- ship on Friday."),
            ("nothing needed goes", "Everything not needed goes."),
            ("we should ask nobody", "We should ask everybody today! --"),
        ] {
            for only in [false, true] {
                let s = spelled(&said(heard), script, "en", only);
                let all = |of: fn(&Row) -> &str| {
                    let its: Vec<&str> = s.rows.iter().map(of).filter(|t| !t.is_empty()).collect();
                    let mut its: Vec<String> = its.join(" ").split(' ').map(String::from).collect();
                    its.sort();
                    its
                };
                let sorted = |t: &str| {
                    let mut its: Vec<String> = t.split(' ').map(String::from).collect();
                    its.sort();
                    its
                };
                assert_eq!(all(|r| &r.heard), sorted(heard), "{script}");
                assert_eq!(all(|r| &r.script), sorted(script), "{heard}");
                assert_eq!(all(|r| &r.caption), sorted(&text(&s)), "{heard} | {script}");
            }
        }
    }
}
