//! Where a line may break. Languages that put spaces between words break at them; Japanese, Chinese
//! and Thai do not, and a break in the middle of a word or before a particle is the first thing a
//! reader notices. The models are BudouX's (`assets/breaks`, Apache-2.0): small tables that score
//! each gap between two characters.

use std::collections::HashMap;
use std::sync::OnceLock;

type Table = HashMap<String, HashMap<String, i64>>;

struct Model {
    table: Table,
    total: i64,
}

fn model(text: &'static str, cell: &'static OnceLock<Model>) -> &'static Model {
    cell.get_or_init(|| {
        let table: Table = serde_json::from_str(text).expect("a break table of the program");
        let total = table.values().flat_map(|g| g.values()).sum();
        Model { table, total }
    })
}

fn phrases_of(lang: &str) -> Option<&'static Model> {
    static JA: OnceLock<Model> = OnceLock::new();
    static HANS: OnceLock<Model> = OnceLock::new();
    static HANT: OnceLock<Model> = OnceLock::new();
    static TH: OnceLock<Model> = OnceLock::new();
    match lang {
        "ja" => Some(model(include_str!("../assets/breaks/ja.json"), &JA)),
        "th" => Some(model(include_str!("../assets/breaks/th.json"), &TH)),
        "zh-hant" | "zh-tw" | "zh-hk" | "yue" => {
            Some(model(include_str!("../assets/breaks/zh-hant.json"), &HANT))
        }
        "zh" | "zh-hans" | "zh-cn" => {
            Some(model(include_str!("../assets/breaks/zh-hans.json"), &HANS))
        }
        _ => None,
    }
}

/// A character that belongs to the one before it: a combining mark, a joiner, a small vowel sign.
fn joins_previous(before: char, c: char) -> bool {
    c == '\u{200d}'
        || before == '\u{200d}'
        || matches!(c,
            '\u{0300}'..='\u{036f}' | '\u{0e31}' | '\u{0e33}'..='\u{0e3a}' | '\u{0e47}'..='\u{0e4e}'
            | '\u{0eb1}' | '\u{0eb3}'..='\u{0ebc}' | '\u{0ec8}'..='\u{0ece}' | '\u{3099}' | '\u{309a}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{ff9e}' | '\u{ff9f}' | '\u{1f3fb}'..='\u{1f3ff}'
            | '\u{e0100}'..='\u{e01ef}')
}

/// The scored gaps of `chars` (BudouX's parser): the indexes a phrase starts at, 0 left out.
fn scored(chars: &[char], m: &Model) -> Vec<usize> {
    let n = chars.len();
    let get = |k: &str, a: usize, b: usize| -> i64 {
        let key: String = chars[a..b].iter().collect();
        m.table
            .get(k)
            .and_then(|g| g.get(&key))
            .copied()
            .unwrap_or(0)
    };
    let mut out = vec![];
    for i in 1..n {
        let mut s = 0;
        if i > 2 {
            s += get("UW1", i - 3, i - 2) + get("TW1", i - 3, i);
        }
        if i > 1 {
            s += get("UW2", i - 2, i - 1) + get("BW1", i - 2, i) + get("TW2", i - 2, i + 1);
        }
        s += get("UW3", i - 1, i) + get("UW4", i, i + 1) + get("BW2", i - 1, i + 1);
        if i + 1 < n {
            s += get("UW5", i + 1, i + 2) + get("BW3", i, i + 2) + get("TW3", i - 1, i + 2);
        }
        if i + 2 < n {
            s += get("UW6", i + 2, i + 3) + get("TW4", i, i + 3);
        }
        if 2 * s > m.total && !joins_previous(chars[i - 1], chars[i]) {
            out.push(i);
        }
    }
    out
}

/// A closing mark, a small kana or a mark of length: never the first character of a line.
pub fn never_first(c: char) -> bool {
    "、。，．,.!?！？:;：；)）]］}｝」』】〉》〕’”…‥ー～〜・ゝゞ々ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ%％‰°℃"
        .contains(c)
}

/// An opening mark: never the last character of a line.
pub fn never_last(c: char) -> bool {
    "(（[［{｛「『【〈《〔‘“¥$＄#＃@＠".contains(c)
}

/// The language a text is written in as far as line breaks care, from its characters: `ja`, `zh`,
/// `th` or `` (spaces between words).
pub fn script_of(text: &str) -> &'static str {
    let (mut kana, mut han, mut thai, mut all) = (0, 0, 0, 0);
    for c in text.chars().filter(|c| c.is_alphabetic()) {
        all += 1;
        match c {
            '\u{3041}'..='\u{30ff}' | '\u{ff66}'..='\u{ff9f}' => kana += 1,
            '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' => han += 1,
            '\u{0e00}'..='\u{0e7f}' => thai += 1,
            _ => {}
        }
    }
    match () {
        _ if 2 * thai > all => "th",
        _ if kana > 0 && 3 * (kana + han) > all => "ja",
        _ if 3 * han > all => "zh",
        _ => "",
    }
}

