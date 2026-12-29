//! Generate ASS events for libass. Ruby is drawn on its own layer.
use super::*;
fn escape(t: &str) -> String {
    t.replace('\\', "\\\u{2060}")
        .replace('{', "\\{")
        .replace('}', "\\}")
        .replace('\n', "\\N")
}
fn timestamp(time: f64) -> String {
    let n = (100. * time).round_ties_even() as u64;
    format!(
        "{}:{:02}:{:02}.{:02}",
        n / 360000,
        n / 6000 % 60,
        n / 100 % 60,
        n % 100
    )
}
pub(super) fn render(d: &Document, lang: &str) -> Answer {
    let w = d
        .width
        .filter(|n| (1..=32768).contains(n))
        .ok_or("ASS requires width")?;
    let h = d
        .height
        .filter(|n| (1..=32768).contains(n))
        .ok_or("ASS requires height")?;
    let font = d
        .font
        .as_deref()
        .unwrap_or(match lang {
            "ja" => "Noto Sans CJK JP",
            "zh" => "Noto Sans CJK SC",
            "ko" => "Noto Sans CJK KR",
            _ => "DejaVu Sans",
        })
        .trim();
    check(
        !font.is_empty() && !font.contains(',') && !font.chars().any(char::is_control),
        "invalid ASS font",
    )?;
    let scale = |v: f64| (v * h as f64 / 288.).round_ties_even().max(1.);
    let (size, outline, margin, lr) = (
        scale(24.),
        scale(2.),
        scale(30.),
        (w as f64 * 0.05).round_ties_even().max(1.),
    );
    let mut text = format!(
        r#"[Script Info]
; written by subtitle-skill
ScriptType: v4.00+
PlayResX: {w}
PlayResY: {h}
WrapStyle: 2
ScaledBorderAndShadow: yes
YCbCr Matrix: None

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,{font},{size},&H00FFFFFF,&H00FFFFFF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,{outline},0,2,{lr},{lr},{margin},1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
"#
    );
    let advance = |s: &str| {
        s.chars()
            .map(|c| size / 1.448 * if lines::width(c) == 3 { 1. } else { 0.5 })
            .sum::<f64>()
    };
    for c in &d.cues {
        let start = timestamp(c.start);
        let end = timestamp(c.end);
        check(start != end, "cue disappears at ASS precision")?;
        let top = match d
            .positions
            .as_ref()
            .and_then(|p| p.get(&c.id))
            .map(String::as_str)
        {
            None | Some("bottom") => false,
            Some("top") => true,
            _ => return Err("expected top or bottom".into()),
        };
        let mut tags = String::new();
        if let Some(s) = &c.style {
            check(
                s.vertical != Some(true)
                    && s.line.is_none()
                    && s.size.is_none()
                    && s.position.is_none()
                    && s.align.is_none(),
                "ASS accepts top/bottom positions and horizontal text",
            )?;
            if s.bold == Some(true) {
                tags.push_str("\\b1")
            }
            if s.italic == Some(true) {
                tags.push_str("\\i1")
            }
            if let Some(v) = &s.color {
                let rgb = color(v)?.to_ascii_uppercase();
                write!(tags, "\\c&H{}{}{}&", &rgb[4..], &rgb[2..4], &rgb[..2]).unwrap()
            }
        }
        let event = format!("{start},{end},Default,,0,0,0,,");
        let parts = parts(c)?;
        if c.ruby.is_none() {
            let body = parts.iter().map(|v| v.0.as_str()).collect::<String>();
            let prefix = if top { "{\\an8}" } else { "" };
            let style = if tags.is_empty() {
                tags
            } else {
                format!("{{{tags}}}")
            };
            writeln!(text, "Dialogue: 0,{event}{prefix}{style}{}", escape(&body)).unwrap();
            continue;
        }
        let mut lines = vec![vec![]];
        for (base, reading) in &parts {
            for (i, part) in base.split('\n').enumerate() {
                if i > 0 {
                    lines.push(vec![])
                }
                lines.last_mut().unwrap().push((part, reading));
            }
        }
        let ruby = (size * 0.5).round_ties_even().max(1.);
        let pitch = size * 1.25 + ruby;
        let cx = w as f64 / 2.;
        for (i, line) in lines.iter().enumerate() {
            let y = if top {
                margin + (i + 1) as f64 * pitch
            } else {
                h as f64 - margin - (lines.len() - 1 - i) as f64 * pitch
            };
            let body = line.iter().map(|v| v.0).collect::<String>();
            writeln!(
                text,
                "Dialogue: 0,{event}{{\\an2\\pos({cx:.0},{y:.0}){tags}}}{}",
                escape(&body)
            )
            .unwrap();
            let mut x = cx - advance(&body) / 2.;
            for (base, read) in line {
                let length = advance(base);
                if let Some(s) = read {
                    let (rx, ry) = (x + length / 2., y - size * 0.95);
                    writeln!(
                        text,
                        "Dialogue: 1,{event}{{\\an2\\pos({rx:.0},{ry:.0})\\fs{ruby}{tags}}}{}",
                        escape(s)
                    )
                    .unwrap()
                }
                x += length
            }
        }
    }
    Ok(json!({"format":"ass","text":text}))
}
