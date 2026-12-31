//! Ripple edits share a single map from source frames to record frames.
//! Times are in ticks divisible by both the source rate and nanoseconds.
//! Round once, at the boundary of each output format.
use crate::placement::{Placement, placed};
use serde::Deserialize;
use serde_json::{Value, json};

mod subtitles;
mod transcript;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    spans: Vec<Span>,
    #[serde(default)]
    margins: Margins,
    #[serde(default)]
    silences: Vec<[Value; 2]>,
    transcript: Option<Value>,
    #[serde(default)]
    subtitles: Vec<subtitles::Track>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Margins {
    after_kept: Option<Value>,
    before_kept: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Span {
    // Descriptive fields emitted by transcription/select. Timing comes only from the windows.
    #[serde(rename = "word_ranges")]
    _word_ranges: Option<serde::de::IgnoredAny>,
    #[serde(rename = "units")]
    _units: Option<serde::de::IgnoredAny>,
    #[serde(rename = "speech_seconds")]
    _speech_seconds: Option<serde::de::IgnoredAny>,
    #[serde(rename = "most_seconds")]
    _most_seconds: Option<serde::de::IgnoredAny>,
    id: Option<String>,
    start: Value,
    end: Value,
    #[serde(rename = "in")]
    incoming: Option<Window>,
    out: Option<Window>,
    #[serde(default)]
    text: String,
    #[serde(default)]
    speaker_ids: Vec<String>,
    #[serde(default)]
    segment_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Window {
    lo: Value,
    hi: Value,
    after_kept: Option<bool>,
    before_kept: Option<bool>,
}

type Tick = i128;
struct Clock {
    second: Tick,
    frame: Tick,
    total: Tick,
}

fn round(n: Tick, d: Tick) -> Tick {
    (n + d / 2) / d
}

impl Clock {
    fn new(rate: &str, frames: u64) -> Result<Self, String> {
        let (n, d) = rate.split_once('/').ok_or("missing frame rate")?;
        let part = |s: &str| {
            s.parse::<Tick>()
                .ok()
                .filter(|v| (1..=1_000_000).contains(v))
                .ok_or("invalid frame rate")
        };
        let second = part(n)? * 1_000_000_000;
        let frame = part(d)? * 1_000_000_000;
        let total = Tick::from(frames);
        if total == 0 || total * frame > 864000 * second || second > 1000 * frame {
            return Err("need a positive frame count within ten days at up to 1000 fps".into());
        }
        Ok(Self {
            second,
            frame,
            total,
        })
    }

    fn time(&self, v: &Value) -> Result<Tick, String> {
        let invalid = "expected non-negative seconds within ten days";
        let s = match v {
            Value::Number(n) => {
                let v = n
                    .as_f64()
                    .filter(|v| (0.0..=864000.0).contains(v))
                    .ok_or(invalid)?;
                format!("{v:.12}")
            }
            Value::String(s) => s.clone(),
            _ => return Err(invalid.into()),
        };
        let number = |x: &str| x.parse::<u64>().map(Tick::from).map_err(|_| invalid);
        let (n, d) = if let Some((a, b)) = s.split_once('/') {
            (number(a)?, number(b)?)
        } else {
            let (whole, frac) = s.split_once('.').unwrap_or((&s, ""));
            if frac.len() > 12 || !frac.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid.into());
            }
            (
                number(&format!("{whole}{frac}"))?,
                10_i128.pow(frac.len() as u32),
            )
        };
        if d == 0 || n > 864000 * d {
            return Err(invalid.into());
        }
        Ok(round(n * self.second, d))
    }

    fn seconds(&self, t: Tick) -> String {
        let us = round(t * 1_000_000, self.second);
        format!("{}.{:06}", us / 1_000_000, us % 1_000_000)
    }

    fn position(&self, f: Tick) -> Value {
        json!({"frame":f,"seconds":self.seconds(f*self.frame)})
    }

    fn length(&self, n: Tick) -> Value {
        json!({"frames":n,"seconds":self.seconds(n*self.frame)})
    }
}

struct Edge {
    lo: Tick,
    hi: Tick,
    kept: bool,
}

