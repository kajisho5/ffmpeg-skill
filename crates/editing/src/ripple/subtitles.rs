//! Preserve cue text and WebVTT settings. Round mapped endpoints independently to milliseconds.
use super::{Tick, Timeline, round};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Track {
    format: String,
    text: String,
}

fn timestamp(s: &str) -> Option<Tick> {
    let (time, ms) = s.split_once(['.', ','])?;
    let number = |v: &str| {
        v.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| v.parse::<u32>().ok())
            .flatten()
            .map(Tick::from)
    };
    let mut parts = time.rsplit(':');
    let secs = parts.next()?;
    let mins = parts.next()?;
    let hours = number(parts.next().unwrap_or("0"))?;
    if parts.next().is_some()
        || ms.len() != 3
        || secs.len() != 2
        || mins.len() > 2
        || number(mins)? >= 60
        || number(secs)? >= 60
    {
        return None;
    }
    Some(((hours * 60 + number(mins)?) * 60 + number(secs)?) * 1000 + number(ms)?)
}

fn stamp(t: Tick, sep: char) -> String {
    format!(
        "{:02}:{:02}:{:02}{sep}{:03}",
        t / 3600000,
        t / 60000 % 60,
        t / 1000 % 60,
        t % 1000
    )
}

impl Track {
    pub(super) fn retime(self, tl: &Timeline) -> Result<Value, String> {
        let sep = match self.format.as_str() {
            "srt" => ',',
            "vtt" => '.',
            _ => return Err("expected srt or vtt".into()),
        };
        let text = self
            .text
            .trim_start_matches('\u{feff}')
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        let lines: Vec<_> = text.lines().collect();
        let mut out = vec![];
        let (mut cues, mut dropped, mut shortened) = (0, 0, 0);
        let ms = tl.clock.second / 1000;
        for block in lines
            .split(|line| line.trim().is_empty())
            .filter(|b| !b.is_empty())
        {
            if sep == '.'
                && block
                    .iter()
                    .any(|l| l.trim_start().starts_with("X-TIMESTAMP-MAP"))
            {
                return Err("WebVTT X-TIMESTAMP-MAP is unsupported".into());
            }
            let Some(at) = block.iter().position(|l| l.contains("-->")) else {
                if sep == '.'
                    && matches!(
                        block[0].split_whitespace().next(),
                        Some("WEBVTT" | "NOTE" | "STYLE" | "REGION")
                    )
                {
                    out.push(block.join("\n"));
                    continue;
                }
                return Err("subtitle block without cue timing".into());
            };
            if at > 1 || block[at + 1..].iter().any(|l| l.contains("-->")) {
                return Err("malformed subtitle block".into());
            }
            if sep == '.'
                && block[at + 1..].iter().any(|line| {
                    line.split('<')
                        .skip(1)
                        .any(|s| s.starts_with(|c: char| c.is_ascii_digit()))
                })
            {
                return Err("WebVTT inline timestamps are unsupported".into());
            }
            let (start, right) = block[at].split_once("-->").unwrap();
            let right = right.trim_start();
            let (end, suffix) =
                right.split_at(right.find(char::is_whitespace).unwrap_or(right.len()));
            let a = timestamp(start.trim()).ok_or("invalid subtitle start")? * ms;
            let b = timestamp(end).ok_or("invalid subtitle end")? * ms;
            if b < a {
                return Err("subtitle end precedes start".into());
            }
            cues += 1;
            let (s, e) = (tl.map(a), tl.map(b));
            let (s_ms, e_ms) = (round(s, ms), round(e, ms));
            if e_ms <= s_ms {
                dropped += 1;
                continue;
            }
            if e - s + ms < b - a {
                shortened += 1;
            }
            let mut cue = if sep == ',' {
                vec![(cues - dropped).to_string()]
            } else {
                block[..at].iter().map(|s| s.to_string()).collect()
            };
            cue.push(format!(
                "{} --> {}{suffix}",
                stamp(s_ms, sep),
                stamp(e_ms, sep)
            ));
            cue.extend(block[at + 1..].iter().map(|s| s.to_string()));
            out.push(cue.join("\n"));
        }
        Ok(
            json!({"format":self.format,"text":out.join("\n\n")+"\n","counts":{"cues":cues,"dropped":dropped,"shortened":shortened}}),
        )
    }
}
