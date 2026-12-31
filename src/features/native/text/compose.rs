use super::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};
mod ass;
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct Style {
    bold: Option<bool>,
    italic: Option<bool>,
    vertical: Option<bool>,
    color: Option<String>,
    align: Option<String>,
    line: Option<f64>,
    size: Option<f64>,
    position: Option<f64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ruby {
    base: String,
    text: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cue {
    id: String,
    start: f64,
    end: f64,
    text: String,
    style: Option<Style>,
    speaker: Option<String>,
    ruby: Option<Vec<Ruby>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    format: String,
    id: String,
    language: String,
    cues: Vec<Cue>,
    max_width: Option<f64>,
    legacy_codepoint_wrap: Option<bool>,
    width: Option<u32>,
    height: Option<u32>,
    font: Option<String>,
    positions: Option<BTreeMap<String, String>>,
}
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn valid(s: &str) -> bool {
    !s.trim().is_empty()
        && s.chars()
            .all(|c| matches!(c, '\t' | '\n') || c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}'))
}
fn color(c: &str) -> Result<String, String> {
    let s = c.trim();
    let s = s
        .strip_prefix('#')
        .or_else(|| s.strip_prefix("0x"))
        .unwrap_or(s);
    check(
        s.len() == 6 && s.bytes().all(|c| c.is_ascii_hexdigit()),
        "expected RRGGBB",
    )?;
    Ok(s.to_ascii_lowercase())
}
fn parts(c: &Cue) -> Result<Vec<(String, Option<String>)>, String> {
    let mut result = vec![];
    let mut rest = c.text.as_str();
    if let Some(s) = &c.speaker {
        check(valid(s) && !s.contains('\n'), "invalid speaker")?;
        result.push((format!("{s}: "), None))
    }
    if let Some(items) = &c.ruby {
        check(!items.is_empty(), "empty ruby list")?;
        for r in items {
            check(
                valid(&r.base)
                    && valid(&r.text)
                    && !r.base.contains('\n')
                    && !r.text.contains('\n'),
                "invalid ruby annotation",
            )?;
            let (left, right) = rest
                .split_once(&r.base)
                .ok_or("ruby base missing, split or out of order")?;
            if !left.is_empty() {
                result.push((left.into(), None))
            }
            result.push((r.base.clone(), Some(r.text.clone())));
            rest = right;
        }
    }
    if !rest.is_empty() {
        result.push((rest.into(), None))
    }
    Ok(result)
}
fn pct(x: f64) -> String {
    format!("{}%", (x * 1000.).round_ties_even() / 1000.)
}
fn geometry(s: &Style) -> String {
    if s.vertical == Some(true) {
        return r#"tts:origin="80% 10%" tts:extent="15% 80%" tts:displayAlign="before" tts:writingMode="tbrl""#.into();
    }
    let w = s.size.unwrap_or(80.).max(1.);
    let x = (s.position.unwrap_or(50.) - w / 2.).clamp(0., 100. - w);
    let (y, h, display) = if let Some(line) = s.line {
        let y = line.min(99.);
        (y, 100. - y, "before")
    } else {
        (10., 80., "after")
    };
    format!(
        r#"tts:origin="{} {}" tts:extent="{} {}" tts:displayAlign="{display}""#,
        pct(x),
        pct(y),
        pct(w),
        pct(h)
    )
}
fn clock(t: f64, sep: char) -> String {
    let n = (t * 1000.).round_ties_even() as u64;
    format!(
        "{:02}:{:02}:{:02}{sep}{:03}",
        n / 3600000,
        n / 60000 % 60,
        n / 1000 % 60,
        n % 1000
    )
}
pub(super) fn generate(doc: &Value) -> Answer {
    let mut d: Document = parse(doc)?;
    let format = d.format.as_str();
    let xml = matches!(format, "ttml" | "ebu-tt-d");
    check(
        xml || matches!(format, "srt" | "vtt" | "ass"),
        "unknown subtitle format",
    )?;
    check(
        valid(&d.id)
            && d.language.split('-').all(|s| {
                !s.is_empty() && s.len() <= 8 && s.bytes().all(|c| c.is_ascii_alphanumeric())
            }),
        "invalid document id or language",
    )?;
    check(
        format == "ass"
            || d.width.is_none() && d.height.is_none() && d.font.is_none() && d.positions.is_none(),
        "canvas settings require ASS",
    )?;
    let primary = d.language.split('-').next().unwrap().to_ascii_lowercase();
    let mut ids = BTreeSet::new();
    let mut rows = String::new();
    let mut regions = BTreeMap::new();
    let mut alignments = BTreeSet::new();
    let mut spans = vec![];
    let mut positioned = 0;
    check(
        d.legacy_codepoint_wrap.is_none() || d.max_width.is_some(),
        "legacy_codepoint_wrap requires max_width",
    )?;
    let mut advanced = d.max_width.is_some();
    d.cues.sort_by(|a, b| {
        a.start
            .total_cmp(&b.start)
            .then(a.end.total_cmp(&b.end))
            .then(a.id.cmp(&b.id))
    });
    for c in &mut d.cues {
        check(
            valid(&c.id)
                && valid(&c.text)
                && c.start >= 0.
                && c.end <= 1e9
                && (c.start * 1000.).round_ties_even() < (c.end * 1000.).round_ties_even()
                && ids.insert(c.id.clone()),
            "invalid time, text or duplicate cue id",
        )?;
        if let Some(width) = d.max_width {
            let anchors = |cue: &Cue| -> Result<Vec<usize>, String> {
                let mut at = 0;
                let mut result = vec![];
                for (text, reading) in parts(cue)? {
                    if reading.is_some() {
                        result.push(at);
                    }
                    at += text.chars().filter(|c| !c.is_whitespace()).count();
                }
                Ok(result)
            };
            let before = anchors(c)?;
            let bases: Vec<_> = c.ruby.iter().flatten().map(|r| r.base.as_str()).collect();
            c.text = lines::wrap(
                &c.text,
                &primary,
                width,
                d.legacy_codepoint_wrap.unwrap_or(false),
                &bases,
            )?
            .join("\n");
            check(valid(&c.text), "empty reflowed cue")?;
            check(
                anchors(c)? == before,
                "wrapping would move ruby to another occurrence",
            )?
        }
        advanced |= c.ruby.is_some() || c.style.is_some() || c.speaker.is_some();
    }
    if format == "ass" {
        return ass::render(&d, &primary);
    }
    let plain = Style::default();
    for (i, c) in d.cues.iter().enumerate() {
        let s = c.style.as_ref().unwrap_or(&plain);
        let align = s.align.as_deref().unwrap_or("center");
        check(
            matches!(align, "left" | "center" | "right")
                && [s.position, s.line, s.size]
                    .into_iter()
                    .flatten()
                    .all(|n| (0.0..=100.).contains(&n)),
            "invalid alignment or percentage",
        )?;
        let sep = if format == "srt" { ',' } else { '.' };
        let (start, end) = (clock(c.start, sep), clock(c.end, sep));
        let mut body = String::new();
        // SubRip has no way to write a sign of its markup: players and FFmpeg show "&lt;" as it stands.
        // A mark of no width behind a "<" that would begin a tag keeps it a plain sign.
        let literal = |text: &str| {
            if format == "srt" {
                let mut out = String::new();
                for (i, c) in text.char_indices() {
                    out.push(c);
                    let rest = &text[i + c.len_utf8()..];
                    if c == '<'
                        && rest
                            .trim_start()
                            .starts_with(|n: char| n == '/' || n.is_ascii_alphabetic())
                        && rest.contains('>')
                    {
                        out.push('\u{2060}');
                    }
                }
                out
            } else {
                esc(text)
            }
        };
        for (base, reading) in parts(c)? {
            let x = literal(&base);
            if let Some(r) = reading {
                let r = literal(&r);
                match format{
 "ttml"=>write!(body,r#"<span tts:ruby="container"><span tts:ruby="base">{x}</span><span tts:ruby="text">{r}</span></span>"#),
 "vtt"=>write!(body,"<ruby>{x}<rt>{r}</rt></ruby>"),
 _ if matches!(primary.as_str(),"ja"|"ko"|"zh")=>write!(body,"{x}（{r}）"),
 _=>write!(body,"{x} ({r})")
 }.unwrap();
            } else {
                body.push_str(&x)
            }
        }
        if !xml {
            check(
                !body.lines().any(|l| l.trim().is_empty()) && s.color.is_none(),
                "empty line or unsupported subtitle color",
            )?;
            if s.bold == Some(true) {
                body = format!("<b>{body}</b>")
            }
            if s.italic == Some(true) {
                body = format!("<i>{body}</i>")
            }
            if i > 0 {
                rows.push('\n')
            }
            let mut settings = String::new();
            if format == "srt" {
                check(
                    s.align.is_none()
                        && s.line.is_none()
                        && s.position.is_none()
                        && s.size.is_none()
                        && s.vertical.is_none(),
                    "unsupported SRT style",
                )?;
                writeln!(rows, "{}", i + 1).unwrap()
            } else {
                if advanced {
                    check(
                        !c.id.contains(['\n', '\r']) && !c.id.contains("-->"),
                        "invalid WebVTT id",
                    )?;
                    writeln!(rows, "{}", c.id).unwrap()
                }
                if s.align.is_some() {
                    write!(settings, " align:{align}").unwrap()
                }
                for (k, n) in [("position", s.position), ("line", s.line), ("size", s.size)] {
                    if let Some(v) = n {
                        write!(settings, " {k}:{v}%").unwrap()
                    }
                }
                if s.vertical == Some(true) {
                    settings.push_str(" vertical:rl")
                }
            }
            writeln!(rows, "{start} --> {end}{settings}\n{body}").unwrap();
            continue;
        }
        let mut key = String::from("cue-");
        for ch in c.id.chars() {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-') {
                key.push(ch)
            } else {
                write!(key, "_x{:04X}_", ch as u32).unwrap()
            }
        }
        alignments.insert(align);
        let shape = geometry(s);
        let region = regions.entry(shape.clone()).or_insert_with(|| {
            if shape == geometry(&plain) {
                "bottom".into()
            } else {
                positioned += 1;
                format!("r{positioned}")
            }
        });
        let mut attr = String::new();
        if s.bold == Some(true) {
            attr.push_str(r#" tts:fontWeight="bold""#)
        }
        if s.italic == Some(true) {
            attr.push_str(r#" tts:fontStyle="italic""#)
        }
        if let Some(v) = &s.color {
            write!(attr, " tts:color=\"#{}\"", color(v)?).unwrap()
        }
        let style = if attr.is_empty() {
            String::new()
        } else {
            let id = spans.iter().position(|x| *x == attr).unwrap_or_else(|| {
                spans.push(attr);
                spans.len() - 1
            });
            format!(" style=\"s_span{}\"", id + 1)
        };
        let body = body.replace('\n', "<br/>");
        writeln!(rows,r#"      <p xml:id="{key}" begin="{start}" end="{end}" region="{region}" style="s_base s_{align}"><span{style}>{body}</span></p>"#).unwrap();
    }
    let text = if xml {
        if alignments.is_empty() {
            alignments.insert("center");
            regions.insert(geometry(&plain), "bottom".into());
        }
        let mut styles = String::new();
        for a in alignments {
            writeln!(
                styles,
                r#"      <style xml:id="s_{a}" tts:textAlign="{a}"/>"#
            )
            .unwrap()
        }
        for (i, attr) in spans.iter().enumerate() {
            writeln!(styles, "      <style xml:id=\"s_span{}\"{attr}/>", i + 1).unwrap()
        }
        let mut layout = String::new();
        let mut regions = regions.into_iter().collect::<Vec<_>>();
        regions.sort_by(|a, b| a.1.cmp(&b.1));
        for (shape, id) in regions {
            writeln!(
                layout,
                r#"      <region xml:id="{id}" {shape} tts:overflow="visible"/>"#
            )
            .unwrap()
        }
        let title = esc(&d.id);
        let language = &d.language;
        if format == "ttml" {
            format!(
                include_str!("../ttml.xml"),
                language = language,
                title = title,
                styles = styles,
                layout = layout,
                rows = rows
            )
        } else {
            format!(
                include_str!("../ebu-tt-d.xml"),
                language = language,
                title = title,
                styles = styles,
                layout = layout,
                rows = rows
            )
        }
    } else if format == "vtt" {
        format!(
            "WEBVTT\n\n{rows}{}",
            if advanced && !rows.is_empty() {
                "\n"
            } else {
                ""
            }
        )
    } else {
        if advanced && !rows.is_empty() {
            rows.push('\n')
        }
        rows
    };
    Ok(json!({"text":text,"format":format}))
}