impl Edge {
    fn read(
        clock: &Clock,
        window: Option<&Window>,
        at: Tick,
        incoming: bool,
    ) -> Result<Self, String> {
        let Some(w) = window else {
            return Ok(Self {
                lo: at,
                hi: at,
                kept: false,
            });
        };
        let lo = clock.time(&w.lo)?;
        let hi = clock.time(&w.hi)?;
        let tolerance = clock.second / 1000;
        if hi < lo
            || (incoming && (hi > at + tolerance || w.before_kept.is_some()))
            || (!incoming && (lo + tolerance < at || w.after_kept.is_some()))
        {
            return Err("invalid ripple window or kept side".into());
        }
        let limit = clock.total * clock.frame;
        Ok(Self {
            lo: lo.min(limit),
            hi: hi.min(limit),
            kept: w.after_kept.or(w.before_kept).unwrap_or(false),
        })
    }

    fn place(
        &self,
        clock: &Clock,
        incoming: bool,
        plain: bool,
        margin: Tick,
        quiet: &[(Tick, Tick)],
    ) -> (Tick, Value) {
        let (lo, hi) = (self.lo, self.hi);
        let inset = if self.kept {
            margin.min((hi - lo) / 2)
        } else {
            0
        };
        let target = if incoming { lo + inset } else { hi - inset };
        let silent = if self.kept {
            quiet
                .iter()
                .filter(|&&(a, b)| a <= hi && b >= lo)
                .map(|&(a, b)| target.clamp(a.max(lo), b.min(hi)))
                .min_by_key(|p| (p - target).abs())
        } else {
            None
        };
        let point = silent.unwrap_or(target);
        let f = round(point, clock.frame);
        let (first, last) = ((lo + clock.frame - 1) / clock.frame, hi / clock.frame);
        let (f, rule) = if plain || (first..=last).contains(&f) {
            (f, "nearest")
        } else if first <= last {
            (f.clamp(first, last), "clamped_to_window")
        } else {
            (if incoming { first } else { last }, "no_frame_in_window")
        };
        // Nothing is kept behind the last word: the frame a rounded length leaves there goes with it.
        let rest = clock.total * clock.frame - hi;
        let (f, rule) = if !incoming && !plain && !self.kept && rest <= clock.frame {
            (clock.total, "end_of_source")
        } else {
            (f.min(clock.total), rule)
        };
        (
            f,
            json!({"frame":f,"target":clock.seconds(target),"placed":clock.seconds(point),"silence":silent.is_some(),
            "window":[clock.seconds(lo),clock.seconds(hi)],"rule":rule}),
        )
    }
}

struct Cut {
    start: Tick,
    end: Tick,
    ids: Vec<String>,
    edges: Vec<Value>,
    texts: Vec<String>,
    speakers: Vec<String>,
    segments: Vec<String>,
}

fn cuts(job: &mut Job, clock: &Clock) -> Result<(Vec<Cut>, Vec<Value>), String> {
    if !(1..=5000).contains(&job.spans.len())
        || job.silences.len() > 5000
        || job.subtitles.len() > 8
    {
        return Err("need 1..5000 spans, at most 5000 silences and 8 subtitle tracks".into());
    }
    let margin = |v: &Option<Value>, d: Tick| {
        v.as_ref()
            .map(|v| clock.time(v))
            .transpose()
            .map(|m| m.unwrap_or(d))
    };
    let before = margin(&job.margins.before_kept, clock.second / 10)?;
    let after = margin(&job.margins.after_kept, clock.second / 5)?;
    if before.max(after) > 2 * clock.second {
        return Err("margins may not exceed 2 seconds".into());
    }
    let mut quiet = vec![];
    for [a, b] in &job.silences {
        let pair = (clock.time(a)?, clock.time(b)?);
        if pair.0 >= pair.1 {
            return Err("invalid silence range".into());
        }
        quiet.push(pair);
    }
    let mut spans = vec![];
    let tolerance = clock.second / 1000;
    for (i, sp) in job.spans.drain(..).enumerate() {
        let (a, b) = (clock.time(&sp.start)?, clock.time(&sp.end)?);
        if a > b || b > clock.total * clock.frame + tolerance {
            return Err(format!("spans[{i}] reversed or past source end"));
        }
        let left = Edge::read(clock, sp.incoming.as_ref(), a, true)?;
        let right = Edge::read(clock, sp.out.as_ref(), b, false)?;
        spans.push((a, b, i, left, right, sp));
    }
    spans.sort_by_key(|s| (s.0, s.1));
    let mut result: Vec<Cut> = vec![];
    let mut pieces = vec![];
    let mut dropped = vec![];
    let mut previous = (0, 0);
    for (a, b, i, left, right, sp) in spans {
        if a < previous.0 || left.lo + tolerance < previous.1 {
            return Err(format!("overlapping spans at spans[{i}]"));
        }
        previous = (b, right.lo);
        let plain = sp.incoming.is_none() && sp.out.is_none();
        let (start, l) = left.place(clock, true, plain, after, &quiet);
        let (end, r) = right.place(clock, false, plain, before, &quiet);
        let edge = json!({"in":l,"out":r});
        let id = sp
            .id
            .filter(|s| {
                (1..=32).contains(&s.len())
                    && s.bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
            })
            .unwrap_or_else(|| format!("r{}", i + 1));
        if end <= start {
            dropped.push(
                json!({"span_ids":[id],"reason":"no whole frame between the edges","edges":[edge]}),
            );
            continue;
        }
        pieces.push((
            start,
            end,
            id,
            edge,
            sp.text,
            sp.speaker_ids,
            sp.segment_ids,
        ));
    }
    // Windows can reverse the order of disjoint cuts. Compute the union in
    // placed order, then attach the metadata in the original span order.
    let mut intervals: Vec<_> = pieces.iter().map(|p| (p.0, p.1)).collect();
    intervals.sort_unstable();
    for (start, end) in intervals {
        if let Some(last) = result.last_mut()
            && start <= last.end
        {
            last.end = last.end.max(end);
        } else {
            result.push(Cut {
                start,
                end,
                ids: vec![],
                edges: vec![],
                texts: vec![],
                speakers: vec![],
                segments: vec![],
            });
        }
    }
    for (start, _, id, edge, text, speakers, segments) in pieces {
        let index = result.partition_point(|cut| cut.end <= start);
        let cut = &mut result[index];
        cut.ids.push(id);
        cut.edges.push(edge);
        if !text.is_empty() {
            cut.texts.push(text.chars().take(2000).collect());
        }
        for s in speakers.into_iter().take(20) {
            if !cut.speakers.contains(&s) {
                cut.speakers.push(s)
            }
        }
        cut.segments.extend(segments.into_iter().take(200));
    }
    if result.is_empty() {
        return Err("no whole frame to cut".into());
    }
    Ok((result, dropped))
}

