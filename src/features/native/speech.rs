//! Word runs and line fitting. All boundaries in seconds, indices half-open.
use super::*;
use ffskill::{
    chars::{casefold, category},
    round_to,
};
use std::collections::BTreeSet;
use unicode_normalization::UnicodeNormalization;

fn norm(s: &str) -> String {
    let mut out = String::new();
    for c in casefold(&s.nfkc().collect::<String>()).chars() {
        if matches!(c, '〜' | '~' | 'ー') {
            if !out.is_empty() && !out.ends_with('ー') {
                out.push('ー')
            }
        } else if !c.is_whitespace() && !category(c).starts_with(['P', 'Z', 'C']) {
            out.push(c)
        }
    }
    out
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields, default)]
struct Lexicon {
    presets: Vec<String>,
    words: Vec<String>,
    keep: Vec<String>,
}
#[derive(Deserialize)]
struct Word {
    start: f64,
    end: f64,
    text: String,
}
/// audio-production fillers.py, ADR-18/25. Content words are opt-in.
pub(super) fn fillers(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        words: Vec<Word>,
        duration: f64,
        pad: f64,
        merge_gap: f64,
        lexicon: Lexicon,
    }
    let Request {
        words,
        duration,
        pad,
        merge_gap,
        lexicon,
    } = parse(doc)?;
    check(
        duration > 0.
            && (0.0..=0.5).contains(&pad)
            && (0.0..=2.).contains(&merge_gap)
            && words.windows(2).all(|w| w[0].end <= w[1].start)
            && words.iter().all(|w| w.start >= 0. && w.end > w.start),
        "expected sorted timed words and nonnegative padding",
    )?;
    let mut lex = BTreeSet::new();
    for preset in lexicon.presets {
        let tokens = match preset.as_str() {
            // sounds only: 那个 and 就是 are words too, and are asked for by name
            "zh" => {
                let (_, sounds) = ffskill::text_tables::FILLER_WORDS
                    .iter()
                    .find(|l| l.0 == "zh")
                    .unwrap();
                lex.extend(sounds.iter().map(|s| norm(s)));
                continue;
            }
            "en" => "um umm uh uhh uhm erm er hmm mm ah",
            "ja" => "えー えーと えーっと えっと えと あー あのー そのー うーん んー ええと",
            _ => return Err(format!("unknown preset {preset}")),
        };
        lex.extend(tokens.split_whitespace().map(norm));
    }
    lex.extend(lexicon.words.iter().map(|s| norm(s)));
    for w in lexicon.keep {
        lex.remove(&norm(&w));
    }
    lex.remove("");
    check(!lex.is_empty(), "explicit filler lexicon required")?;
    let tokens: Vec<_> = words.iter().map(|w| norm(&w.text)).collect();
    let (mut i, mut prev_end) = (0, 0);
    let mut runs = vec![];
    let mut ambiguous = vec![];
    let mut ranges: Vec<[f64; 2]> = vec![];
    while i < words.len() {
        let mut hit = None;
        for j in (i + 1..=words.len().min(i + 3)).rev() {
            if words[i..j].windows(2).any(|w| w[1].start - w[0].end > 0.05) {
                continue;
            }
            let key = tokens[i..j].concat();
            if lex.contains(&key) {
                if matches!(key.as_str(), "あの" | "その" | "まあ" | "なんか") {
                    ambiguous.push([i, j]);
                }
                hit = Some(j);
                break;
            }
        }
        let Some(j) = hit else {
            i += 1;
            continue;
        };
        runs.push([i, j]);
        let (start, end) = (words[i].start, words[j - 1].end);
        let lo = if i > 0 { words[i - 1].end } else { 0. };
        let hi = words.get(j).map_or(duration, |w| w.start);
        let s = (start - pad).max(lo.min(start));
        let e = (end + pad).min(hi.max(end)).min(duration);
        if e - s > 1e-6 {
            if let Some(last) = ranges.last_mut()
                && (s <= last[1] + 1e-9 || prev_end == i && s - last[1] <= merge_gap + 1e-9)
            {
                last[1] = last[1].max(e)
            } else {
                ranges.push([s, e])
            }
            prev_end = j;
        }
        i = j;
    }
    let spans: Vec<_> = ranges
        .iter()
        .map(|[a, b]| json!({"start":round_to(*a,6),"end":round_to(*b,6)}))
        .collect();
    Ok(json!({"runs":runs,"ambiguous":ambiguous,"spans":spans}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cue {
    index: u64,
    start: f64,
    end: f64,
    measured: Option<f64>,
}
fn ms(t: f64) -> f64 {
    round_to(t, 3)
}
fn tempo(ratio: f64) -> f64 {
    round_to(ratio * 1000., 6).ceil() / 1000.
}
fn line(c: &Cue, limit: f64, max: f64) -> Value {
    let window = c.end - c.start;
    let room = (limit - c.start).max(0.);
    let mut d = json!({"index":c.index,"cue_start":ms(c.start),"cue_end":ms(c.end),"slot":ms(window),"room":ms(room),"measured":c.measured.map(ms),"status":"unfit","reason":null,"tempo":null,"needed_tempo":null,"fitted":null,"start":null,"end":null,"slack":null,"overrun":null,"excess":null});
    let Some(m) = c.measured else {
        d["reason"] = json!("not_measured");
        return d;
    };
    if m < 0.05 {
        d["reason"] = json!("empty_clip");
        return d;
    }
    if room <= 0.001 {
        d["reason"] = json!("empty_slot");
        d["excess"] = json!(ms(m / max - room));
        return d;
    }
    let speed = if window > 0.001 && m <= (window + 0.001).min(room) {
        1.
    } else {
        let target = if window > 0.001 && tempo(m / window) <= max + 1e-9 {
            window
        } else {
            room
        };
        tempo(m / target).max(1.)
    };
    if speed > max + 1e-9 {
        d["reason"] = json!("over_limit");
        d["needed_tempo"] = json!(tempo(m / room));
        d["excess"] = json!(ms(m / max - room));
        return d;
    }
    let end = c.start + m / speed;
    d["status"] = json!(if speed == 1. { "fit" } else { "tempo" });
    d["tempo"] = json!(speed);
    d["needed_tempo"] = json!(speed);
    d["start"] = json!(ms(c.start));
    d["end"] = json!(ms(end));
    d["fitted"] = json!(ms(m / speed));
    d["slack"] = json!(ms((c.end - end).max(0.)));
    d["overrun"] = json!(ms((end - c.end).max(0.)));
    d
}
/// dubbing timing.py. Plan only, no voice cloning or inference.
pub(super) fn timing(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        cues: Vec<Cue>,
        max_tempo: f64,
        max_overrun: f64,
    }
    let Request {
        cues,
        max_tempo,
        max_overrun,
    } = parse(doc)?;
    check(
        (1.0..=2.).contains(&max_tempo)
            && (0.0..=5.).contains(&max_overrun)
            && cues.len() <= 2000
            && cues.windows(2).all(|v| v[0].end <= v[1].start)
            && cues.iter().all(|c| {
                c.start >= 0.
                    && c.start < c.end
                    && c.end <= 1e9
                    && c.measured.is_none_or(|t| (0.0..=1e9).contains(&t))
            }),
        "invalid timing limits or overlapping cues",
    )?;
    let mut lines = vec![];
    let mut unfit = vec![];
    let mut overruns = vec![];
    let (mut cursor, mut fit, mut sped, mut peak) = (0f64, 0, 0, None::<f64>);
    let mut last = None;
    for (i, c) in cues.iter().enumerate() {
        let limit =
            (c.end + max_overrun).min(cues.get(i + 1).map_or(f64::INFINITY, |next| next.start));
        let mut row = line(c, limit, max_tempo);
        if let Some(speed) = row["tempo"].as_f64() {
            if speed == 1. {
                fit += 1
            } else {
                sped += 1
            }
            peak = Some(peak.unwrap_or_default().max(speed));
            row["lead"] = json!(ms((ms(c.start) - cursor).max(0.)));
            cursor = row["end"].as_f64().unwrap();
            last = Some(i);
            if row["overrun"].as_f64().unwrap() > 0. {
                overruns.push(c.index)
            }
        } else {
            let mut issue = json!({});
            for k in [
                "index",
                "reason",
                "measured",
                "room",
                "needed_tempo",
                "excess",
            ] {
                issue[k] = row[k].clone()
            }
            unfit.push(issue);
        }
        lines.push(row);
    }
    let total = cursor.max(cues.last().map_or(0., |c| c.end));
    if let Some(i) = last {
        lines[i]["tail"] = json!(ms(total - cursor))
    }
    Ok(
        json!({"lines":lines,"unfit":unfit,"total":ms(total),"limits":{"max_tempo":max_tempo,"max_overrun":max_overrun,"slow_down":false,"tempo_step":0.001,"epsilon":0.001,"min_clip":0.05},"summary":{"lines":cues.len(),"fit":fit,"tempo":sped,"unfit":unfit.len(),"all_fit":unfit.is_empty(),"max_tempo_used":peak,"overruns":overruns}}),
    )
}

pub(super) fn blocks(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        frames: u64,
        rate: u64,
        block_seconds: Option<f64>,
    }
    let Request {
        frames,
        rate,
        block_seconds,
    } = parse(doc)?;
    let seconds = block_seconds.unwrap_or(600.);
    check(
        (15.0..=3600.).contains(&seconds) && (1..=768000).contains(&rate) && frames > 0,
        "invalid block size, frames or rate",
    )?;
    let size = (seconds * rate as f64).round_ties_even() as u64;
    let overlap = 4 * rate;
    let count = if frames <= size {
        1
    } else {
        (frames - overlap).div_ceil(size - overlap)
    };
    check(count <= 100000, "too many blocks")?;
    let step = frames.saturating_sub(overlap).div_ceil(count);
    let blocks: Vec<_> = (0..count)
        .map(|k| [k * step, frames.min((k + 1) * step + overlap)])
        .collect();
    Ok(json!({"blocks":blocks,"overlap_frames":overlap}))
}
