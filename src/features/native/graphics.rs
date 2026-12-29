//! motion-graphics csvrows.py. Generate requests for text fitting and
//! placement. Parsing CSV does not establish that the rendered text fits.
use super::*;
use std::collections::BTreeSet;

fn rows(s: &str) -> Result<Vec<Vec<String>>, String> {
    let mut data = vec![];
    let mut row = vec![];
    let mut cell = String::new();
    let mut quoted = false;
    let mut closed = false;
    let mut chars = s
        .trim_start_matches('\u{feff}')
        .chars()
        .chain(['\n'])
        .peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"')
                } else {
                    quoted = false;
                    closed = true
                }
            } else {
                cell.push(c)
            }
        } else if matches!(c, ',' | '\r' | '\n') {
            if c == '\r' && chars.peek() == Some(&'\n') {
                chars.next();
            }
            if c != ',' && row.is_empty() && cell.is_empty() && !closed {
                continue;
            }
            row.push(cell.trim().to_string());
            cell.clear();
            closed = false;
            check(row.len() <= 7, "too many CSV columns")?;
            if c != ',' {
                data.push(std::mem::take(&mut row));
                check(data.len() <= 1024, "too many CSV rows")?
            }
        } else if c == '"' && cell.is_empty() && !closed {
            quoted = true
        } else {
            check(!closed && c != '"', "invalid CSV quoting")?;
            cell.push(c)
        }
    }
    check(
        !quoted && !data.is_empty(),
        "unclosed quote or missing CSV header",
    )?;
    Ok(data)
}
pub(super) fn lower_thirds(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        text: String,
        video: String,
        output: String,
        fit_width: u32,
        max_lines: Option<u8>,
        min_scale: Option<f64>,
        start: Option<f64>,
        duration: Option<f64>,
        gap: Option<f64>,
    }
    let r: Request = parse(doc)?;
    let (lines, scale) = (r.max_lines.unwrap_or(2), r.min_scale.unwrap_or(0.6));
    let (mut t, dur, gap) = (
        r.start.unwrap_or(0.),
        r.duration.unwrap_or(4.),
        r.gap.unwrap_or(0.5),
    );
    check(
        !r.video.is_empty()
            && !r.output.is_empty()
            && r.video != r.output
            && (16..=7680).contains(&r.fit_width)
            && (1..=6).contains(&lines)
            && (0.3..=1.).contains(&scale)
            && t >= 0.
            && dur > 0.
            && gap >= 0.,
        "invalid path, fit or timing",
    )?;
    let data = rows(&r.text)?;
    let fields: Vec<_> = data[0].iter().map(|v| v.to_ascii_lowercase()).collect();
    check(
        fields.iter().any(|k| k == "name")
            && fields.iter().all(|k| {
                matches!(
                    k.as_str(),
                    "id" | "name" | "title" | "start" | "end" | "lang" | "profile"
                )
            })
            && fields.iter().collect::<BTreeSet<_>>().len() == fields.len(),
        "expected unique CSV columns including name",
    )?;
    let mut elements = vec![];
    let mut ids = BTreeSet::new();
    for (n, row) in data.iter().enumerate().skip(1) {
        if row.iter().all(String::is_empty) {
            continue;
        }
        check(
            row.len() <= fields.len() && elements.len() < 64,
            "unexpected field or too many elements",
        )?;
        let get = |k: &str| {
            fields
                .iter()
                .position(|v| v == k)
                .and_then(|i| row.get(i))
                .filter(|s| !s.is_empty())
                .cloned()
        };
        let seconds = |k: &str, default: f64| {
            get(k).map_or(Ok(default), |v| {
                v.parse::<f64>().map_err(|_| format!("invalid CSV {k}"))
            })
        };
        let start = seconds("start", t)?;
        let end = seconds("end", start + dur)?;
        let id = get("id").unwrap_or_else(|| format!("lt{n:02}"));
        check(
            start >= 0. && start < end && end <= 1e9 && ids.insert(id.clone()),
            "invalid CSV timeline or duplicate id",
        )?;
        let mut fit = json!({"width":r.fit_width,"max_lines":lines,"min_scale":scale});
        if let Some(lang) = get("lang") {
            fit["lang"] = json!(lang)
        }
        if let Some(profile) = get("profile") {
            check(profile == "ja-kinsoku", "unknown fit profile")?;
            fit["profile"] = json!(profile)
        }
        let mut params = json!({"name":get("name").ok_or("missing name")?});
        if let Some(title) = get("title") {
            params["title"] = json!(title)
        }
        elements.push(json!({"id":id,"type":"lower_third","start":start,"end":end,"parameters":params,"fit":fit}));
        t = end + gap;
    }
    check(!elements.is_empty(), "no lower thirds")?;
    Ok(
        json!({"schema":"motion-graphics/request@1","video":{"path":r.video},"output":{"path":r.output,"overwrite":false},"elements":elements}),
    )
}