struct Timeline {
    clock: Clock,
    kept: Vec<Placement<Tick>>,
    frames: Tick,
}

impl Timeline {
    fn new(clock: Clock, cuts: &[Cut]) -> Result<Self, String> {
        // The gaps between the sorted cuts, including the head and tail.
        let starts = std::iter::once(0).chain(cuts.iter().map(|c| c.end));
        let ends = cuts.iter().map(|c| c.start).chain([clock.total]);
        let kept: Vec<_> = placed(starts.zip(ends).filter(|(a, b)| a < b)).collect();
        let frames = kept
            .last()
            .ok_or("the cuts remove the whole source")?
            .record_end;
        if kept.len() > 500 {
            return Err("more than 500 keep ranges".into());
        }
        Ok(Self {
            clock,
            kept,
            frames,
        })
    }

    // Times in the gap immediately before a kept range collapse onto its record start.
    fn map(&self, t: Tick) -> Tick {
        let f = self.clock.frame;
        let next = self.kept.partition_point(|k| k.end * f <= t);
        self.kept
            .get(next)
            .map_or(self.frames * f, |k| k.record * f + (t - k.start * f).max(0))
    }

    fn keeps_middle(&self, a: Tick, b: Tick) -> bool {
        let f = 2 * self.clock.frame;
        let next = self.kept.partition_point(|k| k.end * f <= a + b);
        self.kept.get(next).is_some_and(|k| k.start * f <= a + b)
    }
}

