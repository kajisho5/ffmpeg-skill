//! Keep the full line in every event. Hiding the suffix preserves the
//! centered anchor and avoids slicing combining marks or emoji sequences.
use super::*;
use unicode_segmentation::UnicodeSegmentation;

pub(super) fn validate(text: &str, font: &str, color: &str) -> Result<(), String> {
    if text.trim().is_empty()
        || text.chars().any(char::is_control)
        || text.len() > 2048
        || text.graphemes(true).count() > 100
    {
        return Err("expected 1–100 printable characters in typewriter".into());
    }
    if font.trim().is_empty()
        || !font
            .chars()
            .all(|c| c.is_alphanumeric() || " -_".contains(c))
        || color.len() != 6
        || !color.bytes().all(|v| v.is_ascii_hexdigit())
    {
        return Err("invalid typewriter font or RRGGBB color".into());
    }
    Ok(())
}
fn stamp(cs: usize) -> String {
    format!("0:{:02}:{:02}.{:02}", cs / 6000, cs / 100 % 60, cs % 100)
}
pub(super) fn script(
    text: &str,
    font: &str,
    color: &str,
    span: usize,
    reveal: usize,
    (width, height): (u32, u32),
) -> String {
    let parts: Vec<_> = text
        .grapheme_indices(true)
        .map(|(i, g)| i + g.len())
        .collect();
    let n = parts.len();
    let size = (height / 9).min((width * 4 / 5) / (n as u32)).max(1);
    let rgb = captions::ass_color(color, 0);
    let mut data=format!("[Script Info]
ScriptType: v4.00+
PlayResX: {width}
PlayResY: {height}
WrapStyle: 2
[V4+ Styles]
Format: Name,Fontname,Fontsize,PrimaryColour,SecondaryColour,OutlineColour,BackColour,Bold,Italic,Underline,StrikeOut,ScaleX,ScaleY,Spacing,Angle,BorderStyle,Outline,Shadow,Alignment,MarginL,MarginR,MarginV,Encoding
Style: Type,{font},{size},{rgb},{rgb},&H00000000,&H00000000,-1,0,0,0,100,100,0,0,1,1,0,5,0,0,0,1
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
    let at = |i: usize| {
        if i == n {
            span + 1
        } else if n == 1 {
            reveal
        } else {
            (reveal as f64 * i as f64 / (n - 1) as f64).round() as usize
        }
    };
    for (i, end) in parts.into_iter().enumerate() {
        if at(i + 1) <= at(i) {
            continue;
        }
        let mut left = captions::ass_escape(&text[..end]);
        if left.ends_with('\\') {
            left.push('\u{200b}'); // or it would take the brace of the mark behind it
        }
        let right = captions::ass_escape(&text[end..]);
        data.push_str(&format!(
            "Dialogue: 0,{},{},Type,,0,0,0,,{left}{{\\alpha&HFF&}}{right}\n",
            stamp(at(i)),
            stamp(at(i + 1))
        ));
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_single_grapheme_appears_at_the_word() {
        for text in ["A", "e\u{301}", "日"] {
            let data = script(text, "Sans", "FFFFFF", 25, 10, (640, 360));
            assert_eq!(data.matches("Dialogue:").count(), 1);
            assert!(data.contains("Dialogue: 0,0:00:00.10,"));
        }
    }

    #[test]
    fn a_backslash_does_not_open_the_mark_behind_it() {
        let data = script(r"C:\new", "Sans", "FFFFFF", 25, 10, (640, 360));
        assert!(!data.contains(r"\{\alpha"), "{data}");
    }

    #[test]
    fn combining_marks_stay_with_their_letter_and_full_text_lands_on_frame_eleven() {
        let data = script("e\u{301}日", "Sans", "FFFFFF", 25, 11, (640, 360));
        let events: Vec<_> = data
            .lines()
            .filter(|s| s.starts_with("Dialogue:"))
            .collect();
        assert_eq!(events.len(), 2);
        assert!(events[0].ends_with("e\u{301}{\\alpha&HFF&}日"));
        assert!(events[1].starts_with("Dialogue: 0,0:00:00.11,"));
    }
}
