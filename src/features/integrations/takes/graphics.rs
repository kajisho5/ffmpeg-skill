//! Render a template onto a transparent plate at the delivery size and rate.
//! Reuse the graphics tool's animation, font handling and alpha verification.
use super::*;

#[derive(Deserialize, Serialize)]
#[serde(tag = "template", rename_all = "kebab-case", deny_unknown_fields)]
pub(super) enum Graphic {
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
        let mut args = vec![];
        for (key, value) in serde_json::to_value(self).unwrap().as_object().unwrap() {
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
        match (&self.file, &self.graphic) {
            (Some(path), None) => regular(&source(base, path)),
            (None, Some(g)) if !self.still => {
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
    ) -> Result<String, String> {
        if let Some(path) = &self.file {
            return Ok(source(base, path));
        }
        let graphic = self.graphic.as_ref().ok_or("missing graphic")?;
        let blank = join(dir, "blank.mov");
        let src = format!(
            "color=black@0:s={}x{}:r={rate}:d={},format=argb",
            size.0, size.1, self.duration
        );
        ff(dir, &["-f", "lavfi", "-i", &src, "-c:v", "qtrle", &blank])?;
        let asset = join(dir, &format!("graphic-{i}.mov"));
        let mut args = vec![
            blank.clone(),
            "--keep-alpha".into(),
            "--alpha-codec=qtrle".into(),
            "-o".into(),
            asset.clone(),
        ];
        args.extend(graphic.options()?);
        tool("graphics", &args)?;
        fs::remove_file(blank).map_err(|e| e.to_string())?;
        Ok(asset)
    }
}
