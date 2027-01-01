//! What the review page is told, as JSON: about the source, and about a plan. The page's own planner
//! reads the first back, so it plans from the very same numbers.

use crate::breaks;
use crate::captions;
use crate::edit::{Edit, STYLES};
use crate::facts::{Clip, Face, Heard, Look, Seen, Word, Written};
use crate::pages::{Page, Unit};
use crate::places::{FRAMES, PLACES};
use crate::plan::Plan;
use serde_json::{Value, json};

fn few(v: f64) -> Value {
    json!((v * 1e3).round() / 1e3)
}

fn part(v: f64) -> Value {
    json!((v * 1e4).round() / 1e4)
}

fn pair(p: &(f64, f64)) -> Value {
    json!([few(p.0), few(p.1)])
}

/// Where the picture has something written, for [`read_written`].
pub fn written(s: &Seen) -> Value {
    let row = |w: &Written| json!([part(w.top as f64), part(w.bottom as f64), w.looks, w.pages]);
    s.written.iter().map(row).collect()
}

pub fn read_written(v: &Value) -> Option<Vec<Written>> {
    let row = |w: &Value| {
        Some(Written {
            top: w[0].as_f64()? as f32,
            bottom: w[1].as_f64()? as f32,
            looks: w[2].as_u64()? as u32,
            pages: w[3].as_u64()? as u32,
        })
    };
    v.as_array()?.iter().map(row).collect()
}

/// Presentation only. Keep sentence numbers and word indices intact for saved edits.
fn review_rows(h: &Heard) -> Vec<(usize, usize, usize)> {
    let mut rows = vec![];
    let zh = h
        .language
        .split(['-', '_'])
        .next()
        .is_some_and(|l| l.eq_ignore_ascii_case("zh"));
    for (n, s) in h.sentences.iter().enumerate() {
        let mut start = s.from;
        while start < s.to {
            let mut end = s.to;
            if zh {
                let mut chars = 0;
                let mut best = None;
                for i in start..s.to {
                    let w = &h.words[i];
                    chars += w.text.chars().count();
                    if i == start {
                        continue;
                    }
                    if h.cue_starts.binary_search(&i).is_ok() {
                        end = i;
                        break;
                    }
                    let prev = &h.words[i - 1];
                    let gap = w.start - prev.end;
                    let score = gap
                        + if prev.text.ends_with(['，', '、', '；', '：', ',', ';', ':']) {
                            0.5
                        } else {
                            0.0
                        };
                    if score >= 0.16 && i - start >= 2 && best.is_none_or(|(_, v)| score >= v) {
                        best = Some((i, score));
                    }
                    if chars > 32 || w.end - h.words[start].start > 8.0 {
                        end = best.map_or(i, |(k, _)| k);
                        break;
                    }
                }
            }
            rows.push((start, end, n + 1));
            start = end;
        }
    }
    rows
}

/// Half-open elapsed seconds, computed from cumulative frame counts, never
/// by adding rounded span durations. A cut through a quote gives separate spans.
pub fn cut_times(p: &Plan) -> Value {
    let mut at = 0;
    p.pieces
        .iter()
        .map(|&(a, b)| {
            let start = at;
            at += b - a;
            let time = |n| few(p.frame.seconds(n));
            json!({"source":[time(a),time(b)],"clip":[time(start),time(at)]})
        })
        .collect()
}

/// About a source: its picture and time, and what is known so far of its words and faces.
pub fn about(clip: &Clip, h: Option<&Heard>, seen: &Seen) -> Value {
    let face = |f: &Face| -> Value {
        [f.x, f.y, f.w, f.h, f.score]
            .iter()
            .map(|v| part(*v as f64))
            .collect()
    };
    let look = |l: &Look| json!([few(l.t), l.faces.iter().map(face).collect::<Vec<_>>()]);
    let place = |p: &crate::places::Place| json!([p.name, p.frame, p.most]);
    let mut v = json!({
        "seconds": clip.seconds,
        "size": [clip.shown.0, clip.shown.1],
        "rate": [clip.rate.0, clip.rate.1],
        "cuts": seen.cuts.iter().map(|c| few(*c)).collect::<Vec<_>>(),
        "faces": seen.looks.iter().map(look).collect::<Vec<_>>(),
        "written": written(seen),
        "places": PLACES.iter().map(place).collect::<Vec<_>>(),
        "frames": FRAMES.iter().map(|f| json!([f.0, f.1.0, f.1.1])).collect::<Vec<_>>(),
        "styles": STYLES,
    });
    if let Some(h) = h {
        let word = |w: &Word| json!([w.text, few(w.start), few(w.end), few(w.sure as f64)]);
        v["words"] = h.words.iter().map(word).collect();
        v["cues"] = json!(h.cue_starts);
        v["sentences"] = h.sentences.iter().map(|s| json!([s.from, s.to])).collect();
        v["rows"] = json!(review_rows(h));
        v["speech"] = h.speech.iter().map(pair).collect();
        v["ums"] = h.ums.iter().map(pair).collect();
        v["language"] = json!(h.language);
        v["from"] = json!(h.from);
        v["known"] = json!(h.known);
        v["unspaced"] = json!(breaks::unspaced(&h.language));
    }
    v
}

