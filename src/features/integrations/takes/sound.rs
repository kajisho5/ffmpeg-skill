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
    samples: usize,
    music: Option<Music>,
    effects: Vec<Cue>,
}
struct Music {
    path: String,
    repeat: bool,
    duck: Option<f64>,
    filters: String,
}
impl Bed {
    fn prepare(&self, base: &str, duration: f64) -> Result<Music, String> {
        let path = source(base, &self.file);
        regular(&path)?;
        let out = runner::ffprobe_quiet(&[
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=index,duration",
            "-of",
            "json",
            &path,
        ])
        .filter(|r| r.code == 0)
        .ok_or_else(|| format!("cannot probe music: {path}"))?;
        let info: Value = serde_json::from_str(&out.stdout).map_err(|e| e.to_string())?;
        let audio = &info["streams"][0];
        if audio["index"].as_u64().is_none() {
            return Err(format!("missing music audio: {path}"));
        }
        let db = gain(self.gain_db.unwrap_or(-14.))?;
        if self.duck_db.is_some_and(|v| !(0. ..=60.).contains(&v)) {
            return Err("duck_db outside 0..60".into());
        }
        let mut filters = format!(
            "aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo,asetpts=N/SR/TB,atrim=end_sample={},volume={db}dB",
            (duration * 48000.).round() as u64
        );
        if let Some(s) = self.fade_out {
            if s <= 0. || s > duration {
                return Err("invalid music fade_out".into());
            }
            let end = if self.repeat {
                duration
            } else {
                audio["duration"]
                    .as_str()
                    .and_then(|s| s.parse::<f64>().ok())
                    .filter(|d| d.is_finite() && *d > 0.)
                    .ok_or("music fade_out requires a measured bed duration")?
                    .min(duration)
            };
            let fade = s.min(end);
            filters.push_str(&format!(",afade=t=out:st={:.9}:d={fade:.9}", end - fade));
        }
        Ok(Music {
            path,
            repeat: self.repeat,
            duck: self.duck_db,
            filters,
        })
    }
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
        let music = self
            .music
            .as_ref()
            .map(|b| b.prepare(base, duration))
            .transpose()?;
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
        Ok(Layout {
            samples: (duration * 48000.).round() as usize,
            music,
            effects,
        })
    }
}
pub(super) struct Output {
    pub input: &'static str,
    pub attenuation_db: f64,
}
impl Layout {
    pub(super) fn report(&self) -> Value {
        json!({"music":self.music.is_some(),"sample_rate":48000,"effects":self.effects})
    }
    pub(super) fn render(&self, dir: &str, normalize: bool) -> Result<Output, String> {
        if self.music.is_none() && self.effects.is_empty() {
            return Ok(Output {
                input: "base.mov",
                attenuation_db: 0.,
            });
        }
        let mut args = vec!["-i", "base.mov"];
        // Keep sums above 0 dBFS through the final mastering pass. An
        // intermediate integer WAV here would permanently clip those peaks.
        let mut graph =
            String::from("[0:a:0]aresample=48000,aformat=sample_fmts=fltp,asetpts=N/SR/TB[main];");
        let mut inputs = String::from("[main]");
        if let Some(b) = &self.music {
            if b.repeat {
                args.extend(["-stream_loop", "-1"])
            }
            args.extend(["-i", &b.path]);
            graph.push_str(&format!("[1:a:0]{}[music];", b.filters));
            if let Some(db) = b.duck {
                graph.push_str(ffskill::tools::audio::speech_duck_split(true));
                graph.push(';');
                graph.push_str(&ffskill::tools::audio::speech_duck_graph(db).join(";"));
                graph.push(';');
                inputs = "[mainA][ducked]".into();
            } else {
                inputs.push_str("[music]");
            }
        }
        let tracks = 1 + usize::from(self.music.is_some());
        for (i, c) in self.effects.iter().enumerate() {
            args.extend(["-i", &c.file]);
            graph.push_str(&format!("[{}:a:0]aresample=48000,aformat=sample_fmts=s16:channel_layouts=stereo,atrim=start_sample={},asetpts=N/SR/TB,volume={}dB,adelay={}S:all=1[e{i}];",tracks+i,c.trim_samples,c.gain_db,c.delay_samples));
            inputs.push_str(&format!("[e{i}]"));
        }
        let measure = if normalize {
            ",astats=metadata=1:reset=0,ametadata=print:key=lavfi.astats.Overall.Peak_level:file=-"
        } else {
            ""
        };
        graph.push_str(&format!(
            "{inputs}amix=inputs={}:duration=first:normalize=0,atrim=end_sample={}{measure}[mix]",
            self.effects.len() + tracks,
            self.samples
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
        let stats = ff(dir, &args)?;
        // loudnorm rejects positive measured_I in pass two. Leave room for
        // stereo summation and K weighting before measuring the floating mix.
        let attenuation_db = if normalize {
            let peak = String::from_utf8_lossy(&stats)
                .lines()
                .rev()
                .find_map(|s| s.strip_prefix("lavfi.astats.Overall.Peak_level="))
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|p| p.is_finite() || *p == f64::NEG_INFINITY)
                .ok_or("missing mix peak")?;
            (peak + 8.).max(0.)
        } else {
            0.
        };
        Ok(Output {
            input: "mixed.mov",
            attenuation_db,
        })
    }
}
