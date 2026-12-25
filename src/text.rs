//! What the tools that draw text share (ffmpeg-skill's _common.wrap, _common.fonts and
//! _common.drawtext): how wide a text is, where a line of it is broken in each language, the font
//! choice a result reports, the font-file and language checks, and the FFmpeg releases whose drawtext
//! draws a box at each line break.

use crate::captions::pystrip;
use crate::chars::*;
use crate::cuetimes::ws;
use crate::py::repr;
use crate::state::{DieOpts, die_with, record_fallback, st};
pub use crate::text_tables::EMOJI_ASSET_HINT;
use crate::text_tables::{ADVANCE_EM, CHINESE_WORDS, FUNCTION_WORDS, LATIN_EM, SHAPING_SCRIPTS};
use serde_json::{Value, json};

fn char_em(c: char) -> f64 {
    let cp = c as u32;
    if combining(c) || matches!(category(c), "Mn" | "Cf") {
        return 0.0;
    }
    if (0x3000..=0x303F).contains(&cp)
        || (0xFF01..=0xFF60).contains(&cp)
        || (0xFFE0..=0xFFE6).contains(&cp)
    {
        return 1.0;
    }
    match char_script(c) {
        "emoji" => 1.0,
        "latin" => match LATIN_EM.iter().find(|e| e.0 == c) {
            Some(e) => e.1,
            None if is_upper(c) || is_digit(c) => 0.7,
            None => 0.57,
        },
        s => ADVANCE_EM.iter().find(|e| e.0 == s).map_or(0.55, |e| e.1),
    }
}

/// text_width_em(text): how wide it is drawn, in parts of the type size, estimated from a table; an
/// emoji is as wide as it is high.
pub fn width_em(text: &str) -> f64 {
    width_em_with(text, 1.0)
}

/// text_width_em(text, emoji_em): an emoji takes `emoji_em`.
pub fn width_em_with(text: &str, emoji_em: f64) -> f64 {
    let mut total = 0.0;
    if text.is_ascii() {
        for c in text.chars() {
            total += char_em(c);
        }
        return total;
    }
    let chars: Vec<char> = text.chars().collect();
    let clusters = emoji_clusters(&chars);
    let mut next = clusters.iter().peekable();
    let mut i = 0;
    while i < chars.len() {
        if let Some(c) = next.next_if(|c| c.0 == i) {
            total += emoji_em;
            i += c.1.len();
            continue;
        }
        total += char_em(chars[i]);
        i += 1;
    }
    total
}

pub const SAFE_WIDTH_FRACTION: f64 = 0.9;
const ORPHAN_MIN_EM: f64 = 1.1;
const PENALTY_FORBIDDEN: f64 = 1.0;
const PENALTY_OKURIGANA: f64 = 0.9;
const PENALTY_FUNCTION_WORD: f64 = 0.8;
const PENALTY_IDEOGRAPHS: f64 = 0.6;
const PENALTY_NEUTRAL: f64 = 0.5;
const PENALTY_FUNCTION_WORD_START: f64 = 0.2;
const PENALTY_PARTICLE: f64 = 0.2;
const PENALTY_SENTENCE_END: f64 = 0.0;

const JA_PARTICLES: &str = "はがをにでとのへもや";
const JA_PARTICLE_WORDS: [&str; 3] = ["から", "まで", "より"];
const JA_SENTENCE_END: &str = "。、！？」』），；：";
const JA_NO_LINE_START: &str =
    "ぁぃぅぇぉっゃゅょァィゥェォッャュョーヽヾゝゞ、。！？）」』】〕》’”％，；：．〉］｝〗";
const JA_NO_LINE_END: &str = "（「『【〔《‘“〈［｛〖";
const HYPHENS: [char; 2] = ['-', '\u{2010}'];

