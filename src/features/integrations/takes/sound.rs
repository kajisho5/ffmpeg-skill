//! Place the audible attack, not the start of a sound file, on the output clock.
use super::*;
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Mix {
    music: Option<Bed>,
    #[serde(default)]
    effects: Vec<Effect>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Bed {
    file: String,
    gain_db: Option<f64>,
    duck_db: Option<f64>,
    fade_out: Option<f64>,
    #[serde(default, rename = "loop")]
    repeat: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Effect {
    file: String,
    at: Option<f64>,
    land_on_word: Option<usize>,
    gain_db: Option<f64>,
}
#[derive(Serialize)]
struct Cue {
    file: String,
    at: f64,
    gain_db: f64,
    attack_samples: usize,
    trim_samples: usize,
    delay_samples: usize,
}
pub(super) struct Layout {
    music: Option<Vec<String>>,
    effects: Vec<Cue>,
}
fn gain(value: f64) -> Result<f64, String> {
    if !(-96. ..=24.).contains(&value) {
        return Err("gain_db outside -96..24".into());
    }
    Ok(value)
}
fn attack(base: &str, file: &str) -> Result<usize, String> {
    let pcm = ff(
        base,
        &[
            "-i", file, "-map", "0:a:0", "-vn", "-t", "30.01", "-ar", "48000", "-ac", "2", "-f",
            "s16le", "-",
        ],
    )?;
    let frames = pcm.as_chunks::<4>().0;
    if frames.len() > 30 * 48000 {
        return Err(format!("effect longer than 30 seconds: {file}"));
    }
    let mut peaks = frames.iter().map(|b| {
        i16::from_le_bytes([b[0], b[1]])
            .unsigned_abs()
            .max(i16::from_le_bytes([b[2], b[3]]).unsigned_abs())
    });
    let threshold = f64::from(peaks.clone().max().unwrap_or(0)) * 10_f64.powf(-30. / 20.);
    peaks
        .position(|p| f64::from(p) > threshold)
        .ok_or_else(|| format!("silent effect: {file}"))
}
impl Mix {
    pub(super) fn layout(
        &self,
        base: &str,
        words: &[Word],
        duration: f64,
    ) -> Result<Layout, String> {
        if self.effects.len() > 16 {
            return Err("maximum 16 effects per edit".into());
        }
        let mut music = None;
        if let Some(b) = &self.music {
            let path = source(base, &b.file);
            regular(&path)?;
            let mut args = vec![
                "--music".into(),
                path,
                format!("--music-volume={}", gain(b.gain_db.unwrap_or(-14.))?),
            ];
            if let Some(db) = b.duck_db {
                if !(0. ..=60.).contains(&db) {
                    return Err("duck_db outside 0..60".into());
                }
                args.extend(["--duck".into(), format!("--duck-amount={db}")]);
            }
            if let Some(s) = b.fade_out {
                if s <= 0. || s > duration {
                    return Err("invalid music fade_out".into());
                }
                args.push(format!("--music-fade-out={s}"));
            }
            if b.repeat {
                args.push("--music-loop".into())
            }
            music = Some(args);
        }
        let mut effects = vec![];
        for e in &self.effects {
            let at = moment(words, e.at, e.land_on_word)?;
            let target = (at * 48000.).round() as usize;
            if !(0. ..duration).contains(&at) || target >= (duration * 48000.).round() as usize {
                return Err("effect outside output".into());
            }
            let file = source(base, &e.file);
            regular(&file)?;
            let attack_samples = attack(base, &file)?;
            effects.push(Cue {
                file,
                at,
                gain_db: gain(e.gain_db.unwrap_or(0.))?,
                attack_samples,
                trim_samples: attack_samples.saturating_sub(target),
                delay_samples: target.saturating_sub(attack_samples),
            });
        }
        Ok(Layout { music, effects })
    }
}
impl Layout {
    pub(super) fn report(&self) -> Value {
        json!({"music":self.music.is_some(),"sample_rate":48000,"effects":self.effects})
    }
    pub(super) fn render(&self, dir: &str) -> Result<&'static str, String> {
        if self.music.is_none() && self.effects.is_empty() {
            return Ok("base.mov");
        }
        let mut args = vec!["-i", "base.mov"];
        let voice = if let Some(options) = &self.music {
            let mut a = vec![join(dir, "base.mov")];
            a.extend(options.iter().cloned());
            a.extend(["-o".into(), join(dir, "bed.wav")]);
            tool("audio", &a)?;
            args.extend(["-i", "bed.wav"]);
            1
        } else {
            0
        };
        let mut graph = format!("[{voice}:a:0]aresample=48000,asetpts=N/SR/TB[main];");
        let mut inputs = "[main]".to_owned();
        for (i, c) in self.effects.iter().enumerate() {
            args.extend(["-i", &c.file]);
            graph.push_str(&format!("[{}:a:0]aresample=48000,aformat=sample_fmts=s16:channel_layouts=stereo,atrim=start_sample={},asetpts=N/SR/TB,volume={}dB,adelay={}S:all=1[e{i}];",voice+i+1,c.trim_samples,c.gain_db,c.delay_samples));
            inputs.push_str(&format!("[e{i}]"));
        }
        graph.push_str(&format!(
            "{inputs}amix=inputs={}:duration=first:normalize=0[mix]",
            self.effects.len() + 1
        ));
        args.extend([
            "-filter_complex",
            &graph,
            "-map",
            "0:v:0",
            "-c:v",
            "copy",
            "-map",
            "[mix]",
            "-c:a",
            "pcm_f32le",
            "mixed.mov",
        ]);
        ff(dir, &args)?;
        Ok("mixed.mov")
    }
}
