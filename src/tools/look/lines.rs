//! `look --lines`: one picture for every line that is spoken, with its words under it. What is seen while
//! something is said is checked at a glance, without playing the video.

use crate::captions::{ass_escape, ass_font_name, parse_srt, strip_markup};
use crate::chars::script_in_text;
use crate::decision::escape_filter_path;
use crate::fonts::{Asked, script_font_for_text};
use crate::heard::{self, Ask};
use crate::py::path_join;
use crate::runner::{dirname, make_temp_dir};
use crate::state::{die, die_hint};
use crate::text::{width_em, wrap_text};
use crate::text_tables::SHAPING_SCRIPTS;
use serde_json::{Value, json};

/// More lines than this are not told apart on one sheet.
const MOST: usize = 48;
/// Rows of text under a picture.
const ROWS: usize = 3;

pub struct Line {
    /// Its number in the whole video, from 1.
    pub number: usize,
    pub start: f64,
    pub end: f64,
    pub text: String,
}

pub struct Lines {
    pub all: Vec<Line>,
    /// Where the lines begin that this sheet has no room for, and how many they are.
    pub left: Option<(f64, usize)>,
    language: Option<String>,
    pub from: String,
}

/// The lines between `from` and `to`: of the subtitle file, or as they are heard for `auto`.
pub fn of(
    video: &str,
    file: &str,
    sound: bool,
    (from, to): (f64, f64),
    most: Option<usize>,
) -> Lines {
    let (cues, language, source) = if file == "auto" {
        if !sound {
            die_hint(
                format!("--lines: nothing can be heard in {video}, which has no sound"),
                "give the lines as a subtitle file: --lines FILE.srt",
            );
        }
        let ask = Ask {
            otherwise: "give the lines as a subtitle file: --lines FILE.srt",
            ..Default::default()
        };
        let heard = heard::words(video, &ask);
        (
            heard.cues(26.0, 2, width_em),
            Some(heard.language.clone()),
            heard.from,
        )
    } else {
        if !std::path::Path::new(file).is_file() {
            die(format!("--lines: {file} does not exist"));
        }
        (parse_srt(file), None, crate::runner::basename(file))
    };
    let mut all: Vec<Line> = cues
        .into_iter()
        .map(|(start, end, text)| (start, end, strip_markup(&text).replace('\n', " ")))
        .filter(|c| !c.2.trim().is_empty())
        .enumerate()
        .map(|(i, (start, end, text))| Line {
            number: i + 1,
            start,
            end,
            text: text.trim().to_string(),
        })
        .collect();
    // on from where the last sheet ended, which is where a line begins: what is still being said was on that one
    let on = from > 0.0 && all.iter().any(|l| (l.start - from).abs() < 0.001);
    let from_here = from - if on { 0.001 } else { 0.0 };
    all.retain(|l| (from_here..to).contains(&l.start) || !on && l.start < from && l.end > from);
    if all.is_empty() {
        die_hint(
            format!("--lines: no line of {source} is spoken between {from:.2} s and {to:.2} s"),
            "give the subtitle file of this video, or another --from and --to",
        );
    }
    let room = most.unwrap_or(MOST);
    let left = (all.len() > room).then(|| (all[room].start, all.len() - room));
    all.truncate(room);
    Lines {
        all,
        left,
        language,
        from: source,
    }
}

impl Lines {
    /// The moment a line is shown by: its middle, inside the part that is looked at.
    pub fn at(line: &Line, (from, to): (f64, f64), frame: f64) -> f64 {
        let (a, b) = (line.start.clamp(from, to.max(from)), line.end.min(to));
        ((a + b) / 2.0).clamp(0.0, (to - frame).max(0.0))
    }

    pub fn facts(&self, at: &[f64]) -> Value {
        let lines = self.all.iter().zip(at);
        lines
            .map(|(l, at)| {
                json!({"line": l.number, "start": crate::cache::short(l.start), "end": crate::cache::short(l.end),
                    "at": crate::cache::short(*at), "text": l.text})
            })
            .collect()
    }
}

/// How the sheet is laid out.
pub struct Sheet {
    pub cols: usize,
    pub rows: usize,
    /// A picture, without the room for the text under it.
    pub tile: (i64, i64),
    size: i64,
}

impl Sheet {
    /// `cols`: as many as were asked for, or what suits the picture's shape.
    pub fn of(count: usize, width: i64, (w, h): (i64, i64), cols: Option<usize>) -> Sheet {
        let usual = if h > w { 6 } else { 4 };
        let cols = cols.unwrap_or(usual).clamp(1, count.max(1));
        let wide = (width / cols as i64 / 2 * 2).max(2);
        let high = ((wide as f64 * h as f64 / w.max(1) as f64 / 2.0).round() as i64 * 2).max(2);
        Sheet {
            cols,
            rows: count.div_ceil(cols),
            tile: (wide, high),
            size: (wide / 17).clamp(11, 30),
        }
    }

