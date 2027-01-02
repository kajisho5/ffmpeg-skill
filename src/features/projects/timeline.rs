//! Source coordinates survive nested trims, reversed ranges and repeated clips.
//! Position joins on the actual integer grid returned by join, not on the sum
//! of rounded container durations. No video is decoded here.
use super::*;
use editing::placement::placed;
use video_fx::seconds;

#[derive(Clone)]
struct Segment {
    source: String,
    start: f64,
    end: f64,
    offset: f64,
    rate: f64,
    image: bool,
    // On an audio tail, the source clock advances but the picture holds.
    held_frame: Option<f64>,
}
impl Segment {
    fn at(&self, t: f64) -> f64 {
        self.offset + (t - self.start) * self.rate
    }
    fn json(&self) -> Value {
        let offset = self.held_frame.unwrap_or(self.offset);
        let end = self.held_frame.unwrap_or_else(|| self.at(self.end));
        let rate = if self.held_frame.is_some() {
            0.
        } else {
            self.rate
        };
        let range = json!({"start":time(self.start),"end":time(self.end)});
        if self.image {
            return json!({"source":self.source,"kind":"image","timeline_range":range});
        }
        let mut d = json!({"source":self.source,"speed":ratio(rate.abs()),"source_range":{"start":time(offset.min(end)),"end":time(offset.max(end))},"timeline_range":range});
        if rate < 0. {
            d["reversed"] = json!(true)
        }
        d
    }
}
fn number(t: f64) -> f64 {
    (t * 1e6).round() / 1e6
}
fn ratio(t: f64) -> String {
    let (n, d) = ffskill::mixing::fraction_of(&format!("{:.6}", t.max(0.))).unwrap_or((0, 1));
    format!("{n}/{d}")
}
fn time(t: f64) -> Value {
    json!({"seconds":format!("{:.6}",t.max(0.)),"rational":ratio(t)})
}
/// Where the picture starts on the clock of the file. The priming of AAC before zero is never heard,
/// so it is no late picture.
fn lead(input: &Value) -> f64 {
    let start = input["video"]["start_time"].as_f64().unwrap_or(0.);
    (start - ffskill::decision::file_origin(input).max(0.)).max(0.)
}
/// A film on the clock of its file. `duration` is where its picture ends.
#[derive(Clone, Default)]
pub(super) struct Clip {
    duration: f64,
    segments: Vec<Segment>,
}
impl Clip {
    pub(super) fn load(id: &str, path: &str, still: bool) -> Result<Self, String> {
        let mut start = 0.;
        let duration = if still {
            0.
        } else {
            let p = media::tool("probe", &[path.to_string()])?;
            start = lead(&p);
            // the length of the file counts from its beginning, the picture's own from where it starts
            ffskill::analysis::own_length(&p["video"])
                .map(|n| start + n)
                .or_else(|| p["duration"].as_f64())
                .filter(|n| *n > 0.)
                .ok_or_else(|| format!("{id}: missing duration"))?
        };
        Ok(Self {
            duration,
            segments: vec![Segment {
                source: id.into(),
                start,
                end: duration,
                offset: start,
                rate: 1.,
                image: false,
                held_frame: None,
            }],
        })
    }
    fn append(&mut self, c: &Self, from: f64, to: f64, at: f64, speed: f64) -> Result<(), String> {
        if !(from >= 0. && from <= to && at >= 0. && speed > 0.) {
            return Err("invalid timing span".into());
        }
        for s in &c.segments {
            let (a, b) = (s.start.max(from), s.end.min(to));
            if a >= b - 1e-9 {
                continue;
            }
            if self.segments.len() >= 10000 {
                return Err("timeline exceeds 10000 segments".into());
            }
            self.segments.push(Segment {
                source: s.source.clone(),
                offset: s.at(a),
                start: at + (a - from) / speed,
                end: at + (b - from) / speed,
                rate: s.rate * speed,
                image: s.image,
                held_frame: s.held_frame,
            });
        }
        self.duration = at + (to - from) / speed;
        Ok(())
    }
    fn later(&mut self, by: f64) {
        self.duration += by;
        for s in &mut self.segments {
            s.start += by;
            s.end += by;
            if s.start < 0. {
                s.offset = s.at(0.);
                s.start = 0.;
            }
        }
    }
    // A leading or trailing held picture is still live time for words
    // and captions. Keep source coordinates on the file clock throughout.
    fn held(&self, end: f64, rate: f64) -> Result<Self, String> {
        let mut out = self.clone();
        let live = |s: &&Segment| !s.image;
        let first = self.segments.iter().find(live).ok_or("no first frame")?;
        if first.start > 0. {
            let lead = Segment {
                start: 0.,
                end: first.start,
                offset: first.offset - first.start * first.rate,
                held_frame: Some(first.held_frame.unwrap_or(first.offset)),
                ..first.clone()
            };
            out.segments.insert(0, lead);
        }
        if end > self.duration + 1e-9 {
            let last = self.segments.iter().rfind(live).ok_or("no last frame")?;
            let frame = (self.duration - 1. / rate).max(last.start);
            out.segments.push(Segment {
                start: self.duration,
                end,
                offset: last.at(self.duration),
                held_frame: Some(last.held_frame.unwrap_or_else(|| last.at(frame))),
                ..last.clone()
            });
            out.duration = end;
        }
        Ok(out)
    }
    pub(super) fn apply(
        kind: &str,
        inputs: &[&Self],
        files: &[String],
        p: &Value,
        result: &Value,
        probe: &Value,
    ) -> Result<Self, String> {
        let c = inputs[0];
        use ffskill::decision::{
            av_clip_length, frame_rate, offset_frames, offset_lead, offset_span,
        };
        let retimed = matches!(kind, "SPEED" | "CONDENSE" | "PUNCH_IN" | "TRIM" | "CUT");
        let input = if retimed || matches!(kind, "FREEZE" | "REVERSE") {
            media::tool("probe", &files[..1])?
        } else {
            Value::Null
        };
        let span = offset_span(&input);
        let held;
        let c = if input.is_null() {
            c
        } else {
            let rate = frame_rate(&input);
            // Freeze and reverse go on for as long as the sound does.
            let end = match span {
                _ if rate <= 0. || retimed => c.duration,
                Some(span) => offset_frames(span, rate) as f64 / rate,
                None if kind == "REVERSE" && !input["audio"].is_null() => {
                    offset_frames(av_clip_length(&input, rate), rate) as f64 / rate
                }
                None => c.duration - lead(&input),
            };
            let mut on_tool = c.clone();
            if matches!(kind, "FREEZE" | "REVERSE") {
                // Less than a frame is no late picture to these tools: they begin with it.
                let to = span.map_or(0., |_| offset_lead(&input, rate).0);
                on_tool.later(to - lead(&input));
            }
            held = on_tool.held(end, rate)?;
            &held
        };
        let mut new = Self::default();
        // Without a change of speed the cutter made it, and says what it cut.
        let kind = match kind {
            "CONDENSE" if result["measurements"]["played"].is_null() => "CUT",
            "PUNCH_IN" => "CONDENSE",
            _ => kind,
        };
        match kind {
            "CONCAT" => {
                let report = &result["result"];
                let frames = report["clip_frames"]
                    .as_array()
                    .filter(|a| a.len() == inputs.len())
                    .ok_or("missing join frame counts")?;
                let rate = seconds(&report["frame_rate"])?;
                if rate <= 0. {
                    return Err("invalid frame rate".into());
                }
                let overlap = report["transition_frames"]
                    .as_u64()
                    .ok_or("missing transition measurement")?;
                let mut pos = 0u64;
                for (i, ((clip, file), n)) in inputs.iter().zip(files).zip(frames).enumerate() {
                    let n = n
                        .as_u64()
                        .filter(|v| *v > overlap)
                        .ok_or("invalid join duration")?;
                    let length = n as f64 / rate;
                    // Every clip plays from its first picture, and holds the last one under its sound.
                    let start = lead(&media::tool("probe", std::slice::from_ref(file))?);
                    let clip = clip.held(start + length, rate)?;
                    new.append(&clip, start, start + length, pos as f64 / rate, 1.)?;
                    pos = pos.checked_add(n).ok_or("join frame count overflow")?;
                    if i + 1 < inputs.len() {
                        pos -= overlap
                    }
                }
                let made = probe["video"]["nb_frames"].as_u64().or_else(|| {
                    let long = ffskill::analysis::own_length(&probe["video"])?;
                    Some((long * rate).round() as u64)
                });
                if made != Some(pos) {
                    return Err(format!(
                        "expected {pos} video frames after join, measured {made:?}"
                    ));
                }
                new.duration = pos as f64 / rate;
            }
            "TRIM" | "CUT" => {
                // Use the cutter's normalized source times, including frame,
                // rational and seconds objects, and its media-duration cap.
                let report = &result["result"];
                let mut ranges = if let Some(list) = report["requested_segments"].as_array() {
                    list.iter()
                        .map(|r| Ok((seconds(&r[0])?, seconds(&r[1])?)))
                        .collect::<Result<Vec<_>, String>>()?
                } else {
                    vec![(
                        seconds(&report["requested_start"])?,
                        seconds(&report["requested_end"])?,
                    )]
                };
                use ffskill::decision::{grid_at_or_after, on_frame, stream_starts};
                let origin = stream_starts(&input).0;
                let rate = frame_rate(&input);
                if rate <= 0. {
                    return Err("missing cut frame rate".into());
                }
                let frame = 1. / rate;
                let count = ranges.len();
                let joined = count > 1 && report["reencoded"] == true;
                let grid = if input["video"]["variable_frame_rate_suspected"] == true {
                    0.
                } else {
                    rate
                };
                let video_end = c.duration;
                for (i, (start, end)) in ranges.iter_mut().enumerate() {
                    // Mirror cut's near-grid tolerance and join_chunk's trim.
                    // Only an interior audio tail longer than a frame is held.
                    if report["reencoded"] == true {
                        *start = on_frame(*start, origin, grid);
                        *end = on_frame(*end, origin, grid);
                    }
                    let hold = joined && i + 1 < count && *end > video_end + frame + 1e-6;
                    if joined {
                        *start = grid_at_or_after(*start, origin, rate);
                        *end = grid_at_or_after(*end, origin, rate);
                    }
                    if !hold {
                        *end = end.min(video_end);
                    }
                    if *start >= *end {
                        return Err("cut outside source".into());
                    }
                }
                for r in placed(ranges) {
                    new.append(c, r.start, r.end, r.record, 1.)?;
                    if r.end > c.duration {
                        let source_time = (c.duration - frame).max(0.);
                        let last = c
                            .segments
                            .iter()
                            .rfind(|s| !s.image && s.start <= source_time && s.end > source_time)
                            .ok_or("no frame to hold")?;
                        new.segments.push(Segment {
                            start: r.record + c.duration - r.start,
                            end: new.duration,
                            offset: last.at(c.duration),
                            held_frame: Some(
                                last.held_frame.unwrap_or_else(|| last.at(source_time)),
                            ),
                            ..last.clone()
                        });
                    }
                }
            }
            "CONDENSE" => {
                let played = &result["measurements"]["played"];
                let played = played.as_array().ok_or("missing played ranges")?;
                let mut at = 0.;
                // The last part goes on for as long as its sound.
                let end = seconds(&played.last().ok_or("missing played ranges")?[1])?;
                let c = c.held(end, frame_rate(&input).max(1.))?;
                for s in played {
                    let (a, b, long) = (seconds(&s[0])?, seconds(&s[1])?, seconds(&s[2])?);
                    new.append(&c, a, b, at, (b - a) / long)?;
                    at += long;
                }
                new.duration = at;
            }
            "SPEED" => new.append(c, 0., c.duration, 0., seconds(&p["factor"])?)?,
            "IMAGE_INSERT" => {
                new.duration = seconds(&p["duration"])?;
                new.segments.push(Segment {
                    end: new.duration,
                    rate: 0.,
                    ..c.segments[0].clone()
                });
            }
            "OVERLAY" => {
                new = c.clone();
                let start = p.get("start").map(seconds).transpose()?.unwrap_or(0.);
                let end = p.get("end").map(seconds).transpose()?.unwrap_or(c.duration);
                new.segments.push(Segment {
                    source: inputs[1].segments[0].source.clone(),
                    start,
                    end,
                    offset: 0.,
                    rate: 0.,
                    image: true,
                    held_frame: None,
                });
            }
            "REVERSE" => {
                new.duration = c.duration;
                for s in c.segments.iter().rev() {
                    new.segments.push(Segment {
                        start: c.duration - s.end,
                        end: c.duration - s.start,
                        rate: -s.rate,
                        offset: s.at(s.end),
                        ..s.clone()
                    });
                }
            }
            "FREEZE" => {
                let at = p
                    .get("at")
                    .map(seconds)
                    .transpose()?
                    .unwrap_or(span.unwrap_or(c.duration));
                let hold = seconds(&p["hold"])?;
                let grid = ffskill::tools::freeze::placement(
                    &input,
                    c.duration,
                    at,
                    hold,
                    p["mode"].as_str().unwrap_or("insert"),
                );
                let at = if grid.holds_end {
                    c.duration
                } else if grid.at_start {
                    0.
                } else {
                    grid.cut_at
                };
                let frame = if grid.holds_end {
                    (at - 1. / grid.rate).max(0.)
                } else {
                    at
                };
                let hold = grid.duration;
                let s = c
                    .segments
                    .iter()
                    .filter(|s| !s.image)
                    .find(|s| s.start <= frame && s.end > frame)
                    .or_else(|| c.segments.iter().rfind(|s| !s.image))
                    .ok_or("no frame to freeze")?;
                new.append(c, 0., at, 0., 1.)?;
                new.segments.push(Segment {
                    start: at,
                    end: at + hold,
                    offset: s.held_frame.unwrap_or_else(|| s.at(frame)),
                    rate: 0.,
                    held_frame: None,
                    ..s.clone()
                });
                new.append(c, at, c.duration, at + hold, 1.)?;
            }
            _ => new = c.clone(),
        }
        if !new.duration.is_finite() || new.duration <= 0. || new.segments.is_empty() {
            return Err("empty or invalid timeline".into());
        }
        Ok(new)
    }
    pub(super) fn json(&self) -> Value {
        let mut tracks = vec![];
        for (id, kind, image) in [("V1", "video", false), ("V2", "overlay", true)] {
            let segments: Vec<_> = self
                .segments
                .iter()
                .filter(|s| s.image == image)
                .map(Segment::json)
                .collect();
            if !segments.is_empty() {
                tracks.push(json!({"id":id,"kind":kind,"segments":segments}));
            }
        }
        json!({"duration_known":true,"duration":time(self.duration),"tracks":tracks})
    }
    pub(super) fn project(&self, data: &Value, probe: &Value) -> Answer {
        let actual = lead(probe)
            + ffskill::analysis::own_length(&probe["video"])
                .ok_or("timing requires measured video duration")?;
        let fps = probe["video"]["fps"]
            .as_f64()
            .filter(|v| *v > 0.)
            .ok_or("missing frame rate")?;
        // a stretch is written in whole frames: up to one more than the time that was asked for
        if (actual - self.duration).abs() > 1. / fps + 1e-6 {
            return Err("render differs from timeline by more than a frame".into());
        }
        // A word crossing a picture hold still occupies one continuous
        // source interval. Coalesce only when both clocks are contiguous.
        let mut timed: Vec<Segment> = vec![];
        for s in self.segments.iter().filter(|s| !s.image && s.rate != 0.) {
            if let Some(prev) = timed.last_mut()
                && (prev.held_frame.is_some() || s.held_frame.is_some())
                && prev.source == s.source
                && prev.rate == s.rate
                && (prev.end - s.start).abs() < 1e-9
                && (prev.at(prev.end) - s.offset).abs() < 1e-9
            {
                prev.end = s.end;
                prev.held_frame = s.held_frame;
            } else {
                timed.push(s.clone());
            }
        }
        let mut result = json!({});
        for key in ["words", "subtitles"] {
            let mut items = vec![];
            for s in &timed {
                if let Some(list) = data[&s.source][key].as_array() {
                    for v in list {
                        let (a, b) = (seconds(&v["start"])?, seconds(&v["end"])?);
                        let (x, y) = (
                            s.start + (a - s.offset) / s.rate,
                            s.start + (b - s.offset) / s.rate,
                        );
                        let mid = (x + y) / 2.;
                        if key == "words" && (mid < s.start || mid >= s.end) {
                            continue;
                        }
                        let (from, to) = (
                            number(x.min(y).max(s.start)),
                            number(x.max(y).min(s.end).min(actual)),
                        );
                        if to <= from {
                            continue;
                        }
                        let mut entry = v.clone();
                        entry["start"] = json!(from);
                        entry["end"] = json!(to);
                        entry["source"] = json!(s.source);
                        if items.len() >= 100000 {
                            return Err("too many projected items".into());
                        }
                        items.push(entry);
                    }
                }
            }
            items.sort_by(|a, b| {
                a["start"]
                    .as_f64()
                    .unwrap()
                    .total_cmp(&b["start"].as_f64().unwrap())
            });
            result[key] = json!(items);
        }
        Ok(result)
    }
}
pub(super) fn validate(data: &Value, sources: &BTreeMap<String, String>) -> Result<(), String> {
    for (id, tracks) in data
        .as_object()
        .ok_or("timing must be a map keyed by source")?
    {
        if !sources.contains_key(id) {
            return Err(format!("unknown timing source {id}"));
        }
        fields(tracks, "words subtitles")?;
        for list in tracks.as_object().unwrap().values() {
            for v in list.as_array().ok_or("timing array expected")? {
                if !v.is_object()
                    || v.get("source").is_some()
                    || seconds(&v["start"])? >= seconds(&v["end"])?
                {
                    return Err("invalid word or subtitle range".into());
                }
                v["text"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or("missing text")?;
            }
        }
    }
    Ok(())
}
