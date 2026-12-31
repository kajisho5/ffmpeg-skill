//! Bounded streaming arithmetic on private WAV files: float between steps, or signed 16-bit PCM.
//! Source files are always decoded by the existing audio tool first.
use super::*;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
struct Input {
    file: BufReader<File>,
    rate: u32,
    channels: u16,
    float: bool,
    left: u64,
}
fn invalid(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}
impl Input {
    /// For the mixer, which places sound between two speakers.
    fn open(path: &str) -> io::Result<Self> {
        let all = Self::open_any(path)?;
        if all.channels > 2 {
            return Err(invalid("expected mono/stereo PCM16 or float"));
        }
        Ok(all)
    }
    fn open_any(path: &str) -> io::Result<Self> {
        let mut file = BufReader::new(File::open(path)?);
        let mut head = [0; 12];
        file.read_exact(&mut head)?;
        if !matches!(&head[..4], b"RIFF" | b"RF64") || &head[8..] != b"WAVE" {
            return Err(invalid("expected RIFF/WAVE"));
        }
        let mut channels = 0;
        let mut rate = 0;
        let mut float = false;
        let mut long = 0;
        loop {
            let mut h = [0; 8];
            file.read_exact(&mut h)?;
            let size = u32::from_le_bytes(h[4..].try_into().unwrap());
            match &h[..4] {
                // RF64 keeps the length of the sound here, and 0xffffffff in its place.
                b"ds64" if size >= 24 => {
                    let mut f = [0; 24];
                    file.read_exact(&mut f)?;
                    long = u64::from_le_bytes(f[8..16].try_into().unwrap());
                    file.seek(SeekFrom::Current(
                        i64::from(size) + i64::from(size % 2) - 24,
                    ))?;
                }
                b"fmt " if size >= 16 => {
                    let mut f = [0; 40];
                    let known = size.min(40);
                    file.read_exact(&mut f[..known as usize])?;
                    channels = u16::from_le_bytes([f[2], f[3]]);
                    rate = u32::from_le_bytes(f[4..8].try_into().unwrap());
                    // The extensible form names the same codes 24 bytes in.
                    let code = if f[..2] == [0xfe, 0xff] { f[24] } else { f[0] };
                    float = code == 3;
                    if !matches!((code, f[14]), (1, 16) | (3, 32))
                        || channels == 0
                        || !(1..=768000).contains(&rate)
                    {
                        return Err(invalid("expected PCM16 or float"));
                    }
                    file.seek(SeekFrom::Current(
                        i64::from(size) + i64::from(size % 2) - i64::from(known),
                    ))?;
                }
                b"data" if channels != 0 => {
                    let size = if size == u32::MAX { long } else { size.into() };
                    let stride = if float { 4 } else { 2 } * u64::from(channels);
                    if size == 0 || size % stride != 0 {
                        return Err(invalid("invalid PCM data length"));
                    }
                    return Ok(Self {
                        file,
                        rate,
                        channels,
                        float,
                        left: size / stride,
                    });
                }
                _ => {
                    file.seek(SeekFrom::Current(i64::from(size) + i64::from(size % 2)))?;
                }
            }
        }
    }
    /// The next `n` frames, silence after the end; full scale is 1.
    fn read(&mut self, n: usize) -> io::Result<Vec<f64>> {
        let count = self.left.min(n as u64) as usize;
        let ch = self.channels as usize;
        let wide = if self.float { 4 } else { 2 };
        let mut bytes = vec![0; wide * n * ch];
        self.file.read_exact(&mut bytes[..wide * count * ch])?;
        self.left -= count as u64;
        Ok(if self.float {
            let (samples, _) = bytes.as_chunks::<4>();
            samples
                .iter()
                .map(|s| f32::from_le_bytes(*s) as f64)
                .collect()
        } else {
            let (samples, _) = bytes.as_chunks::<2>();
            samples
                .iter()
                .map(|s| i16::from_le_bytes(*s) as f64 / 32768.)
                .collect()
        })
    }
}
/// How far the sound goes; full scale is 1.
pub(in super::super) fn peak(path: &str) -> io::Result<f64> {
    let mut r = Input::open_any(path)?;
    let mut top = 0f64;
    while r.left > 0 {
        for x in r.read(r.left.min(8192) as usize)? {
            top = top.max(x.abs());
        }
    }
    Ok(top)
}
fn writer(path: &str, rate: u32, ch: u16, len: u64) -> io::Result<BufWriter<File>> {
    let bytes = len
        .checked_mul(4 * u64::from(ch))
        .ok_or_else(|| invalid("invalid PCM length"))?;
    let long = bytes > u64::from(u32::MAX - 100);
    let short = |n: u64| if long { u32::MAX } else { n as u32 }.to_le_bytes();
    let mut out = BufWriter::new(files::own_file(path)?);
    out.write_all(if long { b"RF64" } else { b"RIFF" })?;
    out.write_all(&short(bytes + 36))?;
    out.write_all(b"WAVE")?;
    if long {
        out.write_all(b"ds64\x1c\0\0\0")?;
        for n in [bytes + 72, bytes, len] {
            out.write_all(&n.to_le_bytes())?;
        }
        out.write_all(&[0; 4])?;
    }
    out.write_all(b"fmt \x10\0\0\0\x03\0")?;
    out.write_all(&ch.to_le_bytes())?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * 4 * u32::from(ch)).to_le_bytes())?;
    out.write_all(&(4 * ch).to_le_bytes())?;
    out.write_all(b"\x20\0data")?;
    out.write_all(&short(bytes))?;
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
    let mut w = writer(out, r.rate, ch, r.left + lead)?;
    io::copy(&mut io::repeat(0).take(lead * 4 * u64::from(ch)), &mut w)?;
    while r.left > 0 {
        for sample in r.read(r.left.min(8192) as usize)? {
            for gain in &gains {
                w.write_all(&((sample * gain) as f32).to_le_bytes())?;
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
    let mut w = writer(out, rate, 1, total).map_err(|e| e.to_string())?;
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
        let n = files[0].left.min(hop.into()) as usize;
        let seconds = n as f64 / rate as f64;
        let alpha = 1. - (-seconds / (settings.window_ms / 1000.)).exp();
        let step = settings.max_gain_rate_db_per_s / 2. * seconds;
        let blocks = files
            .iter_mut()
            .map(|r| r.read(n))
            .collect::<io::Result<Vec<_>>>()
            .map_err(|e| e.to_string())?;
        for &k in &shared {
            let power = blocks[k].iter().map(|x| x * x).sum::<f64>() / n as f64 * weights[k];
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
            let v = (x * 32768.).round_ties_even();
            if !(-32768.0..=32767.).contains(&v) {
                clipped += 1;
            }
            w.write_all(&(x as f32).to_le_bytes())
                .map_err(|e| e.to_string())?;
        }
        hops += 1;
    }
    w.flush().map_err(|e| e.to_string())?;
    Ok(
        json!({"measurements":{"sample_rate":rate,"samples":total,"hops":hops,"held_ratio":held as f64/hops as f64,"clipped_samples":clipped}}),
    )
}
