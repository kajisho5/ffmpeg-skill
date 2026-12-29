//! CMX 3600 hard cuts. Refuse unsupported events instead of losing them.
//! Reuse the same timecode conversion as the delivery tools.
use super::*;
use ffskill::decision::{Frac, start_tc_frames, tc_label};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Event {
    id: String,
    channel: String,
    name: String,
    path: String,
    source_in: u64,
    record_in: u64,
    record_out: u64,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Timeline {
    title: String,
    rate: [u32; 2],
    drop_frame: bool,
    start_frame: u64,
    events: Vec<Event>,
}
const CHANNELS: [&str; 5] = ["V", "A", "A2", "A3", "A4"];
pub(super) struct Clock {
    rate: Frac,
    drop: bool,
    day: u64,
}
impl Clock {
    pub(super) fn new([n, d]: [u32; 2], drop: bool) -> Result<Self, String> {
        check(
            d > 0
                && n > 0
                && ((d == 1 && n <= 99) || (d == 1001 && matches!(n, 24000 | 30000 | 60000))),
            "unsupported timebase",
        )?;
        check(
            !drop || d == 1001 && matches!(n, 30000 | 60000),
            "drop frame needs 30000/1001 or 60000/1001",
        )?;
        let fps = (n as u64).div_ceil(d as u64);
        Ok(Self {
            rate: (n.into(), d.into()),
            drop,
            day: fps * 86400 - if drop { fps / 15 * 9 * 144 } else { 0 },
        })
    }
    pub(super) fn label(&self, n: u64) -> Result<String, String> {
        check(n < self.day, "timecode exceeds 24 hours")?;
        Ok(tc_label(n.into(), self.rate, self.drop))
    }
    pub(super) fn frames(&self, s: &str) -> Result<u64, String> {
        let n = start_tc_frames(&json!({"value":s,"drop_frame":self.drop}), self.rate) as u64;
        check(self.label(n)? == s, "invalid or skipped timecode label")?;
        Ok(n)
    }
}
fn valid(s: &str) -> bool {
    !s.is_empty() && s.trim() == s && !s.chars().any(char::is_control)
}
fn write(t: &mut Timeline) -> Result<String, String> {
    check(
        valid(&t.title) && (1..=999).contains(&t.events.len()),
        "expected title and 1..999 events",
    )?;
    let clock = Clock::new(t.rate, t.drop_frame)?;
    let mut ids = BTreeSet::new();
    let mut ends = [0; 5];
    let index = |e: &Event| CHANNELS.iter().position(|v| *v == e.channel);
    t.events.sort_by_key(|e| (e.record_in, index(e)));
    let mut out = format!(
        "TITLE: {}\nFCM: {}DROP FRAME\n",
        t.title,
        if t.drop_frame { "" } else { "NON-" }
    );
    for (i, e) in t.events.iter().enumerate() {
        let ch = index(e).ok_or("expected V, A, A2, A3 or A4")?;
        check(
            valid(&e.name) && valid(&e.path) && valid(&e.id) && ids.insert(&e.id),
            "invalid clip or duplicate id",
        )?;
        check(
            e.record_in >= ends[ch] && e.record_out > e.record_in,
            "overlap or empty event",
        )?;
        ends[ch] = e.record_out;
        let plus = |a: u64, b: u64| clock.label(a.saturating_add(b));
        writeln!(
            out,
            "\n{:03}  AX       {:<5} C        {} {} {} {}",
            i + 1,
            e.channel,
            clock.label(e.source_in)?,
            plus(e.source_in, e.record_out - e.record_in)?,
            plus(t.start_frame, e.record_in)?,
            plus(t.start_frame, e.record_out)?
        )
        .unwrap();
        writeln!(
            out,
            "* FROM CLIP NAME: {}\n* SOURCE FILE: {}\n* NLE-BRIDGE ID: {}",
            e.name, e.path, e.id
        )
        .unwrap();
    }
    Ok(out)
}
pub(super) fn export(doc: &Value) -> Answer {
    let mut t: Timeline = parse(doc)?;
    Ok(json!({"edl":write(&mut t)?}))
}
pub(super) fn import(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        rate: [u32; 2],
        start_frame: u64,
        edl: String,
    }
    let Request {
        rate,
        start_frame,
        edl,
    } = parse(doc)?;
    let mut lines = edl.lines().filter(|l| !l.trim().is_empty());
    let read = |s: Option<&str>, prefix: &str| {
        s.and_then(|s| s.strip_prefix(prefix))
            .map(String::from)
            .ok_or_else(|| format!("expected {prefix}"))
    };
    let title = read(lines.next(), "TITLE: ")?;
    let drop_frame = match lines.next() {
        Some("FCM: NON-DROP FRAME") => false,
        Some("FCM: DROP FRAME") => true,
        _ => return Err("missing FCM".into()),
    };
    let clock = Clock::new(rate, drop_frame)?;
    let mut events = vec![];
    while let Some(line) = lines.next() {
        let fields: Vec<_> = line.split_whitespace().collect();
        check(
            fields.len() == 8
                && fields[0].parse::<usize>() == Ok(events.len() + 1)
                && fields[1] == "AX"
                && fields[3] == "C",
            "expected sequential AX hard cuts",
        )?;
        let source_in = clock.frames(fields[4])?;
        let end = clock.frames(fields[5])?;
        let origin = |tc: &str| {
            clock
                .frames(tc)?
                .checked_sub(start_frame)
                .ok_or_else(|| "event before timeline".to_string())
        };
        let record_in = origin(fields[6])?;
        let record_out = origin(fields[7])?;
        check(
            end > source_in && record_out > record_in && end - source_in == record_out - record_in,
            "source and record durations differ",
        )?;

        let name = read(lines.next(), "* FROM CLIP NAME: ")?;
        let path = read(lines.next(), "* SOURCE FILE: ")?;
        let id = read(lines.next(), "* NLE-BRIDGE ID: ")?;

        events.push(Event {
            id,
            name,
            path,
            channel: fields[2].into(),
            source_in,
            record_in,
            record_out,
        });
    }
    let mut t = Timeline {
        title,
        rate,
        drop_frame,
        start_frame,
        events,
    };
    write(&mut t)?;
    Ok(json!(t))
}
pub(super) fn diff(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        before: Timeline,
        after: Timeline,
    }
    let Request {
        mut before,
        mut after,
    } = parse(doc)?;
    write(&mut before)?;
    write(&mut after)?;
    check(
        before.rate == after.rate
            && before.drop_frame == after.drop_frame
            && before.start_frame == after.start_frame,
        "timebases or timeline starts differ",
    )?;
    let by_id = |items: Vec<Event>| {
        items
            .into_iter()
            .map(|e| (e.id.clone(), e))
            .collect::<BTreeMap<_, _>>()
    };
    let a = by_id(before.events);
    let b = by_id(after.events);
    let mut changes = vec![];
    for id in a.keys().chain(b.keys()).collect::<BTreeSet<_>>() {
        if a.get(id) != b.get(id) {
            changes.push(json!({"id":id,"before":a.get(id),"after":b.get(id)}))
        }
    }
    Ok(json!({"changes":changes,"title_changed":before.title!=after.title}))
}