fn no_space(c: char) -> bool {
    matches!(char_script(c), "ja" | "zh")
}
fn is_mark(c: char) -> bool {
    combining(c) || matches!(category(c), "Mn" | "Mc")
}
fn is_kana(c: char) -> bool {
    ('\u{3040}'..='\u{30FF}').contains(&c)
}
fn is_hiragana(c: char) -> bool {
    ('\u{3040}'..='\u{309F}').contains(&c)
}
fn is_katakana_run(c: char) -> bool {
    matches!(c as u32, 0x30A1..=0x30FA | 0x30FC | 0x31F0..=0x31FF | 0xFF66..=0xFF9F)
}
fn is_ideograph(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

/// The language a tag names: `pt` of `pt_BR`.
fn language_of(lang: Option<&str>) -> String {
    let key = lang.unwrap_or("").trim().to_lowercase().replace('_', "-");
    key.split('-').next().unwrap_or("").to_string()
}

fn function_word(word: &str, lang: Option<&str>) -> bool {
    let key = language_of(lang);
    match FUNCTION_WORDS.iter().find(|w| w.0 == key) {
        Some(w) => w.1.contains(&word),
        None => FUNCTION_WORDS.iter().any(|w| w.1.contains(&word)),
    }
}

/// Whether two characters no line ends between are among the text's: Chinese words.
fn protect_chinese(text: &str, mode: &str, lang: Option<&str>) -> bool {
    mode == "phrase"
        && CHINESE_WORDS.iter().any(|w| text.contains(w))
        && detect_script(text, lang) == "zh"
}

type Atom = (String, bool);

/// _atoms(line): the smallest pieces a line may be divided into, and whether a space stood before
/// each: a word, one Japanese or Chinese character (a katakana word, or a repeated character, whole),
/// an emoji with all that belongs to it.
fn atoms(line: &str, chinese: bool) -> Vec<Atom> {
    let chars: Vec<char> = line.chars().collect();
    let clusters = emoji_clusters(&chars);
    let mut next = clusters.iter().peekable();
    let mut out: Vec<Atom> = vec![];
    let mut word = String::new();
    let (mut spaced, mut pending, mut attach) = (false, false, false);
    let mut i = 0;
    while i < chars.len() {
        if let Some(c) = next.next_if(|c| c.0 == i) {
            if !word.is_empty() {
                out.push((std::mem::take(&mut word), spaced));
            }
            out.push((c.1.iter().collect(), pending));
            (pending, attach) = (false, false);
            i += c.1.len();
            continue;
        }
        let ch = chars[i];
        i += 1;
        if no_space(ch) {
            if !word.is_empty() {
                out.push((std::mem::take(&mut word), spaced));
            }
            let mut ends = out.last().map(|o| o.0.chars().rev()).into_iter().flatten();
            let (last, before) = (ends.next(), ends.next());
            let goes_on = last.is_some_and(|last| {
                let two = [last, ch].iter().collect::<String>();
                (!pending && is_ideograph(ch) && last == ch && before != Some(ch))
                    || (chinese && !pending && CHINESE_WORDS.contains(&two.as_str()))
                    || (!pending && is_katakana_run(ch) && is_katakana_run(last))
                    || attach
                    || is_mark(ch)
            });
            if goes_on {
                out.last_mut().unwrap().0.push(ch);
            } else {
                out.push((ch.to_string(), pending));
                pending = false;
            }
            // (a vowel written before its consonant: Thai and Lao)
            attach = matches!(ch as u32, 0xE40..=0xE44 | 0xEC0..=0xEC4);
        } else if ws(ch) {
            if !word.is_empty() {
                out.push((std::mem::take(&mut word), spaced));
            }
            pending = true;
        } else {
            if word.is_empty() {
                (spaced, pending) = (pending, false);
            }
            word.push(ch);
        }
    }
    if !word.is_empty() {
        out.push((word, spaced));
    }
    out
}

fn split_hyphens(atoms: Vec<Atom>) -> Vec<Atom> {
    let mut out = vec![];
    for (atom, spaced) in atoms {
        let chars: Vec<char> = atom.chars().collect();
        if chars.len() < 3
            || !chars[1..chars.len() - 1]
                .iter()
                .any(|c| HYPHENS.contains(c))
        {
            out.push((atom, spaced));
            continue;
        }
        let mut piece = String::new();
        let mut first = true;
        for (i, ch) in chars.iter().enumerate() {
            piece.push(*ch);
            if HYPHENS.contains(ch) && 0 < i && i < chars.len() - 1 {
                out.push((std::mem::take(&mut piece), first && spaced));
                first = false;
            }
        }
        if !piece.is_empty() {
            out.push((piece, first && spaced));
        }
    }
    out
}

fn slice_atom(atom: &str, max_em: f64) -> Vec<String> {
    let mut pieces: Vec<String> = vec![];
    let mut rest: Vec<char> = atom.chars().collect();
    loop {
        let mut cut = 0;
        let mut all_fit = true;
        for end in 1..=rest.len() {
            let prefix: String = rest[..end].iter().collect();
            if width_em(&prefix) > max_em {
                all_fit = false;
                break;
            }
            if 1 < end && end < rest.len() && HYPHENS.contains(&rest[end - 1]) {
                cut = end;
            }
        }
        if all_fit {
            pieces.push(rest.iter().collect());
            return pieces;
        }
        if cut == 0 {
            break;
        }
        pieces.push(rest[..cut].iter().collect());
        rest = rest[cut..].to_vec();
    }
    let mut cur = String::new();
    for ch in rest {
        let mut candidate = cur.clone();
        candidate.push(ch);
        if !cur.is_empty() && width_em(&candidate) > max_em {
            pieces.push(std::mem::take(&mut cur));
            cur = ch.to_string();
        } else {
            cur = candidate;
        }
    }
    if !cur.is_empty() {
        pieces.push(cur);
    }
    if pieces.is_empty() {
        vec![atom.to_string()]
    } else {
        pieces
    }
}

fn join(left: &str, atom: &str, spaced: bool) -> String {
    if left.is_empty() {
        return atom.to_string();
    }
    format!("{left}{}{atom}", if spaced { " " } else { "" })
}

fn joined(atoms: &[Atom]) -> String {
    let mut s = String::new();
    for (a, sp) in atoms {
        s = join(&s, a, *sp);
    }
    s
}

fn is_weak_line(line: &str) -> bool {
    let stripped = pystrip(line);
    let mut two = stripped.chars();
    let (Some(first), second, more) = (two.next(), two.next(), two.next()) else {
        return true;
    };
    let one = second.is_none();
    if one && (width_em(stripped) < ORPHAN_MIN_EM || char_script(first) == "ja" && is_kana(first)) {
        return true;
    }
    more.is_none()
        && stripped
            .chars()
            .all(|c| category(c).starts_with(['N', 'P', 'S']))
}

fn bare_word(atom: &str) -> String {
    let s: String = atom
        .chars()
        .filter(|c| is_alpha(*c) || *c == '\'')
        .collect();
    s.trim_matches('\'').to_lowercase()
}

/// break_penalty(): how bad it is to end a line between two characters with no space between them.
fn break_penalty(prev: char, next: char, lang: Option<&str>, before: &str, after: &str) -> f64 {
    let mut script = language_of(lang);
    if !matches!(script.as_str(), "ja" | "zh") {
        script = if is_kana(prev) || is_kana(next) {
            "ja".into()
        } else {
            match char_script(next) {
                s @ ("ja" | "zh") => s.into(),
                _ => char_script(prev).into(),
            }
        };
    }
    if JA_NO_LINE_START.contains(next) || JA_NO_LINE_END.contains(prev) || is_mark(next) {
        return PENALTY_FORBIDDEN;
    }
    if prev == next && is_ideograph(prev) {
        return PENALTY_FORBIDDEN;
    }
    if !matches!(script.as_str(), "ja" | "zh") {
        return PENALTY_NEUTRAL;
    }
    if JA_SENTENCE_END.contains(prev) {
        return PENALTY_SENTENCE_END;
    }
    if script == "ja" {
        let starts = after
            .chars()
            .next()
            .is_some_and(|c| JA_PARTICLES.contains(c));
        if starts || JA_PARTICLE_WORDS.iter().any(|w| after.starts_with(w)) {
            return PENALTY_FORBIDDEN;
        }
        let ends = before
            .chars()
            .next_back()
            .is_some_and(|c| JA_PARTICLES.contains(c));
        if ends || JA_PARTICLE_WORDS.iter().any(|w| before.ends_with(w)) {
            return PENALTY_PARTICLE;
        }
        if is_ideograph(prev) && is_hiragana(next) {
            return PENALTY_OKURIGANA;
        }
    }
    if is_ideograph(prev) && is_ideograph(next) {
        return PENALTY_IDEOGRAPHS;
    }
    PENALTY_NEUTRAL
}

fn cut_penalty(atoms: &[Atom], cut: usize, lang: Option<&str>) -> f64 {
    let prev = &atoms[cut - 1].0;
    let next = &atoms[cut].0;
    let (Some(last), Some(first)) = (prev.chars().next_back(), next.chars().next()) else {
        return PENALTY_NEUTRAL;
    };
    if atoms[cut].1 {
        if next.chars().all(|c| !is_alnum(c)) {
            return PENALTY_FORBIDDEN;
        }
        if function_word(&bare_word(prev), lang) {
            return PENALTY_FUNCTION_WORD;
        }
        if function_word(&bare_word(next), lang) {
            return PENALTY_FUNCTION_WORD_START;
        }
        return PENALTY_NEUTRAL;
    }
    if HYPHENS.contains(&last) {
        return PENALTY_NEUTRAL;
    }
    let all = |a: &[Atom]| a.iter().map(|a| a.0.as_str()).collect::<String>();
    break_penalty(last, first, lang, &all(&atoms[..cut]), &all(&atoms[cut..]))
}

fn best_break(atoms: &[Atom], max_em: f64, lang: Option<&str>) -> Option<usize> {
    let mut best: Option<((f64, f64, f64), usize)> = None;
    for cut in 1..atoms.len() {
        let a = joined(&atoms[..cut]);
        let b = joined(&atoms[cut..]);
        let (wa, wb) = (width_em(&a), width_em(&b));
        if wa.max(wb) > max_em {
            continue;
        }
        if is_weak_line(&a) || is_weak_line(&b) {
            continue;
        }
        let key = (cut_penalty(atoms, cut, lang), wa.max(wb), (wa - wb).abs());
        let better = match &best {
            None => true,
            Some((k, _)) => key.partial_cmp(k) == Some(std::cmp::Ordering::Less),
        };
        if better {
            best = Some((key, cut));
        }
    }
    best.map(|b| b.1)
}

/// _kinsoku_atoms(): what may not begin a line goes with what is before it, what may not end one with
/// what is after it.
fn kinsoku_atoms(atoms: Vec<Atom>) -> Vec<Atom> {
    let mut split: Vec<Atom> = vec![];
    for (atom, spaced) in atoms {
        let mut piece = String::new();
        let mut first = true;
        let mut last = None;
        for c in atom.chars() {
            if last.is_some_and(|l| JA_NO_LINE_START.contains(l)) && JA_NO_LINE_END.contains(c) {
                split.push((std::mem::take(&mut piece), first && spaced));
                first = false;
            }
            piece.push(c);
            last = Some(c);
        }
        split.push((piece, first && spaced));
    }
    let mut out: Vec<Atom> = vec![];
    for (atom, spaced) in split {
        let first = atom
            .chars()
            .next()
            .is_some_and(|c| JA_NO_LINE_START.contains(c));
        match out.last_mut() {
            Some(o)
                if !spaced
                    && (first
                        || o.0
                            .chars()
                            .next_back()
                            .is_some_and(|c| JA_NO_LINE_END.contains(c))) =>
            {
                o.0.push_str(&atom)
            }
            _ => out.push((atom, spaced)),
        }
    }
    out
}

fn fix_orphans(
    lines: &[String],
    max_em: f64,
    gaps: &mut [bool],
    kinsoku: bool,
    chinese: bool,
) -> Vec<String> {
    let mut lines = lines.to_vec();
    for _ in 0..lines.len() {
        if lines.len() < 2 {
            break;
        }
        let n = lines.len();
        let tail = atoms(&lines[n - 1], chinese);
        if tail.len() != 1 || width_em(&lines[n - 1]) >= ORPHAN_MIN_EM {
            break;
        }
        let mut prev = atoms(&lines[n - 2], chinese);
        if kinsoku {
            prev = kinsoku_atoms(prev);
        }
        if prev.len() < 2 {
            break;
        }
        let (moved, spaced) = prev[prev.len() - 1].clone();
        let new_prev = joined(&prev[..prev.len() - 1]);
        let new_last = join(&moved, &tail[0].0, gaps[gaps.len() - 1]);
        if width_em(&new_last) > max_em || width_em(&new_prev) < ORPHAN_MIN_EM {
            break;
        }
        lines[n - 2] = new_prev;
        lines[n - 1] = new_last;
        let k = gaps.len() - 1;
        gaps[k] = spaced;
    }
    lines
}

fn fix_weak_lines(lines: &[String], max_em: f64, gaps: &mut [bool], chinese: bool) -> Vec<String> {
    let mut lines = lines.to_vec();
    for i in (1..lines.len()).rev() {
        for _ in 0..lines.len() {
            if !is_weak_line(&lines[i]) {
                break;
            }
            let prev = kinsoku_atoms(atoms(&lines[i - 1], chinese));
            if prev.len() < 2 {
                break;
            }
            let (moved, spaced) = prev[prev.len() - 1].clone();
            let new_prev = joined(&prev[..prev.len() - 1]);
            let new_last = join(&moved, &lines[i], gaps[i - 1]);
            if width_em(&new_last) > max_em
                || is_weak_line(&new_prev)
                || width_em(&new_prev) < ORPHAN_MIN_EM
            {
                break;
            }
            lines[i - 1] = new_prev;
            lines[i] = new_last;
            gaps[i - 1] = spaced;
        }
    }
    lines
}

fn rebalance(lines: &[String], max_em: f64, gaps: &mut [bool]) -> Vec<String> {
    if lines.len() < 2 {
        return lines.to_vec();
    }
    let mut out = lines.to_vec();
    for i in 0..out.len() - 1 {
        let (first, second) = (out[i].clone(), out[i + 1].clone());
        let mut tail = atoms(&second, false);
        if !tail.is_empty() {
            tail[0].1 = gaps[i];
        }
        let mut all = atoms(&first, false);
        all.extend(tail);
        if all.is_empty() || first.chars().chain(second.chars()).any(no_space) {
            continue;
        }
        let mut best: Option<((f64, f64), String, String, bool)> = None;
        for cut in 1..all.len() {
            if !all[cut].1 {
                continue;
            }
            if all[cut].0.chars().all(|c| !is_alnum(c)) {
                continue;
            }
            let a = joined(&all[..cut]);
            let b = joined(&all[cut..]);
            let (wa, wb) = (width_em(&a), width_em(&b));
            if wa.max(wb) > max_em {
                continue;
            }
            let key = (wa.max(wb), (wa - wb).abs());
            let better = match &best {
                None => true,
                Some((k, ..)) => key.partial_cmp(k) == Some(std::cmp::Ordering::Less),
            };
            if better {
                best = Some((key, a, b, all[cut].1));
            }
        }
        if let Some((_, a, b, sp)) = best {
            out[i] = a;
            out[i + 1] = b;
            gaps[i] = sp;
        }
    }
    out
}

fn rebalance_phrase(
    lines: &[String],
    max_em: f64,
    lang: Option<&str>,
    gaps: &mut [bool],
    chinese: bool,
) -> Vec<String> {
    if lines.len() < 2 {
        return lines.to_vec();
    }
    let mut out = lines.to_vec();
    for i in 0..out.len() - 1 {
        let (first, second) = (out[i].clone(), out[i + 1].clone());
        let mut tail = atoms(&second, chinese);
        if !tail.is_empty() {
            tail[0].1 = gaps[i];
        }
        let mut all = atoms(&first, chinese);
        all.extend(tail);
        let mut all = split_hyphens(all);
        if chinese {
            all = kinsoku_atoms(all);
        }
        if all.len() < 2 {
            continue;
        }
        let Some(cut) = best_break(&all, max_em, lang) else {
            continue;
        };
        out[i] = joined(&all[..cut]);
        out[i + 1] = joined(&all[cut..]);
        gaps[i] = all[cut].1;
    }
    out
}

/// Lines filled one after the other, and whether a space stood at each break.
fn greedy_chunks(
    raw: &str,
    max_em: f64,
    slice_overlong: bool,
    sliced: &mut Vec<usize>,
    kinsoku: bool,
    chinese: bool,
) -> (Vec<String>, Vec<bool>) {
    let mut chunk: Vec<String> = vec![];
    let mut breaks: Vec<bool> = vec![];
    let emit = |chunk: &mut Vec<String>, breaks: &mut Vec<bool>, line: String, gap: bool| {
        if !chunk.is_empty() {
            breaks.push(gap);
        }
        chunk.push(line);
    };
    let mut start_line = |chunk: &mut Vec<String>,
                          breaks: &mut Vec<bool>,
                          atom: &str,
                          spaced: bool|
     -> (String, bool) {
        if slice_overlong && width_em(atom) > max_em {
            let pieces = slice_atom(atom, max_em);
            if pieces.len() > 1 {
                sliced.push(pieces.len() - 1);
                emit(chunk, breaks, pieces[0].clone(), spaced);
                for p in &pieces[1..pieces.len() - 1] {
                    emit(chunk, breaks, p.clone(), false);
                }
                return (pieces[pieces.len() - 1].clone(), false);
            }
        }
        (atom.to_string(), spaced)
    };
    let mut current = String::new();
    let mut current_gap = false;
    let all = atoms(raw, chinese);
    for (atom, spaced) in if kinsoku { kinsoku_atoms(all) } else { all } {
        if current.is_empty() {
            (current, current_gap) = start_line(&mut chunk, &mut breaks, &atom, spaced);
            continue;
        }
        let candidate = join(&current, &atom, spaced);
        if width_em(&candidate) > max_em {
            let line = std::mem::take(&mut current);
            emit(&mut chunk, &mut breaks, line, current_gap);
            (current, current_gap) = start_line(&mut chunk, &mut breaks, &atom, spaced);
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        emit(&mut chunk, &mut breaks, current, current_gap);
    }
    (chunk, breaks)
}

fn balance(
    chunk: Vec<String>,
    max_em: f64,
    mode: &str,
    lang: Option<&str>,
    gaps: &[bool],
    chinese: bool,
) -> Vec<String> {
    if chunk.len() < 2 {
        return chunk;
    }
    let mut gaps = gaps.to_vec();
    let (fixed, rebalanced) = if mode == "measured" {
        let fixed = fix_orphans(&chunk, max_em, &mut gaps, false, false);
        let mut copy = gaps.clone();
        let rebalanced = rebalance(&fixed, max_em, &mut copy);
        (fixed, rebalanced)
    } else {
        let fixed = fix_orphans(&chunk, max_em, &mut gaps, true, chinese);
        let fixed = fix_weak_lines(&fixed, max_em, &mut gaps, chinese);
        let mut later = gaps.clone();
        let rebalanced = rebalance_phrase(&fixed, max_em, lang, &mut later, chinese);
        let rebalanced = fix_weak_lines(&rebalanced, max_em, &mut later, chinese);
        (fixed, rebalanced)
    };
    if rebalanced.len() == chunk.len() {
        return rebalanced;
    }
    if fixed.len() == chunk.len() {
        fixed
    } else {
        chunk
    }
}

/// The lines of a text that hold anything.
fn written(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').filter(|l| !pystrip(l).is_empty())
}

/// wrap_text(text, max_em, mode=, lang=, slice_overlong=, sliced=).
pub fn wrap_text(
    text: &str,
    max_em: f64,
    mode: &str,
    lang: Option<&str>,
    slice_overlong: bool,
    sliced: &mut Vec<usize>,
) -> Vec<String> {
    let mut lines = vec![];
    let (phrase, chinese) = (mode == "phrase", protect_chinese(text, mode, lang));
    for raw in written(text) {
        let (chunk, gaps) = greedy_chunks(raw, max_em, slice_overlong, sliced, phrase, chinese);
        lines.extend(balance(chunk, max_em, mode, lang, &gaps, chinese));
    }
    if lines.is_empty() {
        vec![text.to_string()]
    } else {
        lines
    }
}

/// wrap_variants(): the text as it is wrapped, filled line by line, and balanced by width alone.
pub fn wrap_variants(
    text: &str,
    max_em: f64,
    mode: &str,
    lang: Option<&str>,
    slice_overlong: bool,
    sliced: &mut Vec<usize>,
) -> [Vec<String>; 3] {
    let (mut wrapped, mut greedy, mut measured) = (vec![], vec![], vec![]);
    let (phrase, chinese) = (mode == "phrase", protect_chinese(text, mode, lang));
    for raw in written(text) {
        let (chunk, gaps) = greedy_chunks(raw, max_em, slice_overlong, sliced, phrase, chinese);
        greedy.extend(chunk.iter().cloned());
        wrapped.extend(balance(chunk.clone(), max_em, mode, lang, &gaps, chinese));
        if mode == "measured" {
            measured.extend(chunk);
        } else {
            let (plain, gaps) =
                greedy_chunks(raw, max_em, slice_overlong, &mut vec![], false, false);
            measured.extend(balance(plain, max_em, "measured", None, &gaps, false));
        }
    }
    [wrapped, greedy, measured].map(|l| {
        if l.is_empty() {
            vec![text.to_string()]
        } else {
            l
        }
    })
}

/// str.strip() is empty: the text is nothing but whitespace.
pub fn is_blank(text: &str) -> bool {
    text.chars().all(char::is_whitespace)
}

// ---- fonts -----------------------------------------------------------------------------------

/// A face picked because the text needs its script: its file and its family.
pub type ScriptFace = Option<(String, String)>;

/// fonts.font_choice(asked, font_file=, script_file=): the face the text is drawn with.
pub fn font_choice(asked: &str, font_file: Option<&str>, script: &ScriptFace) -> Value {
    if let Some(f) = font_file {
        return json!({"asked": f, "file": f, "family": null, "how": "font_file", "substituted": false});
    }
    if let Some((file, family)) = script {
        return json!({"asked": asked, "file": file, "family": family, "how": "script", "substituted": false});
    }
    match crate::analysis::resolve_font(asked) {
        None => font_by_name(asked),
        Some((file, family, substituted)) => json!({"asked": asked, "file": file,
            "family": family, "how": "resolved", "substituted": substituted, "via": crate::os::FONT_VIA}),
    }
}

/// font_choice(..., renderer="libass"): on Windows libass finds the family itself, so no file is
/// known for it here.
pub fn libass_font_choice(
    asked: &str,
    font_file: Option<&str>,
    script: &ScriptFace,
    bold: bool,
) -> Value {
    if font_file.is_some() || (script.is_none() && !bold && !crate::os::WINDOWS) {
        return font_choice(asked, font_file, script);
    }
    if crate::os::WINDOWS {
        return match script {
            Some(_) => font_choice(asked, None, script),
            None => font_by_name(asked),
        };
    }
    let Some((file, family)) = script else {
        let mut found = font_choice(&format!("{asked}:bold"), None, &None);
        found["asked"] = json!(asked);
        if found["how"] == "by_name" {
            found["family"] = json!(asked);
        }
        return found;
    };
    // the bold face of the family, where there is one
    let heavy = bold
        .then(|| crate::analysis::resolve_font(&format!("{family}:bold")))
        .flatten()
        .filter(|f| !f.2);
    let file = heavy.map_or_else(|| file.clone(), |f| f.0);
    font_choice(asked, None, &Some((file, family.clone())))
}

/// drawtext.BIDI_SCRIPTS: read from right to left.
pub const BIDI_SCRIPTS: [&str; 2] = ["ar", "he"];

/// Was this ffmpeg built with fribidi, which drawtext orders right-to-left text with?
fn built_with_fribidi() -> bool {
    static KNOWN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *KNOWN.get_or_init(|| {
        let Some(exe) = crate::runner::which("ffmpeg") else {
            return false;
        };
        for flag in ["-buildconf", "-version"] {
            let cmd = [exe.clone(), "-hide_banner".into(), flag.into()];
            let Some(out) = crate::runner::capture_plain(&cmd, Some(10.0), false) else {
                return false;
            };
            let text = out.stdout + &out.stderr;
            if out.code == 0 && !is_blank(&text) {
                return text.contains("--enable-libfribidi");
            }
        }
        false
    })
}

/// drawtext.needs_shaping(script): drawtext cannot draw it; libass can.
pub fn needs_shaping(script: &str) -> bool {
    SHAPING_SCRIPTS.contains(&script) || (BIDI_SCRIPTS.contains(&script) && !built_with_fribidi())
}

/// drawtext.shaping_refusal(script)
pub fn shaping_refusal(script: &str) -> &'static str {
    if BIDI_SCRIPTS.contains(&script) {
        "cannot be shaped by drawtext on this ffmpeg build (it was built without libfribidi, which drawtext needs for right-to-left order and Arabic joining; a build with it draws this text)"
    } else {
        "cannot be shaped by drawtext on any ffmpeg build (the marks are reordered by harfbuzz, which drawtext does not use)"
    }
}

fn font_by_name(asked: &str) -> Value {
    json!({"asked": asked, "file": null, "family": asked, "how": "by_name", "substituted": null})
}

/// fonts.record_font_choice(choice): a substituted font recorded as a fallback.
pub fn record_font_choice(choice: &Value) {
    if choice["substituted"] == true {
        record_fallback(
            &format!(
                "font: '{}' is not installed here; drawing with {} ({}) instead",
                crate::py::py_str(&choice["asked"]),
                choice["family"]
                    .as_str()
                    .filter(|f| !f.is_empty())
                    .unwrap_or("?"),
                crate::py::py_str(&choice["file"])
            ),
            "font_substituted",
            vec![
                ("asked", choice["asked"].clone()),
                ("file", choice["file"].clone()),
                ("family", choice["family"].clone()),
                ("via", choice["via"].clone()),
            ],
        );
    }
}

/// drawtext_fontfile(path): `fontfile=<path>`. On Windows drawtext opens the file through the C
/// runtime's ANSI calls, so a path outside ASCII is given in its 8.3 form, or, where the volume
/// keeps none, as a copy under an ASCII name in the run's private directory.
pub fn drawtext_fontfile(path: &str) -> String {
    use crate::os;
    let option = |p: &str| format!("fontfile={}", crate::decision::escape_filter_path(p));
    let file = std::path::Path::new(path);
    if !os::WINDOWS || path.is_ascii() || !file.is_file() {
        return option(path);
    }
    if let Some(short) = os::short_path(path).filter(|s| s.is_ascii()) {
        return option(&short);
    }
    let dry = st().dry_run;
    let dir = crate::runner::text_tmpdir(!dry);
    let dir = if dir.is_ascii() {
        dir
    } else {
        os::short_path(&dir).unwrap_or(dir)
    };
    let (size, mtime) = std::fs::metadata(path).map_or((0, 0), |m| (m.len(), os::mtime_ns(&m)));
    let key = crate::stagecache::sha1_hex(format!("{path}|{size}|{mtime}").as_bytes());
    let ext = os::ext_of(path).to_lowercase();
    let copy = os::path_join(&dir, &format!("font_{}{ext}", &key[..16]));
    let warn = |msg: String| {
        crate::state::warn(&msg, "font_path_not_ascii", vec![("font", json!(path))]);
        option(path)
    };
    if !copy.is_ascii() {
        return warn(format!(
            "font: {path} is not an ASCII path and no ASCII copy could be placed; drawtext may not open it on Windows (move the font to a folder named in ASCII)"
        ));
    }
    if !dry
        && !std::path::Path::new(&copy).exists()
        && let Err(e) = crate::files::copy(path, &copy)
    {
        let e = crate::pyjson::os_error(&e, path);
        return warn(format!(
            "font: could not copy {path} to an ASCII path ({e}); drawtext may not open it on Windows (move the font to a folder named in ASCII)"
        ));
    }
    record_fallback(
        &format!(
            "font: {path} is not an ASCII path, which drawtext cannot open on Windows; drawing with a copy at {copy}"
        ),
        "font_path_copied",
        vec![("font", json!(path)), ("file", json!(copy))],
    );
    option(&copy)
}

/// repr() of a bytes value, as Python prints b'...'.
pub fn bytes_repr(b: &[u8]) -> String {
    let q = if b.contains(&b'\'') && !b.contains(&b'"') {
        '"'
    } else {
        '\''
    };
    let mut s = format!("b{q}");
    for &c in b {
        match c {
            b'\\' => s.push_str("\\\\"),
            b'\t' => s.push_str("\\t"),
            b'\n' => s.push_str("\\n"),
            b'\r' => s.push_str("\\r"),
            c if c as char == q => {
                s.push('\\');
                s.push(q);
            }
            0x20..=0x7e => s.push(c as char),
            c => s.push_str(&format!("\\x{c:02x}")),
        }
    }
    s.push(q);
    s
}

const FONT_MAGIC: [&[u8]; 12] = [
    b"\x00\x01\x00\x00",
    b"OTTO",
    b"true",
    b"typ1",
    b"ttcf",
    b"wOFF",
    b"wOF2",
    b"%!PS-AdobeFont",
    b"%!FontType1",
    b"\x80\x01",
    b"STARTFONT",
    b"\x01fcp",
];

/// fonts.require_font_file(path, label): a font file that is there and starts like a font.
pub fn require_font_file(path: &str, label: &str) {
    let input = |msg: String, hint: Option<String>| -> ! {
        die_with(
            "input",
            msg,
            DieOpts {
                hint,
                ..Default::default()
            },
        )
    };
    if !std::path::Path::new(path).is_file() {
        input(format!("{label} {path}: no such file"), None);
    }
    let head: Vec<u8> = match std::fs::File::open(path) {
        Ok(f) => {
            use std::io::Read;
            let mut buf = vec![];
            let _ = f.take(16).read_to_end(&mut buf);
            buf
        }
        Err(e) => {
            let text = e.to_string();
            let msg = text.split(" (os error").next().unwrap_or(&text).to_string();
            input(format!("{label} {path} cannot be read: {msg}"), None)
        }
    };
    let lower = path.to_lowercase();
    if FONT_MAGIC.iter().any(|m| head.starts_with(m))
        || lower.ends_with(".dfont")
        || (lower.ends_with(".pcf.gz") && head.starts_with(b"\x1f\x8b"))
    {
        return;
    }
    input(
        format!(
            "{label} {path} is not a font file (it starts with {}, which no TrueType, OpenType, WOFF, Type 1, BDF or PCF font does): drawing with it would fall back to another face without a word",
            bytes_repr(&head[..head.len().min(8)])
        ),
        Some(
            "name a .ttf, .otf or .ttc file (fc-list lists the installed ones), or --font FAMILY"
                .into(),
        ),
    );
}

/// runner.refuse_bad_lang(value, flag): a font/line-break language hint (LANG_HINT_RE).
pub fn refuse_bad_lang(value: Option<&str>, flag: &str) {
    let Some(v) = value.filter(|v| !v.is_empty()) else {
        return;
    };
    let ok = (|| {
        let b = v.as_bytes();
        let head = b.iter().take_while(|c| c.is_ascii_alphabetic()).count();
        if !(2..=3).contains(&head) {
            return false;
        }
        let mut i = head;
        while i < b.len() {
            if b[i] != b'-' && b[i] != b'_' {
                return false;
            }
            let n = b[i + 1..]
                .iter()
                .take_while(|c| c.is_ascii_alphanumeric())
                .count();
            if !(2..=8).contains(&n) {
                // a longer run is fine only when it splits into groups: it cannot, no separator
                return false;
            }
            i += 1 + n;
        }
        true
    })();
    if !ok {
        die_with(
            "input",
            format!(
                "{flag}: '{v}' is not a language code (two or three letters, optionally with a region, e.g. en, ja, pt-BR, ja_JP)"
            ),
            DieOpts::default(),
        );
    }
}

/// ffmpeg_release(): (major, minor, patch) of a tagged release, None for a git/vendor build.
pub fn ffmpeg_release() -> Option<(i64, i64, i64)> {
    let exe = crate::runner::which("ffprobe")?;
    let out = crate::runner::capture_plain(
        &[exe, "-version".into()],
        Some(crate::runner::probe_limit()),
        false,
    )?;
    let i = out.stdout.find("ffprobe version")?;
    let rest = out.stdout[i + "ffprobe version".len()..].trim_start_matches([' ', '\t']);
    if rest.len() == out.stdout[i + "ffprobe version".len()..].len() {
        return None; // \s+ needs one
    }
    let rest = rest.strip_prefix('n').unwrap_or(rest);
    let num = |s: &str| -> Option<(i64, usize)> {
        let d: String = s.chars().take_while(char::is_ascii_digit).collect();
        Some((d.parse().ok()?, d.len()))
    };
    let (major, n1) = num(rest)?;
    let rest = rest[n1..].strip_prefix('.')?;
    let (minor, n2) = num(rest)?;
    let rest = &rest[n2..];
    let patch = rest
        .strip_prefix('.')
        .and_then(num)
        .map(|p| p.0)
        .unwrap_or(0);
    Some((major, minor, patch))
}

/// drawtext_draws_newline_glyph(): 8.0, 8.0.1 and 8.1.0 draw a box at each line break.
pub fn drawtext_draws_newline_glyph() -> bool {
    matches!(ffmpeg_release(), Some((8, 0, 0) | (8, 0, 1) | (8, 1, 0)))
}

/// is_multiline(text): draws as more than one line.
pub fn is_multiline(text: &str) -> bool {
    let cleaned = text.replace("\r\n", "\n").replace('\r', "\n");
    cleaned.trim_end_matches('\n').contains('\n')
}

/// Any drawtext textfile this run registered holds more than one line (_DRAWTEXT_PENDING).
pub fn pending_multiline() -> bool {
    st().pending_files
        .iter()
        .any(|(_, body)| is_multiline(body))
}

/// emoji.resolve_emoji_assets(flag, None, brand): the first directory named, refused when it is
/// not one.
pub fn resolve_emoji_assets(flag: Option<&str>, brand: Option<&Value>) -> Option<String> {
    let b = brand.cloned().unwrap_or(Value::Null);
    let styles = &b["styles"]["caption"];
    let env = std::env::var("FFMPEG_SKILL_EMOJI_ASSETS").ok();
    let candidates: Vec<(Value, &str)> = vec![
        (json!(flag), "--emoji-assets"),
        (
            styles["emoji_assets"].clone(),
            "brand.json styles.caption.emoji_assets",
        ),
        (b["emoji_assets"].clone(), "brand.json emoji_assets"),
        (json!(env), "FFMPEG_SKILL_EMOJI_ASSETS"),
    ];
    for (value, wher) in candidates {
        if !crate::decision::truthy(&value) {
            continue;
        }
        let text = crate::py::py_str(&value);
        if !std::path::Path::new(&text).is_dir() {
            die_with(
                "input",
                format!("{wher}: {text} is not a readable directory -- {EMOJI_ASSET_HINT}"),
                DieOpts::default(),
            );
        }
        return Some(text);
    }
    None
}

/// repr() for a message (kept here so the tools need not import py for it).
pub fn quoted(s: &str) -> String {
    repr(s)
}

/// One line's drawtext metrics as drawtext_line_metrics() reads them.
#[derive(Clone, Copy, Debug)]
pub struct LineMetrics {
    pub w: f64,
    pub top: f64,
    pub bottom: f64,
    pub lh: f64,
}

/// drawtext_line_metrics(lines, font_opt, fontsize): each line's drawtext metrics as this ffmpeg
/// measures it ALONE, on one line, where the 8.0/8.0.1/8.1.0 newline bug cannot reach it (None
/// for an empty line). drawtext's y expression print()s them, one drawtext per line on a generated
/// one-frame picture, the line files in a temporary directory removed afterwards; it runs under
/// --dry-run too (run_analysis, recorded), and the last value of each line wins.
pub fn drawtext_line_metrics(
    lines: &[String],
    font_opt: &str,
    fontsize: i128,
) -> Vec<Option<LineMetrics>> {
    let mut out: Vec<Option<LineMetrics>> = vec![None; lines.len()];
    let td = crate::runner::make_temp_dir("ffmpeg-skill-measure-");
    let mut chain = vec![];
    for (i, line) in lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let cleaned = crate::py::drawtext_clean(line);
        let name = format!("t_{}.txt", &crate::py::sha256_hex(cleaned.as_bytes())[..16]);
        let path = crate::os::path_join(&td, &name);
        if !std::path::Path::new(&path).exists() {
            let wrote = crate::os::write_private(&path, &cleaned);
            wrote.unwrap_or_else(|e| crate::runner::no_room(&e));
        }
        chain.push(format!(
            "drawtext=textfile={}:expansion=none:{font_opt}:fontsize={fontsize}:x=0:y='print({},16)+print(text_w,16)+print(top_a,16)+print(bottom_d,16)+print(lh,16)'",
            crate::decision::escape_filter_path(&path),
            -(1000 + i as i64)
        ));
    }
    if chain.is_empty() {
        let _ = std::fs::remove_dir_all(&td);
        st().temp_dirs.retain(|d| d != &td);
        return out;
    }
    let cmd: Vec<String> = [
        crate::runner::require_tool("ffmpeg").as_str(),
        "-hide_banner",
        "-nostdin",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=16x16:r=1",
        "-frames:v",
        "1",
        "-vf",
        &chain.join(","),
        "-f",
        "null",
        "-",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let proc = crate::analysis::run_analysis(cmd, true, true);
    let _ = std::fs::remove_dir_all(&td);
    st().temp_dirs.retain(|d| d != &td);
    let mut current: Option<usize> = None;
    let mut values: std::collections::HashMap<usize, Vec<f64>> = Default::default();
    // 8.x prefixes each value with "[Eval @ 0x...] ", 6.1 prints it bare
    for raw in proc.stderr.split('\n') {
        let mut ln = raw.trim_end_matches([' ', '\t', '\r', '\x0b', '\x0c']);
        if let Some(rest) = ln.strip_prefix("[Eval @ ")
            && let Some(k) = rest.find(']')
            && !rest[..k].contains('\n')
            && rest[k + 1..].starts_with(' ')
        {
            ln = &rest[k + 2..];
        }
        let Some(v) = parse_print_value(ln) else {
            continue;
        };
        if v <= -1000.0 && v == v.trunc() {
            let c = (-v) as usize - 1000;
            current = Some(c);
            values.insert(c, vec![]);
        } else if let Some(c) = current {
            values.entry(c).or_default().push(v);
        }
    }
    for (i, line) in lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        match values.get(&i) {
            Some(got) if got.len() == 4 => {
                out[i] = Some(LineMetrics {
                    w: got[0],
                    top: got[1],
                    bottom: got[2],
                    lh: got[3],
                })
            }
            _ => die_with(
                "ffmpeg",
                "could not measure a line of --text with drawtext (no print() output from ffmpeg)",
                DieOpts::default(),
            ),
        }
    }
    out
}

/// One value drawtext's print() logged: `-?[0-9]+(\.[0-9]+)?`, `-?nan` or `-?inf`, as float().
fn parse_print_value(s: &str) -> Option<f64> {
    let body = s.strip_prefix('-').unwrap_or(s);
    let neg = body.len() != s.len();
    let v = match body {
        "nan" => f64::NAN,
        "inf" => f64::INFINITY,
        _ => {
            let (int, frac) = match body.split_once('.') {
                Some((a, b)) => (a, Some(b)),
                None => (body, None),
            };
            if int.is_empty() || !int.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            if let Some(f) = frac
                && (f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()))
            {
                return None;
            }
            body.parse::<f64>().ok()?
        }
    };
    Some(if neg { -v } else { v })
}