/// Read [`about`] back.
pub fn read(v: &Value) -> Option<(Clip, Heard, Seen)> {
    let two = |p: &Value| Some((p[0].as_f64()?, p[1].as_f64()?));
    let word = |w: &Value| {
        Some(Word {
            text: w[0].as_str()?.into(),
            start: w[1].as_f64()?,
            end: w[2].as_f64()?,
            sure: w[3].as_f64()? as f32,
        })
    };
    let face = |f: &Value| {
        let n = |i: usize| f[i].as_f64().map(|x| x as f32);
        Some(Face {
            x: n(0)?,
            y: n(1)?,
            w: n(2)?,
            h: n(3)?,
            score: n(4)?,
            marks: Default::default(),
        })
    };
    let look = |l: &Value| {
        Some(Look {
            t: l[0].as_f64()?,
            faces: l[1].as_array()?.iter().map(face).collect::<Option<_>>()?,
        })
    };
    let list = |k: &str| v[k].as_array().map(Vec::as_slice).unwrap_or_default();
    let clip = Clip {
        shown: (v["size"][0].as_i64()?, v["size"][1].as_i64()?),
        rate: (v["rate"][0].as_u64()? as u32, v["rate"][1].as_u64()? as u32),
        seconds: v["seconds"].as_f64()?,
    };
    let mut heard = Heard::new(
        list("words").iter().map(word).collect::<Option<_>>()?,
        list("speech").iter().map(two).collect::<Option<_>>()?,
        v["language"].as_str().unwrap_or("").into(),
        v["from"].as_str().unwrap_or("").into(),
        v["known"].as_bool().unwrap_or(false),
    );
    heard.ums = list("ums").iter().map(two).collect::<Option<_>>()?;
    let count = |n: &Value| Some(n.as_u64()? as usize);
    heard.cue_starts = list("cues").iter().map(count).collect::<Option<_>>()?;
    let seen = Seen {
        looks: list("faces").iter().map(look).collect::<Option<_>>()?,
        cuts: list("cuts")
            .iter()
            .map(Value::as_f64)
            .collect::<Option<_>>()?,
        written: read_written(&v["written"]).unwrap_or_default(),
    };
    Some((clip, heard, seen))
}