/// The same frame ranges drive the CUT request, the EDL and all timed text.
pub fn plan(raw: &str, rate: &str, frames: u64) -> Result<Value, String> {
    let mut job: Job = serde_json::from_str(raw).map_err(|e| format!("invalid ripple job: {e}"))?;
    let clock = Clock::new(rate, frames)?;
    let (cuts, dropped) = cuts(&mut job, &clock)?;
    let tl = Timeline::new(clock, &cuts)?;
    let c = &tl.clock;
    let rows: Vec<_> = cuts.iter().enumerate().map(|(i, cut)| { json!({
        "id":format!("c{}",i+1),"span_ids":cut.ids,"edges":cut.edges,"text":cut.texts.join(" "),
        "speaker_ids":cut.speakers,"segment_ids":cut.segments,
        "source_in":c.position(cut.start),"source_out":c.position(cut.end),
        "frames":cut.end-cut.start,"seconds":c.seconds((cut.end-cut.start)*c.frame)
    }) }).collect();
    let events: Vec<_> = tl.kept.iter().enumerate().map(|(i,k)| { json!({"event":i+1,"source_in":c.position(k.start),
        "source_out":c.position(k.end),"record_in":c.position(k.record),"record_out":c.position(k.record_end)}) }).collect();
    let keep: Vec<_> = tl
        .kept
        .iter()
        .map(|k| json!({"start":{"frames":k.start,"fps":rate},"end":{"frames":k.end,"fps":rate}}))
        .collect();
    let transcript = job
        .transcript
        .map(|doc| transcript::retime(doc, &tl))
        .transpose()?;
    let subtitles = job
        .subtitles
        .into_iter()
        .map(|s| s.retime(&tl))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(
        json!({"rule":"ripple@1","rate":rate,"source":c.length(c.total),"record":c.length(tl.frames),
        "removed":c.length(c.total-tl.frames),"cuts":rows,"dropped":dropped,"events":events,
        "cut_params":{"keep":keep,"precision":"frame"},"transcript":transcript,"subtitles":subtitles}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn midpoint_is_half_open_and_words_are_clipped_and_reindexed() {
        let doc = json!({
            "spans":[{"start":1,"end":2}],
            "transcript":{"language":"ja","source":{"media_duration":4},"segments":[
                {"start":0.6,"end":2.8,"speaker_id":"s","words":[
                    {"index":4,"start":0.6,"end":1.1,"text":"前"},
                    {"index":5,"start":0.9,"end":1.1,"text":"消"},
                    {"index":6,"start":1.9,"end":2.1,"text":"後"},
                    {"index":7,"start":2.4,"end":2.8,"text":"。"}]},
                {"start":1,"end":1.5,"words":null},{"start":3,"end":4,"text":"拍手"}]}
        });
        let result = plan(&doc.to_string(), "25/1", 100).unwrap();
        let t = &result["transcript"];
        assert_eq!(
            t["counts"],
            json!({"words_removed":1,"segments_removed":1,"segments_shortened":1})
        );
        let seg = &t["document"]["segments"][0];
        assert_eq!(seg["speaker_id"], "s");
        assert_eq!(seg["raw_text"], "前後。");
        assert_eq!(seg["words"][0]["end"], 1.0);
        assert_eq!(
            seg["words"][1],
            json!({"index":1,"start":1.0,"end":1.1,"text":"後"})
        );
        assert_eq!(seg["end"], 1.8);
        assert_eq!(t["document"]["segments"][1]["start"], 2.0);
        assert_eq!(t["document"]["source"]["media_duration"], 3.0);
    }

    #[test]
    fn clip_cues_drop_empty_ones_preserve_vtt_metadata() {
        let doc = json!({"spans":[{"start":1,"end":2},{"start":3,"end":3.4}],"subtitles":[
            {"format":"srt","text":"5\r\n00:00:01,000 --> 00:00:02,000\r\n消\r\n\r\n6\r\n00:00:00,800 --> 00:00:03,500\r\n二つ\r\nまたぐ"},
            {"format":"vtt","text":"WEBVTT\n\nNOTE note\n\nID\n00:01.200 --> 00:03.100 align:start\nabc"}
        ]});
        let result = plan(&doc.to_string(), "25/1", 100).unwrap();
        let subs = &result["subtitles"];
        assert_eq!(
            subs[0]["counts"],
            json!({"cues":2,"shortened":1,"dropped":1})
        );
        assert_eq!(
            subs[0]["text"],
            "1\n00:00:00,800 --> 00:00:02,100\n二つ\nまたぐ\n"
        );
        assert_eq!(
            subs[1]["text"],
            "WEBVTT\n\nNOTE note\n\nID\n00:00:01.000 --> 00:00:02.000 align:start\nabc\n"
        );
    }

    #[test]
    fn fractional_frame_rate_does_not_accumulate_roundoff() {
        // 400 individual frames removed. Rounding each to 33 ms would lose 147 ms.
        let spans:Vec<_>=(1..=400).map(|i|json!({"start":format!("{}/30000",3*i*1001),"end":format!("{}/30000",(3*i+1)*1001)})).collect();
        let doc = json!({"spans":spans,"transcript":{"segments":[{"start":50,"end":51}]},"subtitles":[
            {"format":"srt","text":"1\n00:00:50,000 --> 00:00:51,000\nend"}]});
        let result = plan(&doc.to_string(), "30000/1001", 1800).unwrap();
        assert_eq!(result["record"]["frames"], 1400);
        assert_eq!(
            result["transcript"]["document"]["segments"][0]["start"],
            36.653333
        );
        assert_eq!(
            result["subtitles"][0]["text"],
            "1\n00:00:36,653 --> 00:00:37,653\nend\n"
        );
    }

    #[test]
    fn windows_use_silence_and_protect_kept_speech() {
        let doc = json!({"spans":[{"start":1.5,"end":1.7,"in":{"lo":1.3,"hi":1.5,"after_kept":true},
          "out":{"lo":1.7,"hi":2,"before_kept":true}}],"silences":[[1.42,1.48],[1.72,1.8]]});
        let result = plan(&doc.to_string(), "30000/1001", 300).unwrap();
        assert_eq!(result["cuts"][0]["source_in"]["frame"], 43);
        assert_eq!(result["cuts"][0]["source_out"]["frame"], 54);
        assert_eq!(result["cuts"][0]["edges"][0]["in"]["silence"], true);
    }

    #[test]
    fn reversed_disjoint_windows_keep_the_intervening_frame() {
        let input = json!({"spans":[
          {"start":0.0995,"end":0.1,"in":{"lo":0.1,"hi":0.1},"out":{"lo":0.099,"hi":0.101}},
          {"start":0.1,"end":0.1005,"in":{"lo":0.098,"hi":0.098},"out":{"lo":0.0995,"hi":0.0995}}
        ]});
        let out = plan(&input.to_string(), "1000/1", 1000).unwrap();
        assert_eq!(out["cuts"].as_array().unwrap().len(), 2);
        assert_eq!(out["cuts"][0]["span_ids"], json!(["r2"]));
        assert_eq!(out["events"][1]["source_in"]["frame"], 99);
        assert_eq!(out["events"][1]["source_out"]["frame"], 100);
    }

    #[test]
    fn window_can_join_two_previous_cuts() {
        let input = json!({"spans":[
            {"start":0.100,"end":0.1001,"out":{"lo":0.1001,"hi":0.101},"text":"one"},
            {"start":0.1002,"end":0.1003,"in":{"lo":0.1011,"hi":0.1012},"out":{"lo":0.100,"hi":0.103},"text":"two"},
            {"start":0.101,"end":0.106,"in":{"lo":0.099,"hi":0.101},"text":"three"}
        ]});
        let out = plan(&input.to_string(), "1000/1", 1000).unwrap();
        assert_eq!(out["cuts"].as_array().unwrap().len(), 1);
        assert_eq!(out["cuts"][0]["text"], "one two three");
        assert_eq!(out["cuts"][0]["source_in"]["frame"], 99);
        assert_eq!(out["cuts"][0]["source_out"]["frame"], 106);
        assert_eq!(out["events"][0]["source_out"]["frame"], 99);
    }

    #[test]
    fn merge_keeps_earliest_snapped_boundary() {
        let input = json!({"spans":[{"start":1.0405,"end":1.0406,"out":{"lo":1.0406,"hi":1.2}},{"start":1.05,"end":1.3,"in":{"lo":1.0396,"hi":1.05}}]});
        let out = plan(&input.to_string(), "25/1", 100).unwrap();
        assert_eq!(out["cuts"][0]["source_in"]["frame"], 26);
        assert_eq!(out["cuts"][0]["source_out"]["frame"], 32);
    }
    #[test]
    fn sort_merge_and_list_dropped_edges() {
        let doc = json!({"spans":[{"start":1.24,"end":1.5},{"start":1,"end":1.24},{"start":2,"end":2.001}]});
        let result = plan(&doc.to_string(), "25/1", 100).unwrap();
        assert_eq!(result["cuts"][0]["span_ids"], json!(["r2", "r1"]));
        assert_eq!(result["cuts"][0]["source_out"]["frame"], 38);
        assert_eq!(result["dropped"][0]["span_ids"], json!(["r3"]));
    }

    #[test]
    fn invalid_edits_fail_before_render() {
        for doc in [
            json!({"spans":[{"start":1,"end":4.1}]}),
            json!({"spans":[{"start":1,"end":2},{"start":1.9,"end":3}]}),
            json!({"spans":[{"start":0,"end":4}]}),
            json!({"spans":[{"start":0,"end":0.001}]}),
            json!({"spans":[{"start":0,"end":1}],"transcript":4}),
            json!({"spans":[{"start":0,"end":1}],"subtitles":[{"format":"vtt","text":"00:02.000 --> 00:03.000\n<00:02.500>abc"}]}),
            json!({"spans":[{"start":0,"end":1}],"subtitles":[{"format":"srt","text":"broken --> cue"}]}),
        ] {
            assert!(plan(&doc.to_string(), "25/1", 100).is_err(), "{doc}");
        }
    }
}