    pub fn under(&self) -> i64 {
        (self.size as f64 * 1.3 * ROWS as f64) as i64 / 2 * 2 + 8
    }

    /// The filter that writes every line under its picture, on the finished sheet.
    pub fn words(&self, lines: &Lines) -> String {
        let (wide, high) = (self.tile.0, self.tile.1 + self.under());
        let (w, h) = (
            self.cols as i64 * (wide + 2) + 2,
            self.rows as i64 * (high + 2) + 2,
        );
        let all: Vec<&str> = lines.all.iter().map(|l| l.text.as_str()).collect();
        let sample = all.join("\n");
        let asked = Asked {
            lang: lines.language.as_deref(),
            ..Default::default()
        };
        let face = script_font_for_text(&sample, &asked).1;
        let family = face.as_ref().map_or("DejaVu Sans", |f| f.1.as_str());
        let mut ass = format!(
            "[Script Info]\nScriptType: v4.00+\nPlayResX: {w}\nPlayResY: {h}\nWrapStyle: 2\n\n[V4+ Styles]\n\
             Format: Name,Fontname,Fontsize,PrimaryColour,SecondaryColour,OutlineColour,BackColour,Bold,Italic,Underline,StrikeOut,ScaleX,ScaleY,Spacing,Angle,BorderStyle,Outline,Shadow,Alignment,MarginL,MarginR,MarginV,Encoding\n\
             Style: L,{},{},&H00F0E8E2,&H00F0E8E2,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,0,0,7,0,0,0,1\n\n[Events]\n\
             Format: Layer,Start,End,Style,Name,MarginL,MarginR,MarginV,Effect,Text\n",
            ass_font_name(family),
            self.size
        );
        for (i, l) in lines.all.iter().enumerate() {
            let x = 2 + (i % self.cols) as i64 * (wide + 2);
            let y = 2 + (i / self.cols) as i64 * (high + 2) + self.tile.1;
            let number = format!("{}  ", l.number);
            let room = (wide - 12) as f64 / self.size as f64;
            let mut text = wrap_text(
                &format!("{number}{}", l.text),
                room.max(2.0),
                "phrase",
                lines.language.as_deref(),
                true,
                &mut vec![],
            );
            if text.len() > ROWS {
                text.truncate(ROWS);
                text[ROWS - 1].push('…');
            }
            let text: Vec<String> = text.iter().map(|t| ass_escape(t)).collect();
            let text = text.join("\\N");
            let digits = l.number.to_string();
            let text = match text.strip_prefix(&digits) {
                Some(rest) => format!("{{\\c&H83E62C&}}{digits}{{\\c&HF0E8E2&}}{rest}"),
                None => text,
            };
            ass += &format!(
                "Dialogue: 0,0:00:00.00,9:59:59.00,L,,0,0,0,,{{\\pos({},{})\\clip({x},{y},{},{})}}{text}\n",
                x + 6,
                y + 4,
                x + wide,
                y + self.under()
            );
        }
        let dir = make_temp_dir("ffmpeg-skill-lines-");
        let file = path_join(&dir, "lines.ass");
        crate::planfile::makes(&file);
        crate::files::own_text(&file, ass);
        let shaped = script_in_text(&sample, |s| SHAPING_SCRIPTS.contains(&s)).is_some();
        let fonts = face.map_or(String::new(), |f| {
            format!(":fontsdir={}", escape_filter_path(&dirname(&f.0)))
        });
        format!(
            "ass=filename={}{}{fonts}",
            escape_filter_path(&file),
            if shaped { ":shaping=complex" } else { "" }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_has_room_for_every_line() {
        let s = Sheet::of(10, 1280, (1920, 1080), None);
        assert_eq!((s.cols, s.rows, s.tile), (4, 3, (320, 180)));
        let s = Sheet::of(10, 1280, (1080, 1920), None);
        assert_eq!((s.cols, s.rows, s.tile), (6, 2, (212, 376)));
        assert_eq!(Sheet::of(2, 1280, (1920, 1080), None).cols, 2);
    }

    #[test]
    fn a_line_is_shown_by_its_middle() {
        let line = |start, end| Line {
            number: 1,
            start,
            end,
            text: String::new(),
        };
        assert_eq!(Lines::at(&line(1.0, 3.0), (0.0, 10.0), 0.04), 2.0);
        // what is heard after the last picture is shown by that picture
        assert_eq!(Lines::at(&line(9.8, 12.0), (0.0, 10.0), 0.04), 9.9);
        assert_eq!(Lines::at(&line(10.0, 12.0), (0.0, 10.0), 0.04), 9.96);
    }
}
