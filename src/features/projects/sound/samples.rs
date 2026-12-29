//! Bounded streaming arithmetic on private, conformed signed 16-bit PCM.
//! Source files are always decoded by the existing audio tool first.
use super::*;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
struct Input {
    file: BufReader<File>,
    rate: u32,
    channels: u16,
    left: u32,
}
fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}
impl Input {
    fn open(path: &str) -> io::Result<Self> {
        let mut file = BufReader::new(File::open(path)?);
        let mut head = [0; 12];
        file.read_exact(&mut head)?;
        if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
            return Err(invalid("expected RIFF/WAVE"));
        }
        let mut channels = 0;
        let mut rate = 0;
        loop {
            let mut h = [0; 8];
            file.read_exact(&mut h)?;
            let size = u32::from_le_bytes(h[4..].try_into().unwrap());
            match &h[..4] {
                b"fmt " if size >= 16 => {
                    let mut f = [0; 16];
                    file.read_exact(&mut f)?;
                    channels = u16::from_le_bytes([f[2], f[3]]);
                    rate = u32::from_le_bytes(f[4..8].try_into().unwrap());
                    if f[..2] != [1, 0]
                        || f[14..] != [16, 0]
                        || !(1..=2).contains(&channels)
                        || !(1..=768000).contains(&rate)
                    {
                        return Err(invalid("expected mono/stereo PCM16"));
                    }
                    file.seek(SeekFrom::Current(
                        i64::from(size) + i64::from(size % 2) - 16,
                    ))?;
                }
                b"data" if channels != 0 => {
                    let stride = 2 * u32::from(channels);
                    if size == 0 || size % stride != 0 {
                        return Err(invalid("invalid PCM data length"));
                    }
                    return Ok(Self {
                        file,
                        rate,
                        channels,
                        left: size / stride,
                    });
                }
                _ => {
                    file.seek(SeekFrom::Current(i64::from(size) + i64::from(size % 2)))?;
                }
            }
        }
    }
    fn read(&mut self, n: usize) -> io::Result<Vec<f64>> {
        let count = n.min(self.left as usize);
        let mut bytes = vec![0; 2 * n * self.channels as usize];
        self.file
            .read_exact(&mut bytes[..2 * count * self.channels as usize])?;
        self.left -= count as u32;
        Ok(bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|s| i16::from_le_bytes([s[0], s[1]]) as f64)
            .collect())
    }
}
fn writer(path: &str, rate: u32, ch: u16, len: u64) -> io::Result<BufWriter<File>> {
    let bytes = len
        .checked_mul(2 * u64::from(ch))
        .filter(|s| *s <= u64::from(u32::MAX - 36))
        .ok_or_else(|| invalid("PCM length outside RIFF range"))? as u32;
    let mut out = BufWriter::new(files::own_file(path)?);
    out.write_all(b"RIFF")?;
    out.write_all(&(bytes + 36).to_le_bytes())?;
    out.write_all(b"WAVEfmt \x10\0\0\0\x01\0")?;
    out.write_all(&ch.to_le_bytes())?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * 2 * u32::from(ch)).to_le_bytes())?;
    out.write_all(&(2 * ch).to_le_bytes())?;
    out.write_all(b"\x10\0data")?;
    out.write_all(&bytes.to_le_bytes())?;
    Ok(out)
}
pub(super) fn place(src: &str, out: &str, start: f64, pan: Option<f64>) -> io::Result<()> {
    let mut r = Input::open(src)?;
    let lead = (start * r.rate as f64).round_ties_even() as u64;
    let gains = match pan {
        Some(x) if r.channels == 1 => {
            let a = (x + 1.) * std::f64::consts::FRAC_PI_4;
            vec![a.cos(), a.sin()]
        }
        Some(_) => return Err(invalid("only mono sources can be panned")),
        None => vec![1.],
    };
    let ch = r.channels * gains.len() as u16;
    let mut w = writer(out, r.rate, ch, u64::from(r.left) + lead)?;
    io::copy(&mut io::repeat(0).take(lead * 2 * u64::from(ch)), &mut w)?;
    while r.left > 0 {
        for sample in r.read(r.left.min(8192) as usize)? {
            for gain in &gains {
                w.write_all(&((sample * gain).round_ties_even() as i16).to_le_bytes())?;
            }
        }
    }
    w.flush()
}
#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Channel {
    gain_db: f64,
    weight_db: f64,
    pinned: bool,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    window_ms: f64,
    max_gain_rate_db_per_s: f64,
    channels: Option<Vec<Channel>>,
    hold_below_dbfs: Option<f64>,
}
fn db(x: f64) -> f64 {
    10. * x.max(1e-12).log10()
}
pub(super) fn automix(paths: &[String], out: &str, p: &Value) -> Answer {
    let settings = Settings::deserialize(p).map_err(|e| e.to_string())?;
    let count = paths.len();
    let channels = settings
        .channels
        .unwrap_or_else(|| (0..count).map(|_| Channel::default()).collect());
    if channels.len() != count
        || channels.iter().all(|c| c.pinned)
        || channels
            .iter()
            .any(|c| c.gain_db.abs() > 60. || c.weight_db.abs() > 30.)
        || !(1.0..=1000.).contains(&settings.window_ms)
        || !(10.0..=10000.).contains(&settings.max_gain_rate_db_per_s)
        || settings
            .hold_below_dbfs
            .is_some_and(|h| !(-100.0..=0.).contains(&h))
    {
        return Err("invalid AUTOMIX settings".into());
    }
    let mut files = paths
        .iter()
        .map(|s| Input::open(s))
        .collect::<io::Result<Vec<_>>>()
        .map_err(|e| e.to_string())?;
    let rate = files[0].rate;
    if files.iter().any(|r| r.channels != 1 || r.rate != rate) {
        return Err("AUTOMIX needs matching sample rates and mono PCM".into());
    }
    let total = files[0].left;
    let hop = ((rate as f64 * 0.005).round_ties_even() as u32).max(1);
    let mut w = writer(out, rate, 1, total.into()).map_err(|e| e.to_string())?;
    let shared: Vec<_> = (0..count).filter(|&i| !channels[i].pinned).collect();
    let weights: Vec<_> = channels
        .iter()
        .map(|c| 10f64.powf(c.weight_db / 10.))
        .collect();
    let trims: Vec<_> = channels
        .iter()
        .map(|c| 10f64.powf(c.gain_db / 20.))
        .collect();
    let (mut history, mut levels, mut previous) =
        (vec![0.; count], vec![0.; count], vec![0.; count]);
    let (mut held, mut clipped, mut hops) = (0u64, 0u64, 0u64);
    while files[0].left > 0 {
        let n = hop.min(files[0].left) as usize;
        let seconds = n as f64 / rate as f64;
        let alpha = 1. - (-seconds / (settings.window_ms / 1000.)).exp();
        let step = settings.max_gain_rate_db_per_s / 2. * seconds;
        let blocks = files
            .iter_mut()
            .map(|r| r.read(n))
            .collect::<io::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        for &k in &shared {
            let power = blocks[k].iter().map(|x| x * x).sum::<f64>() / (n as f64 * 32768. * 32768.)
                * weights[k];
            history[k] = if hops == 0 {
                power
            } else {
                history[k] + alpha * (power - history[k])
            };
        }
        if hops > 0
            && settings
                .hold_below_dbfs
                .is_some_and(|floor| shared.iter().all(|&k| db(history[k] / weights[k]) < floor))
        {
            held += 1;
        } else {
            for &k in &shared {
                let desired = db(history[k]);
                levels[k] = if hops == 0 {
                    desired
                } else {
                    desired.clamp(levels[k] - step, levels[k] + step)
                };
            }
        }
        let top = shared
            .iter()
            .map(|&k| levels[k])
            .fold(f64::NEG_INFINITY, f64::max);
        let sum = top
            + 10.
                * shared
                    .iter()
                    .map(|&k| 10f64.powf((levels[k] - top) / 10.))
                    .sum::<f64>()
                    .log10();
        let mut mix = vec![0.; n];
        for k in 0..count {
            let gain = if channels[k].pinned {
                trims[k]
            } else {
                10f64.powf((levels[k] - sum) / 20.) * trims[k]
            };
            let mut current = if hops == 0 { gain } else { previous[k] };
            let ratio = (gain / current).powf(1. / n as f64);
            for (value, sample) in mix.iter_mut().zip(&blocks[k]) {
                current *= ratio;
                *value += sample * current;
            }
            previous[k] = gain;
        }
        for x in mix {
            let v = x.round_ties_even();
            if !(-32768.0..=32767.).contains(&v) {
                clipped += 1;
            }
            w.write_all(&(v as i16).to_le_bytes())
                .map_err(|e| e.to_string())?;
        }
        hops += 1;
    }
    w.flush().map_err(|e| e.to_string())?;
    Ok(
        json!({"measurements":{"sample_rate":rate,"samples":total,"hops":hops,"held_ratio":held as f64/hops as f64,"clipped_samples":clipped}}),
    )
}
