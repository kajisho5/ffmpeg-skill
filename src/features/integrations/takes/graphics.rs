//! Render a template onto a transparent plate at the delivery size and rate.
//! Reuse the graphics tool's animation, font handling and alpha verification.
use super::*;
mod typing;

#[derive(Deserialize, Serialize)]
#[serde(tag = "template", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum Graphic {
    Progress {},
    Countdown {
        from: u32,
    },
    Hook {
        title: String,
    },
    Meme {
        top: Option<String>,
        bottom: Option<String>,
    },
    Typewriter {
        text: String,
        font: Option<String>,
        color: Option<String>,
    },
    LowerThird {
        name: String,
        title: Option<String>,
    },
    Title {
        title: String,
        subtitle: Option<String>,
    },
    Chapter {
        title: String,
    },
    Sticker {
        text: String,
    },
    Bug {
        title: String,
    },
}
impl Graphic {
    fn options(&self) -> Result<Vec<String>, String> {
        match self {
            Self::Typewriter { text, font, color } => {
                typing::validate(
                    text,
                    font.as_deref().unwrap_or("DejaVu Sans"),
                    color.as_deref().unwrap_or("FFFFFF"),
                )?;
                return Ok(vec![]);
            }
            Self::Countdown { from } if *from > 600 => {
                return Err("countdown from must be 0–600".into());
            }
            Self::Meme {
                top: None,
                bottom: None,
            } => return Err("meme requires top or bottom".into()),
            _ => (),
        }
        let mut args = vec![];
        for (key, value) in serde_json::to_value(self).unwrap().as_object().unwrap() {
            if let Some(n) = value.as_u64() {
                args.push(format!("--{key}={n}"))
            }
            if let Some(text) = value.as_str() {
                if text.trim().is_empty() || text.chars().any(char::is_control) {
                    return Err(format!("invalid graphic {key}"));
                }
                args.push(format!("--{key}={text}"));
            }
        }
        Ok(args)
    }
}
impl Overlay {
    pub(super) fn validate(&self, base: &str) -> Result<(), String> {
        if self.still && self.hold_last {
            return Err("choose still or hold_last".into());
        }
        match (&self.file, &self.graphic) {
            (Some(path), None) => regular(&source(base, path)),
            (None, Some(g)) if !self.still && !self.hold_last => {
                g.options()?;
                if !(0.5..=60.).contains(&self.duration) {
                    return Err("graphic duration must be 0.5–60 s".into());
                }
                Ok(())
            }
            _ => Err("choose either file (optionally still) or graphic".into()),
        }
    }
    pub(super) fn plate(
        &self,
        dir: &str,
        base: &str,
        i: usize,
        size: (u32, u32),
        rate: &str,
        start: f64,
    ) -> Result<String, String> {
        if let Some(path) = &self.file {
            return Ok(source(base, path));
        }
        let graphic = self.graphic.as_ref().ok_or("missing graphic")?;
        let blank = join(dir, &format!("blank-{i}.mov"));
        let src = format!(
            "color=black@0:s={}x{}:r={rate}:d={},format=argb",
            size.0, size.1, self.duration
        );

        let asset = join(dir, &format!("graphic-{i}.mov"));
        if let Graphic::Typewriter { text, font, color } = graphic {
            let name = format!("typing-{i}.ass");
            // Resolve both ends on the same clock. Rounding a relative
            // duration again would delay the last letter by a frame.
            let hz = super::rate(rate)?;
            let first = frame_at(start, hz);
            let span = frame_at(start + self.duration, hz) - first;
            let reveal = frame_at(start + self.reveal.unwrap_or(self.duration * 0.6), hz) - first;
            let script = typing::script(
                text,
                font.as_deref().unwrap_or("DejaVu Sans"),
                color.as_deref().unwrap_or("FFFFFF"),
                span as usize,
                reveal.min(span - 1) as usize,
                size,
            );
            write(dir, &name, &script)?;
            ff(
                dir,
                &[
                    "-f",
                    "lavfi",
                    "-i",
                    &src,
                    "-vf",
                    // One ASS centisecond per frame, then restore the video clock.
                    &format!(
                        "format=yuva444p,settb=1/100,setpts=N,ass={name}:alpha=1,settb=1/({rate}),setpts=N"
                    ),
                    // Reset the frame duration too. The ASS clock can otherwise
                    // leave the MOV ending at the last frame's start.
                    "-r",
                    rate,
                    "-c:v",
                    "qtrle",
                    &asset,
                ],
            )?;
            return Ok(asset);
        }
        ff(dir, &["-f", "lavfi", "-i", &src, "-c:v", "qtrle", &blank])?;
        let mut args = vec![
            blank.clone(),
            "--keep-alpha".into(),
            "--alpha-codec=qtrle".into(),
            "-o".into(),
            asset.clone(),
        ];
        args.extend(graphic.options()?);
        if matches!(graphic, Graphic::Hook { .. }) {
            args.push(format!("--duration={}", self.duration))
        }

        tool("graphics", &args)?;
        fs::remove_file(blank).map_err(|e| e.to_string())?;
        Ok(asset)
    }
}

/// Check the alpha of the used part, not just an advertised pixel format.
pub(super) fn verify_alpha(
    dir: &str,
    path: &str,
    duration: f64,
    still: bool,
) -> Result<(), String> {
    let mut args = vec![];
    if ffskill::alpha::in_vp9(path) {
        args.extend(["-c:v", "libvpx-vp9"])
    }
    let span = duration.to_string();
    // Inspect the same video as the overlay, irrespective of resolution.
    args.extend(["-i", path, "-map", "0:v:0"]);
    if still {
        args.extend(["-frames:v", "1"])
    }
    args.extend(["-t",&span,"-an","-vf","alphaextract,format=gray,scale=in_range=full:out_range=full,format=yuv444p,signalstats,metadata=mode=print:file=-","-f","null","-"]);
    let raw = ff(dir, &args).map_err(|e| format!("alpha verification failed: {e}"))?;
    let stats = String::from_utf8_lossy(&raw);
    let levels = |key: &str| -> Vec<u8> {
        stats
            .lines()
            .filter_map(|s| s.strip_prefix(key)?.parse().ok())
            .collect()
    };
    let low = levels("lavfi.signalstats.YMIN=");
    let high = levels("lavfi.signalstats.YMAX=");
    if low.is_empty()
        || low.len() != high.len()
        || !low.iter().zip(&high).any(|(&a, &b)| a < 255 && b > 0)
    {
        return Err(format!("no visible frame with transparency: {path}"));
    }
    Ok(())
}
