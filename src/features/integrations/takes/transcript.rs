//! Scribe/Whisper interchange. Keep sound events in the reading view only.
use super::*;
fn word() -> String {
    "word".into()
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Word {
    #[serde(alias = "word")]
    pub text: String,
    pub start: f64,
    pub end: f64,
    #[serde(default = "word", rename = "type", alias = "kind")]
    pub kind: String,
    #[serde(default, alias = "speaker")]
    pub speaker_id: Option<String>,
}
pub(super) fn read_words(path: &str, duration: f64) -> Result<Vec<Word>, String> {
    let data = read(path)?;
    let mut entries = Vec::new();
    if let Some(groups) = data["segments"]
        .as_array()
        .filter(|_| data.get("words").is_none())
    {
        for group in groups {
            entries.extend(
                group["words"]
                    .as_array()
                    .ok_or("expected word timestamps in every segment")?,
            );
        }
    } else {
        entries.extend(
            data["words"]
                .as_array()
                .or_else(|| data.as_array())
                .ok_or("expected words")?,
        );
    }
    let mut out = Vec::new();
    for item in entries {
        if item["type"] != "spacing" {
            out.push(decode(item)?)
        }
    }
    validate(&mut out, path, duration)?;
    Ok(out)
}
pub(super) fn validate(words: &mut [Word], path: &str, duration: f64) -> Result<(), String> {
    let mut last = 0.;
    for w in words {
        w.text = w.text.split_whitespace().collect::<Vec<_>>().join(" ");
        // The sound is often a little longer than the picture, and the last word ends in it.
        if w.start < duration && w.end <= duration + 0.5 {
            w.end = w.end.min(duration);
        }
        if !matches!(w.kind.as_str(), "word" | "audio_event")
            || !w.start.is_finite()
            || !w.end.is_finite()
            || w.start < last
            || w.end <= w.start
            || w.end > duration + 0.001
            || w.text.is_empty()
            || w.speaker_id
                .as_ref()
                .is_some_and(|s| s.chars().any(char::is_control))
        {
            return Err(format!(
                "invalid or unordered word in {path} at {}",
                w.start
            ));
        }
        last = w.start;
    }
    Ok(())
}
fn text(words: &[Word]) -> String {
    let mut out = String::new();
    for w in words {
        let unspaced = |c: char| matches!(c,'　'..='ヿ'|'㐀'..='鿿'|'！'..='～');
        let s = &w.text;
        if !(out.is_empty()
            || s.starts_with([',', '.', '!', '?', ':', ';', '、', '。'])
            || out.ends_with(unspaced) && s.starts_with(unspaced))
        {
            out.push(' ')
        }
        if w.kind == "audio_event" && !s.starts_with('(') {
            out.push_str(&format!("({s})"))
        } else {
            out.push_str(s)
        }
    }
    out
}
#[cfg(test)]
fn pack(words: &[Word], gap: f64) -> String {
    Choices::default().add("", words, gap)
}

#[derive(Default)]
pub(super) struct Choices(BTreeMap<String, Vec<Value>>);
impl Choices {
    pub(super) fn repeats(self) -> Vec<Value> {
        self.0
            .into_iter()
            .filter(|(_, ranges)| ranges.len() > 1)
            .map(|(phrase, ranges)| json!({"phrase":phrase,"ranges":ranges}))
            .collect()
    }
    pub(super) fn add(&mut self, id: &str, words: &[Word], gap: f64) -> String {
        if words.is_empty() {
            return "  _No timed entries._\n\n".into();
        }
        let mut start = 0;
        let mut end = 0.0_f64;
        let mut out = String::new();
        for (i, w) in words.iter().enumerate() {
            end = end.max(w.end);
            if words
                .get(i + 1)
                .is_some_and(|n| n.start - end + 1e-9 < gap && n.speaker_id == w.speaker_id)
            {
                continue;
            }
            let group = &words[start..=i];
            let phrase = text(group);
            let key = phrase
                .trim_end_matches([',', '.', '?', '!', ':', ';', '、', '。', '！', '？'])
                .to_lowercase();
            if !key.is_empty() && group.iter().all(|x| x.kind == "word") {
                self.0
                    .entry(key)
                    .or_default()
                    .push(json!({"source":id,"start":words[start].start,"end":end,"quote":phrase}));
            }
            let who = w
                .speaker_id
                .as_deref()
                .map(|s| format!(" S{}", s.trim_start_matches("speaker_")))
                .unwrap_or_default();
            out.push_str(&format!(
                "  [{:06.2}-{:06.2}]{who} {}\n",
                words[start].start, end, phrase
            ));
            start = i + 1;
            end = 0.;
        }
        out.push('\n');
        out
    }
}
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Style {
    pub words: Option<usize>,
    pub uppercase: Option<bool>,
    pub case: Option<String>,
    pub bold: Option<bool>,
    pub outline: Option<u32>,
    pub color: Option<String>,
    pub font: Option<String>,
    pub size: Option<u32>,
    pub margin: Option<u32>,
}
impl Style {
    pub fn filter(&self) -> Result<String, String> {
        let font = self.font.as_deref().unwrap_or("Arial");
        let size = self.size.unwrap_or(18);
        let margin = self.margin.unwrap_or(35);
        let bold = u8::from(self.bold.unwrap_or(true));
        let outline = self.outline.unwrap_or(2);
        let rgb = self.color.as_deref().unwrap_or("FFFFFF");
        if rgb.len() != 6
            || !rgb.bytes().all(|b| b.is_ascii_hexdigit())
            || outline > 12
            || self.case.as_deref().is_some_and(|v| {
                !matches!(v, "natural" | "upper" | "title") || self.uppercase.is_some()
            })
        {
            return Err("invalid caption style or conflicting case".into());
        }
        let bgr = format!("{}{}{}", &rgb[4..], &rgb[2..4], &rgb[..2]);
        if font.is_empty()
            || !font
                .chars()
                .all(|c| c.is_alphanumeric() || " -_".contains(c))
            || !(1..=120).contains(&size)
            || margin > 250
            || !(1..=30).contains(&self.words.unwrap_or(2))
        {
            return Err("invalid caption style".into());
        }
        Ok(format!(
            "subtitles=master.srt:force_style='Fontname={font},Fontsize={size},Bold={bold},PrimaryColour=&H00{bgr},MarginV={margin},Outline={outline},Shadow=0'"
        ))
    }
    pub fn cues(&self, entries: &[Word]) -> Vec<captions::Cue> {
        let words: Vec<_> = entries
            .iter()
            .filter(|w| w.kind == "word")
            .cloned()
            .collect();
        let mut start = 0;
        let mut cues = vec![];
        for (i, w) in words.iter().enumerate() {
            let count = i + 1 - start;
            let need = self.words.unwrap_or(2);
            let full = count >= need
                && (self.words.is_some() || count >= 3 || w.end - words[start].start >= 0.35);
            if !full
                && !w
                    .text
                    .ends_with(['.', ',', '?', '!', ':', ';', '。', '、', '！', '？'])
                && words
                    .get(i + 1)
                    .is_some_and(|n| n.speaker_id == w.speaker_id && n.start - w.end < 0.3)
            {
                continue;
            }
            let mut line = text(&words[start..=i]);
            match self.case.as_deref() {
                Some("title") => {
                    line = line
                        .split_whitespace()
                        .map(|w| {
                            let mut chars = w.chars();
                            let mut out = chars.next().unwrap().to_uppercase().to_string();
                            out.push_str(&chars.as_str().to_lowercase());
                            out
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                }
                Some("natural") => (),
                _ if self.uppercase.unwrap_or(true) => line = line.to_uppercase(),
                _ => (),
            }
            // FFmpeg treats unknown tags as markup and burns HTML entities
            // literally. A word joiner after the opening bracket preserves it.
            let line = line
                .replace('<', "<\u{2060}")
                .replace('{', "{\u{2060}")
                .replace('\\', "\\\u{2060}");
            cues.push((words[start].start, w.end, line));
            start = i + 1;
        }
        cues
    }
}
/// Propose retained phrases, using the same conservative lexicon as audio-production.
/// Unknown speech and overlapping speakers require a deliberate choice.
pub(super) fn suggestions(
    id: &str,
    entries: &[Word],
    duration: f64,
    gap: f64,
) -> Result<Vec<Value>, String> {
    let words: Vec<_> = entries.iter().filter(|w| w.kind == "word").collect();
    if words.is_empty() {
        return Err(format!("{id}: suggestions require word timestamps"));
    }
    let (_, detect) = crate::features::native::lookup("audio-production/fillers").unwrap();
    let raw: Vec<_> = words
        .iter()
        .map(|w| json!({"start":w.start,"end":w.end,"text":w.text}))
        .collect();
    let hits = detect(
        &json!({"duration":duration,"words":raw,"pad":0.,"merge_gap":0.,"lexicon":{"presets":["en","ja","zh"]}}),
    )?;
    let mut keep = vec![true; words.len()];
    for run in hits["runs"].as_array().unwrap() {
        let first = run[0].as_u64().unwrap() as usize;
        let last = run[1].as_u64().unwrap() as usize;
        keep[first..last].fill(false);
    }
    let mut ranges = vec![];
    let mut i = 0;
    while i < words.len() {
        if !keep[i] {
            i += 1;
            continue;
        }
        let start = words[i].start;
        while i + 1 < words.len() && keep[i + 1] && words[i + 1].start - words[i].end < gap {
            i += 1
        }
        ranges.push(json!({"source":id,"start":start,"end":words[i].end}));
        i += 1;
    }
    Ok(ranges)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn token(s: &str, at: f64) -> Word {
        Word {
            text: s.into(),
            start: at,
            end: at + 0.1,
            speaker_id: None,
            kind: word(),
        }
    }
    #[test]
    fn overlapping_words_share_the_latest_end_in_candidates_and_notes() {
        let mut words = [token("hello", 0.4), token("world", 0.64)];
        words[0].end = 0.96;
        let mut choices = Choices::default();
        for take in ["A", "B"] {
            let view = choices.add(take, &words, 0.5);
            assert!(view.contains("000.40-000.96"), "{view}");
        }
        let repeated = choices.repeats();
        assert_eq!(repeated[0]["ranges"][1]["end"], 0.96);
    }

    #[test]
    fn suggestions_leave_out_what_is_only_a_sound() {
        let said = ["嗯", "那个", "呃", "um", "えーと", "好"];
        let words: Vec<_> = (0..).zip(said).map(|(n, s)| token(s, n as f64)).collect();
        let kept = suggestions("A", &words, 6., 0.5).unwrap();
        let starts: Vec<_> = kept.iter().map(|r| r["start"].as_f64().unwrap()).collect();
        assert_eq!(starts, [1., 5.]);
    }

    #[test]
    fn pack_preserves_events_and_splits_on_speaker_and_gap() {
        let mut a = token("laughs", 0.3);
        a.kind = "audio_event".into();
        let mut b = token("no", 0.45);
        b.speaker_id = Some("speaker_2".into());
        let w = [token("uh", 0.), a, b, token("ok", 1.2)];
        let p = pack(&w, 0.5);
        assert!(p.contains("uh (laughs)\n") && p.contains("S2 no\n") && p.lines().count() == 4);
        assert_eq!(Style::default().cues(&w).len(), 3);
    }
    #[test]
    fn no_unreadable_listener_results() {
        // a last word that runs a little past the picture ends with it
        let mut w = [token("late", 0.9)];
        assert!(validate(&mut w, "voice", 0.95).is_ok());
        assert_eq!((w[0].start, w[0].end), (0.9, 0.95));
        // one that runs far past it, or begins after it, was not heard in this file
        w[0].end = 1.46;
        assert!(validate(&mut w, "voice", 0.95).is_err());
        let mut w = [token("late", 0.96)];
        assert!(validate(&mut w, "voice", 0.95).is_err());
        w[0].end = w[0].start;
        assert!(validate(&mut w, "voice", 2.).is_err());
    }
    #[test]
    fn compact_captions() {
        let w = [
            token("what", 0.),
            token("a", 0.1),
            token("day!", 0.2),
            token("東京", 1.),
            token("へ", 1.2),
        ];
        let cues = Style::default().cues(&w);
        assert_eq!(cues[0].2, "WHAT A DAY!");
        assert_eq!(cues[1].2, "東京へ");
    }
}
