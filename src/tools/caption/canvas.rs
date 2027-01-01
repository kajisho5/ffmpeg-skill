//! `--captions-only`: the captions as a clip of their own, to lay over the film in another program. They
//! are drawn on a canvas that is as large, as quick and as long as the film, in RGB, and made what the
//! file holds at the end.

use crate::alpha::{self, Line};
use crate::analysis::display_size;
use crate::args::Parsed;
use crate::color::validate_color;
use crate::decision::{source_rate, truthy};
use crate::state::{die_hint, note, st};
use serde_json::{Value, json};

/// What lies behind the captions.
pub enum Behind {
    Nothing(&'static Line),
    Colour(String),
}

/// The green that keyers look for.
const GREEN: &str = "0x00FF00";

/// What `--captions-only` asks for. `output`: the one that was named.
pub fn asked(a: &Parsed, mux: bool, output: Option<&str>) -> Option<Behind> {
    let x = a.str("captions_only")?;
    if mux {
        die_hint(
            "--captions-only draws the captions; --mode mux adds them as a track and draws nothing",
            "drop --mode mux",
        );
    }
    let colour = match x.to_lowercase().as_str() {
        "transparent" | "none" | "alpha" => {
            return Some(Behind::Nothing(alpha::for_output(
                "--captions-only",
                output,
            )));
        }
        "green" | "greenscreen" | "green-screen" => GREEN.to_string(),
        _ => x.clone(),
    };
    if std::path::Path::new(&x).is_file() {
        die_hint(
            format!("--captions-only {x}: that is a file, not what is to be behind the captions"),
            "ffmpeg-skill caption VIDEO --srt FILE --captions-only transparent",
        );
    }
    validate_color(&colour, "--captions-only");
    Some(Behind::Colour(colour))
}

impl Behind {
    /// The extension of an output nobody named.
    pub fn ext(&self) -> &'static str {
        match self {
            Behind::Nothing(l) => l.default_ext(),
            Behind::Colour(_) => "mp4",
        }
    }

    pub fn line(&self) -> Option<&'static Line> {
        match self {
            Behind::Nothing(l) => Some(l),
            Behind::Colour(_) => None,
        }
    }
}

/// The canvas as an input of its own.
pub struct Canvas {
    pub behind: Behind,
    /// What `probe` would say of it.
    pub meta: Value,
    pub frames: i64,
    source: String,
}

impl Canvas {
    /// For the film `of`, whose picture ends at `end`.
    pub fn new(behind: Behind, of: &Value, end: f64) -> Canvas {
        let (w, h) = display_size(&of["video"]);
        let rate = source_rate(of, 1);
        let frames = ((end * rate.value).round() as i64).max(1);
        let seconds = frames as f64 / rate.value;
        let (colour, pix) = match &behind {
            Behind::Nothing(_) => ("black@0", "gbrap"),
            Behind::Colour(c) => (c.as_str(), "gbrp"),
        };
        if truthy(&of["video"]["variable_frame_rate_suspected"]) {
            note(format!(
                "the film's pictures are unevenly apart; the captions' clip has {} a second",
                rate.text
            ));
        }
        let source = format!(
            "color=c={colour}:size={w}x{h}:rate={},format={pix}",
            rate.text
        );
        let meta = json!({
            "duration": seconds, "audio": null, "audio_streams": [],
            "video": {"codec": "rawvideo", "width": w, "height": h, "display_width": w, "display_height": h,
                "sample_aspect_ratio": "1:1", "fps": rate.value, "r_frame_rate": rate.text,
                "avg_frame_rate": rate.text, "variable_frame_rate_suspected": false, "pix_fmt": pix,
                "bit_depth": 8, "field_order": "progressive", "hdr": false, "bt2020_or_hdr": false,
                "rotation": 0, "nb_frames": frames, "duration": seconds, "start_time": 0.0},
        });
        Canvas {
            behind,
            meta,
            frames,
            source,
        }
    }

    /// A result's `captions_only`.
    pub fn facts(&self) -> Value {
        let behind = match &self.behind {
            Behind::Nothing(_) => "transparent",
            Behind::Colour(c) => c,
        };
        json!({"behind": behind, "frames": self.frames, "fps": self.meta["video"]["fps"]})
    }

    pub fn input(&self) -> Vec<String> {
        ["-f", "lavfi", "-i", &self.source].map(String::from).into()
    }

    /// What libass drew on nothing is multiplied by its own alpha: a soft edge would be dark once laid
    /// over a picture.
    pub fn straight(&self) -> &'static str {
        match self.behind {
            Behind::Nothing(_) if crate::runner::ffmpeg_version() >= (9, 0) => {
                ",setparams=alpha_mode=premultiplied,unpremultiply=inplace=1"
            }
            Behind::Nothing(_) => ",unpremultiply=inplace=1",
            Behind::Colour(_) => "",
        }
    }

    /// The end of the graph: from RGB to what the file holds.
    pub fn finish(&self) -> String {
        match &self.behind {
            Behind::Nothing(l) => format!(
                "{},{}",
                alpha::source_format(&self.meta),
                alpha::finish_chain(l, None, &self.meta, false)
            ),
            Behind::Colour(_) => String::new(),
        }
    }

    /// The `alpha` step: something is drawn, and something is left free, in the file as it was written.
    pub fn check(&self, output: &str, extra: &mut Vec<(String, Value)>) {
        if self.behind.line().is_none() || st().dry_run {
            return;
        }
        extra.push((
            "verification".into(),
            json!([alpha::drawn_on_nothing(output)]),
        ));
    }
}
