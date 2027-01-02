//! What a character is, as 4.x asks Python: its category, its script, whether it is an emoji and what
//! belongs to one. The tables are in text_tables.rs.

use crate::text_tables::*;

fn within(table: &[(u32, u32)], c: char) -> bool {
    let c = c as u32;
    let i = table.partition_point(|r| r.0 <= c);
    i > 0 && c <= table[i - 1].1
}

/// unicodedata.category(c)
pub fn category(c: char) -> &'static str {
    let i = CATEGORY.partition_point(|r| r.0 <= c as u32);
    CATEGORIES[CATEGORY[i - 1].1 as usize]
}

/// unicodedata.combining(c) != 0
pub fn combining(c: char) -> bool {
    within(COMBINING, c)
}
pub fn is_upper(c: char) -> bool {
    within(UPPER, c)
}
pub fn is_digit(c: char) -> bool {
    within(DIGIT, c)
}
pub fn is_alnum(c: char) -> bool {
    within(ALNUM, c)
}
pub fn is_alpha(c: char) -> bool {
    category(c).starts_with('L')
}

/// unicodedata.bidirectional(c) in ("R", "AL")
pub fn right_to_left(c: char) -> bool {
    within(RIGHT_TO_LEFT, c)
}

/// The digit a character of any script stands for, as Python's int() and float() read it: `３` is 3.
pub fn decimal(c: char) -> Option<char> {
    if c.is_ascii() || category(c) != "Nd" {
        return c.is_ascii_digit().then_some(c);
    }
    // a script's digits are ten in a row, from its zero
    let i = CATEGORY.partition_point(|r| r.0 <= c as u32);
    char::from_digit((c as u32 - CATEGORY[i - 1].0) % 10, 10)
}

/// `text` with every digit in ASCII.
pub fn plain_digits(text: &str) -> String {
    text.chars().map(|c| decimal(c).unwrap_or(c)).collect()
}

/// str.casefold()
pub fn casefold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match CASEFOLD.binary_search_by_key(&(c as u32), |f| f.0) {
            Ok(i) => out.push_str(CASEFOLD[i].1),
            Err(_) => out.extend(c.to_lowercase()),
        }
    }
    out
}

const VS15: char = '\u{FE0E}';
const VS16: char = '\u{FE0F}';
const ZWJ: char = '\u{200D}';
const KEYCAP: char = '\u{20E3}';

fn skin(c: char) -> bool {
    ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)
}
fn regional(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}
/// What goes on with an emoji and begins none.
fn tail(c: char) -> bool {
    matches!(c, ZWJ | VS16 | KEYCAP) || skin(c)
}

/// emoji._is_emoji_char(c)
pub fn is_emoji(c: char) -> bool {
    within(EMOJI, c)
}

/// emoji_clusters(text): each emoji with the marks, joined signs and flags that belong to it, and the
/// number of the character it begins at. A sign that is text unless asked for otherwise is none.
pub fn emoji_clusters(text: &[char]) -> Vec<(usize, Vec<char>)> {
    let mut out = vec![];
    let at = |i: usize| text.get(i).copied();
    let by_default = |c: char| within(EMOJI_TEXT_DEFAULT, c);
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        if (c as u32) < 0x80 && !matches!(c, '0'..='9' | '#' | '*') {
            i += 1;
            continue;
        }
        let start = i;
        let begins = is_emoji(c) && !tail(c)
            || by_default(c) && at(i + 1).is_some_and(|n| n == VS16 || skin(n));
        let mut j = i + 1;
        if begins {
            if at(j) == Some(VS15) {
                i = j + 1;
                continue;
            }
        } else if matches!(c, '0'..='9' | '#' | '*') {
            if at(j) == Some(VS16) {
                j += 1;
            }
            if at(j) != Some(KEYCAP) {
                i += 1;
                continue;
            }
            j += 1;
        } else {
            i += 1;
            continue;
        }
        while let Some(n) = at(j) {
            if matches!(n, VS16 | KEYCAP) || skin(n) {
                j += 1;
            } else if n == ZWJ
                && at(j + 1).is_some_and(|m| !tail(m) && (is_emoji(m) || by_default(m)))
            {
                j += 2;
            } else if j == start + 1 && regional(c) && regional(n)
                || c == '\u{1f3f4}' && ('\u{e0020}'..='\u{e007f}').contains(&n)
            {
                // the flag of a country, or the black one with the letters of a part of one
                j += 1;
            } else {
                break;
            }
        }
        out.push((start, text[start..j].to_vec()));
        i = j;
    }
    out
}