/// A plan as the page draws it. Lengths are in pixels of the finished frame, moves in its frames.
pub fn drawn(p: &Plan, e: &Edit) -> Value {
    let unit = |u: &Unit| json!([u.text, few(u.start), few(u.end)]);
    let page = |p: &Page| {
        let lines: Vec<Vec<Value>> = p
            .lines
            .iter()
            .map(|l| l.iter().map(unit).collect())
            .collect();
        json!([few(p.start), few(p.end), lines])
    };
    let (path, safe, look) = (&p.window.path, e.safe(), &p.look);
    let (bw, bh) = captions::band(&p.frame, look);
    json!({
        "seconds": few(p.seconds()),
        "most": e.most(),
        "frame": [p.frame.width, p.frame.height],
        "frames": p.frame.frames,
        "cut_times":cut_times(p),
        "pause_gaps":p.pause_gaps.iter().map(pair).collect::<Vec<_>>(),
        "kept": p.kept.iter().map(pair).collect::<Vec<_>>(),
        "view": [part(p.window.view.0), part(p.window.view.1)],
        "across": p.window.across,
        "part": p.window.part,
        "moves": path.moves.iter().map(|m| json!([m.from, m.to, m.x0, m.x1])).collect::<Vec<_>>(),
        "looks": [path.with_face, path.in_frame],
        "pages": p.pages.iter().map(page).collect::<Vec<_>>(),
        "band": [bw, bh],
        "room": crate::plan::room(&safe),
        "step": look.step(),
        "letters": {
            "size": look.style.size,
            "spacing": look.style.spacing,
            "edge": look.style.edge,
            "drop": look.style.drop,
            "soft": look.style.soft,
        },
        "safe": [safe.top, safe.bottom, safe.left, safe.right],
        "captions_top": captions::top(&p.frame, bh, p.captions_at),
        "title": p.title.as_ref().map(|t| json!({
            "at": few(t.at),
            "seconds": few(p.frame.seconds(t.frames)),
            "lines": t.lines,
            "size": t.style.size,
            "step": t.step(),
            "widest": t.widest,
        })),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::plan;
    use crate::style::{Measure, Style};

    struct Even;
    impl Measure for Even {
        fn width(&mut self, text: &str, style: &Style) -> f32 {
            text.chars().count() as f32 * style.size * 0.55
        }
    }

    #[test]
    fn chinese_rows_prefer_cues_without_changing_saved_sentence_numbers() {
        let words = (0..20)
            .map(|i| Word {
                text: "片段".into(),
                start: 8. + i as f64,
                end: 8.8 + i as f64,
                sure: 1.,
            })
            .collect();
        let mut h = Heard::new(words, vec![], "zh-TW".into(), "test.srt".into(), true);
        assert_eq!(h.sentences.len(), 1);
        h.cue_starts = vec![0, 7, 14];
        assert_eq!(review_rows(&h), [(0, 7, 1), (7, 14, 1), (14, 20, 1)]);
        h.cue_starts.clear();
        assert_eq!(review_rows(&h), [(0, 8, 1), (8, 16, 1), (16, 20, 1)]);
        for lang in ["ja", "en"] {
            h.language = lang.into();
            assert_eq!(review_rows(&h), [(0, 20, 1)]);
        }
    }

    #[test]
    fn overlapping_cues_keep_their_own_words() {
        let words = "甲乙丙丁戊己庚辛"
            .chars()
            .zip([0., 1., 2., 3., 4., 3., 4., 5.])
            .map(|(c, t)| Word {
                text: c.to_string(),
                start: t,
                end: t + 1.,
                sure: 1.,
            })
            .collect();
        let mut h = Heard::new(words, vec![], "zh".into(), "two.srt".into(), true);
        h.cue_starts = vec![0, 5];
        assert_eq!(review_rows(&h), [(0, 5, 1), (5, 8, 1)]);
    }

    #[test]
    fn a_page_that_reads_the_facts_back_plans_the_same_clip() {
        let words = "Hey, hello there. This is what we say today. And that was all.";
        let words: Vec<Word> = words
            .split(' ')
            .enumerate()
            .map(|(i, w)| Word {
                text: w.into(),
                start: i as f64 * 0.41 + (i / 3) as f64 * 1.27,
                end: i as f64 * 0.41 + (i / 3) as f64 * 1.27 + 0.33,
                sure: 0.9,
            })
            .collect();
        let speech = words
            .chunks(3)
            .map(|c| (c[0].start, c[c.len() - 1].end))
            .collect();
        let mut h = Heard::new(words, speech, "en".into(), "a test".into(), true);
        h.cue_starts = vec![0, 4, 9];
        let clip = Clip {
            shown: (1920, 1080),
            rate: (30000, 1001),
            seconds: 12.345678,
        };
        let looks = (0..60)
            .map(|i| Look {
                t: i as f64 * 0.2,
                faces: vec![Face {
                    score: 0.91,
                    x: 0.2 + i as f32 * 0.0083,
                    y: 0.2,
                    w: 0.11,
                    h: 0.3,
                    marks: Default::default(),
                }],
            })
            .collect();
        let seen = Seen {
            looks,
            cuts: vec![5.005],
            written: vec![Written {
                top: 0.92,
                bottom: 0.96,
                looks: 40,
                pages: 9,
            }],
        };
        // through text, as the page gets it; the program keeps its facts just as rounded
        let through = |c: &Clip, h: &Heard, s: &Seen| {
            let text = about(c, Some(h), s).to_string();
            read(&serde_json::from_str(&text).unwrap()).unwrap()
        };
        let (c1, h1, s1) = through(&clip, &h, &seen);
        assert_eq!(h1.cue_starts, h.cue_starts);
        let (c2, h2, s2) = through(&c1, &h1, &s1);
        let e = Edit::from_json(&json!({"cut": [[2.4, 2.9]], "title": "What we say"})).unwrap();
        let one = drawn(&plan(&c1, &h1, &s1, &e, &mut Even).unwrap(), &e);
        assert_eq!(one, drawn(&plan(&c2, &h2, &s2, &e, &mut Even).unwrap(), &e));
        assert!(one["kept"].as_array().unwrap().len() > 2, "{one}");
        assert!(!one["pages"].to_string().contains("This"), "{one}");
        assert_eq!(one["title"]["lines"], json!(["What we say"]));
    }
}