/// `text` cut into the pieces a line may break between. Joined together they are the text again: a
/// space stays at the end of the piece before it. `lang` is a whisper-style code; `` is read from
/// the text.
pub fn pieces(text: &str, lang: &str) -> Vec<String> {
    let lang = lang.to_ascii_lowercase();
    let lang = if phrases_of(&lang).is_some() && !script_of(text).is_empty() {
        lang
    } else {
        script_of(text).to_string()
    };
    let chars: Vec<char> = text.chars().collect();
    let mut cuts: Vec<usize> = vec![];
    if let Some(m) = phrases_of(&lang) {
        cuts = scored(&chars, m);
    }
    for i in 1..chars.len() {
        if chars[i - 1].is_whitespace() && !chars[i].is_whitespace() {
            cuts.push(i);
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    cuts.retain(|&i| {
        !never_first(chars[i])
            && !never_last(chars[i - 1])
            && !joins_previous(chars[i - 1], chars[i])
            && !chars[i].is_whitespace()
    });
    let mut out = vec![];
    let mut from = 0;
    for to in cuts.into_iter().chain([chars.len()]) {
        if to > from {
            out.push(chars[from..to].iter().collect());
        }
        from = to;
    }
    out
}

/// `piece`, which no line has room for, in the smallest pieces a line may still break between: each letter
/// but a mark that may not begin a line, or one that belongs to the letter before it. The last way out:
/// a word broken anywhere can be read, one that runs out of the picture cannot.
pub fn apart(piece: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut last = ' ';
    for c in piece.chars() {
        let stays =
            never_first(c) || never_last(last) || joins_previous(last, c) || c.is_whitespace();
        match out.last_mut() {
            Some(l) if stays => l.push(c),
            _ => out.push(c.into()),
        }
        last = c;
    }
    out
}

/// Whether a line breaks inside `piece`, `wide` where there is room for `widest`. Writing that has no spaces
/// between its words does; a long word of the others is drawn smaller, down to half of its size.
pub fn has_to_break(piece: &str, wide: f32, widest: f32) -> bool {
    let whole = |c: &char| matches!(c, '\u{1100}'..='\u{11ff}' | '\u{ac00}'..='\u{d7a3}');
    let one = !script_of(piece).is_empty() || piece.chars().any(|c| whole(&c));
    wide > if one { widest } else { 2.0 * widest }
}

/// `text` cut into its words, spaces kept at the end of the word before. Japanese has a model of its
/// own for this; Chinese and Thai are cut at their phrases, which are close to words.
pub fn words(text: &str, lang: &str) -> Vec<String> {
    static JA: OnceLock<Model> = OnceLock::new();
    if lang != "ja" && script_of(text) != "ja" {
        return pieces(text, lang);
    }
    let m = model(include_str!("../assets/breaks/ja_word.json"), &JA);
    let chars: Vec<char> = text.chars().collect();
    let mut cuts = scored(&chars, m);
    cuts.extend((1..chars.len()).filter(|&i| chars[i - 1].is_whitespace()));
    cuts.sort_unstable();
    cuts.dedup();
    cuts.retain(|&i| {
        !never_first(chars[i]) && !never_last(chars[i - 1]) && !chars[i].is_whitespace()
    });
    let mut out = vec![];
    let mut from = 0;
    for to in cuts.into_iter().chain([chars.len()]) {
        if to > from {
            out.push(chars[from..to].iter().collect());
        }
        from = to;
    }
    out
}

/// Whether words of this language are written with nothing between them.
pub fn unspaced(lang: &str) -> bool {
    matches!(
        lang.split('-').next().unwrap_or(""),
        "ja" | "zh" | "yue" | "th" | "lo" | "my" | "km"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn japanese_breaks_between_phrases() {
        assert_eq!(
            pieces("今日は三つの例を紹介しますね。", "ja"),
            ["今日は", "三つの", "例を", "紹介しますね。"]
        );
        // BudouX's own example
        assert_eq!(pieces("今日は天気です。", ""), ["今日は", "天気です。"]);
    }

    #[test]
    fn japanese_words_are_smaller_than_phrases() {
        let w = words("今日は三つの例を紹介しますね。", "ja");
        assert_eq!(w.concat(), "今日は三つの例を紹介しますね。");
        assert!(w.len() > 4 && w[0] == "今日", "{w:?}");
    }

    #[test]
    fn a_word_no_line_has_room_for_comes_apart_between_letters() {
        assert_eq!(apart("看看效果。"), ["看", "看", "效", "果。"]);
        assert_eq!(apart("「東京」へ"), ["「東", "京」", "へ"]);
        assert_eq!(apart("걷는지 "), ["걷", "는", "지 "]);
        assert!(has_to_break("이영상에서", 11.0, 10.0));
        assert!(!has_to_break("Donaudampfschiff", 19.0, 10.0));
        assert!(has_to_break("https://example.com/a/b/c", 21.0, 10.0));
    }

    #[test]
    fn a_line_never_starts_with_a_closing_mark() {
        for p in pieces("「東京」（日本）で、すごーい！と言った。", "ja") {
            assert!(!never_first(p.chars().next().unwrap()), "{p}");
        }
    }

    #[test]
    fn spaces_stay_with_the_word_before() {
        assert_eq!(
            pieces("Hello there, you", "en"),
            ["Hello ", "there, ", "you"]
        );
        assert_eq!(pieces("", "en"), Vec::<String>::new());
    }

    #[test]
    fn thai_and_chinese_break_inside_a_run_without_spaces() {
        assert!(pieces("วันนี้อากาศดี", "th").len() > 1);
        assert!(pieces("今天天气很好，我们去公园吧", "zh").len() > 2);
        assert_eq!(
            pieces("今天天气很好，我们去公园吧", "zh").concat(),
            "今天天气很好，我们去公园吧"
        );
    }
}