/// has_emoji(text)
pub fn has_emoji(text: &str) -> bool {
    !text.is_ascii() && !emoji_clusters(&text.chars().collect::<Vec<_>>()).is_empty()
}

/// fonts.char_script(c): `ja`, `zh`, `ko`, `ar` ..., `emoji`, or `latin` for all that has none.
pub fn char_script(c: char) -> &'static str {
    let cp = c as u32;
    if cp < 0x80 {
        return "latin";
    }
    if is_emoji(c) {
        return "emoji";
    }
    let of = |r: &&(&'static str, &[(u32, u32)])| r.1.iter().any(|(a, b)| (*a..=*b).contains(&cp));
    match SCRIPT_RANGES.iter().find(of).map(|r| r.0) {
        Some("kana") => "ja",
        Some("han") => "zh",
        Some(s) => s,
        None => "latin",
    }
}

/// fonts.detect_script(text, lang): the script most of its letters are in. Kana makes Han Japanese; Han
/// alone is what `lang` says.
pub fn detect_script(text: &str, lang: Option<&str>) -> &'static str {
    let mut counts: Vec<(&'static str, usize)> = vec![];
    let mut kana = false;
    for c in text.chars() {
        let s = char_script(c);
        if matches!(s, "latin" | "emoji") {
            continue;
        }
        kana |= matches!(c as u32, 0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F);
        match counts.iter_mut().find(|n| n.0 == s) {
            Some(n) => n.1 += 1,
            None => counts.push((s, 1)),
        }
    }
    if kana {
        let of = |k: &str| counts.iter().find(|n| n.0 == k).map_or(0, |n| n.1);
        let both = of("ja") + of("zh");
        // (in the order they were met; Python's dict keeps `ja` where it stood, or puts it last)
        counts.retain(|n| n.0 != "zh");
        match counts.iter_mut().find(|n| n.0 == "ja") {
            Some(n) => n.1 = both,
            None => counts.push(("ja", both)),
        }
    }
    let mut best: Option<(&'static str, usize)> = None;
    for n in &counts {
        if best.is_none_or(|b| n.1 > b.1) {
            best = Some(*n);
        }
    }
    let Some((best, _)) = best else {
        return "latin";
    };
    let hint = lang.unwrap_or("").trim().to_lowercase().replace('_', "-");
    match hint.split('-').next() {
        Some("ja") if !kana && best == "zh" => "ja",
        Some("ko") if !kana && best == "zh" => "ko",
        _ => best,
    }
}

/// fonts.script_in_text(text, wanted): the script in it that `wanted` says yes to: its main one, or
/// that of any letter beside it.
pub fn script_in_text(text: &str, wanted: impl Fn(&str) -> bool) -> Option<&'static str> {
    let letters = text
        .chars()
        .filter(|c| category(*c).starts_with(['L', 'M']))
        .map(char_script);
    std::iter::once(detect_script(text, None))
        .chain(letters)
        .find(|s| wanted(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_digit_of_any_script_is_a_digit() {
        assert_eq!(plain_digits("０-１２.５ ٣ ९ 𝟗x²"), "0-12.5 3 9 9x²");
    }

    #[test]
    fn casefold_goes_further_than_lower_case() {
        assert_eq!(casefold("Straße ΣΑΣ ﬁ İ"), "strasse σασ fi i̇");
    }
}
