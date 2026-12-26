//! The sound of a job: heard once for the words, then cut to the same frames as the picture and
//! brought to its loudness.

use super::level::{self, Sound};
use super::source::Source;
use ffskill::analysis::run_analysis;
use ffskill::runner::{fail, limit_for, require_tool, stream_child, timed_out};
use ffskill::state::die;
use senses::voice;
use std::io::{BufWriter, Write};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

pub const RATE: u64 = 48000;

fn ffmpeg() -> Vec<String> {
    [
        &require_tool("ffmpeg"),
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
    ]
    .map(String::from)
    .to_vec()
}

/// One channel is as loud from both speakers as a player makes it. FFmpeg's own way of making two of
/// it takes 3 dB off each.
const BOTH: &str = "pan=stereo|c0=c0|c1=c0";
/// How much louder two channels measure than the one they are made of.
const TWICE: f64 = 3.0103;

/// Samples without a gap from the first wanted one on: holes are filled, what comes before is dropped.
fn steady(at: f64, rate: u64) -> String {
    let shift = if at == 0.0 {
        String::new()
    } else {
        format!("asetpts=PTS{:+.6}/TB,", -at)
    };
    format!("{shift}aresample={rate}:async=1:first_pts=0")
}

/// The first sound track as the ear hears it: 16 kHz, one channel, starting at the file's own zero.
/// `within`: from and to in seconds, and it starts there.
pub fn for_the_ear(src: &Source, within: Option<(f64, f64)>) -> Vec<f32> {
    let mut cmd = ffmpeg();
    let mut at = 0.0;
    if let Some((from, to)) = within {
        let open = src.open_at(from);
        cmd.extend(open.options);
        cmd.extend(["-t".into(), format!("{:.3}", to - from + open.early)]);
        at = open.at;
    }
    let steady = steady(at, 16000);
    cmd.extend(
        [
            "-i", &src.path, "-map", "0:a:0", "-af", &steady, "-ac", "1", "-f", "f32le", "-",
        ]
        .map(String::from),
    );
    let out = run_analysis(cmd, true, false);
    out.raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect()
}

/// A sound as [`for_the_ear`] reads it, and where somebody speaks in it.
pub struct Ear {
    pub pcm: Arc<Vec<f32>>,
    pub chances: Vec<f32>,
}

/// All of one sound, for several who want the same: whoever needs it first takes it out of the file, and the others
/// wait for that. An hour of it is 230 MB, so it is kept for one file, until [`forget`].
struct Shared {
    path: String,
    pcm: Arc<OnceLock<Arc<Vec<f32>>>>,
    /// Where somebody speaks in it, for the next who asks.
    chances: Option<Vec<f32>>,
}
static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
/// Of a longer sound than this, in seconds, that much is not kept through work of another kind.
pub const SHARE: f64 = 1800.0;

fn shared() -> MutexGuard<'static, Option<Shared>> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

/// From now on all of this sound is taken out of its file once.
pub fn share(src: &Source) {
    *shared() = Some(Shared {
        path: src.path.clone(),
        pcm: Arc::default(),
        chances: None,
    });
}

/// All of a sound, or a stretch of it.
pub fn pcm(src: &Source, within: Option<(f64, f64)>) -> Arc<Vec<f32>> {
    let slot = match within {
        None => shared()
            .as_ref()
            .filter(|s| s.path == src.path)
            .map(|s| s.pcm.clone()),
        Some(_) => None,
    };
    let take = || Arc::new(for_the_ear(src, within));
    slot.map_or_else(take, |s| s.get_or_init(take).clone())
}

pub fn ear(src: &Source, within: Option<(f64, f64)>) -> Ear {
    let pcm = pcm(src, within);
    let known = match &mut *shared() {
        Some(s) if within.is_none() && s.path == src.path => s.chances.take(),
        _ => None,
    };
    let chances = known.unwrap_or_else(|| voice::chances(&pcm));
    Ear { pcm, chances }
}

/// Where somebody speaks in the sound that is shared, for whoever asks next.
pub fn known(chances: Vec<f32>) {
    if let Some(s) = &mut *shared() {
        s.chances = Some(chances);
    }
}

/// Nobody wants it any more.
pub fn forget() {
    *shared() = None;
}

/// Write a sound as a WAV file of 32-bit floats. `mono`: of one channel, both being the same.
pub fn wav(sound: &[[f32; 2]], path: &str, mono: bool) {
    let write = || -> std::io::Result<()> {
        let mut out = BufWriter::new(ffskill::files::own_file(path)?);
        let channels = if mono { 1u8 } else { 2 };
        let each = channels * 4;
        let bytes = (sound.len() * each as usize).min(u32::MAX as usize - 44) as u32;
        let mut head = b"RIFF".to_vec();
        head.extend((bytes + 36).to_le_bytes());
        head.extend(b"WAVEfmt ");
        head.extend(16u32.to_le_bytes());
        head.extend([3, 0, channels, 0]);
        head.extend((RATE as u32).to_le_bytes());
        head.extend((RATE as u32 * each as u32).to_le_bytes());
        head.extend([each, 0, 32, 0]);
        head.extend(b"data");
        head.extend(bytes.to_le_bytes());
        out.write_all(&head)?;
        for f in sound {
            for side in &f[..channels as usize] {
                out.write_all(&side.to_le_bytes())?;
            }
        }
        out.flush()
    };
    write().unwrap_or_else(|e| die(format!("could not write the cut sound: {e}")));
}

fn pairs(raw: &[u8]) -> impl Iterator<Item = [f32; 2]> {
    raw.as_chunks::<8>().0.iter().map(|b| {
        let side = |i: usize| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        [side(0), side(4)]
    })
}

/// The kept pieces of the sound one after the other. `pieces`: the first and last-plus-one sample
/// (at [`RATE`]) of each, in the order they are to be heard in. Every join fades over 5 ms, so none of them
/// clicks.
pub fn cut(src: &Source, pieces: &[(u64, u64)]) -> Sound {
    // what goes back in the source is read by itself
    let mut out = vec![];
    for forward in pieces.chunk_by(|a, b| a.1 <= b.0) {
        out.extend(cut_forward(src, forward));
    }
    out
}

fn cut_forward(src: &Source, pieces: &[(u64, u64)]) -> Sound {
    const FADE: u64 = RATE / 200;
    let (Some(first), Some(last)) = (pieces.first(), pieces.last()) else {
        return vec![];
    };
    let wanted: u64 = pieces.iter().map(|p| p.1 - p.0).sum();
    // the reading starts a little before the first piece
    let start = first.0.saturating_sub(RATE) as f64 / RATE as f64;
    let from = (start * RATE as f64).round() as u64;
    let mut cmd = ffmpeg();
    let open = src.open_at(start);
    cmd.extend(open.options);
    let long = (last.1 - from) as f64 / RATE as f64 + 1.0 + open.early;
    let mut steady = steady(open.at, RATE);
    if src.channels() == 1 {
        steady = format!("{steady},{BOTH}");
    }
    cmd.extend(["-t".into(), format!("{long:.6}")]);
    cmd.extend(
        [
            "-i", &src.path, "-map", "0:a:0", "-af", &steady, "-ac", "2", "-f", "f32le", "-",
        ]
        .map(String::from),
    );
    let limit = limit_for(&cmd);
    let mut out: Sound = Vec::with_capacity(wanted as usize);
    let mut at = from;
    let mut i = 0;
    let ran = stream_child(&cmd, 8 * 4800, limit, |block| {
        for f in pairs(&block) {
            while i < pieces.len() && at >= pieces[i].1 {
                i += 1;
            }
            let Some((a, b)) = pieces.get(i) else {
                return false;
            };
            if at >= *a {
                let rise = if *a == 0 {
                    1.0
                } else {
                    (at - a + 1) as f32 / FADE as f32
                };
                let k = rise.min((b - at) as f32 / FADE as f32).min(1.0);
                out.push([f[0] * k, f[1] * k]);
            }
            at += 1;
        }
        true
    });
    let Some(ran) = ran else {
        timed_out(&cmd, limit.unwrap_or(0.0));
    };
    // what could not be read is not silent
    if ran.code != 0 {
        fail(&cmd, ran.code, &ran.stderr, None);
    }
    // a sound track shorter than the picture ends in silence
    out.resize(wanted as usize, [0.0, 0.0]);
    out
}

/// A file as it sounds, through `filters` if any: two channels, 48 kHz. `mono`: it has one.
pub fn played(path: &str, filters: Option<&str>, mono: bool) -> Sound {
    let mut cmd = ffmpeg();
    cmd.extend(["-i", path, "-map", "0:a:0"].map(String::from));
    let all: Vec<&str> = filters.into_iter().chain(mono.then_some(BOTH)).collect();
    if !all.is_empty() {
        cmd.extend(["-af".into(), all.join(",")]);
    }
    cmd.extend(["-ar", "48000", "-ac", "2", "-f", "f32le", "-"].map(String::from));
    pairs(&run_analysis(cmd, true, false).raw).collect()
}

/// [`level::loudness`] of what is delivered in one channel or in two.
pub fn loudness(sound: &Sound, mono: bool) -> Option<f64> {
    Some(level::loudness(sound)? - if mono { TWICE } else { 0.0 })
}

/// What the delivered track measures.
#[derive(Clone, Copy, Debug)]
pub struct Level {
    pub lufs: f64,
    pub peak: f64,
}

/// Write `sound` as the AAC track that will be delivered, at `lufs` with no peak over `peak` dBTP.
/// Encoding moves peaks, by up to 2 dB on speech, so what is measured, and corrected when it has to
/// be, is the encoded track itself; the clip then holds that track as it is. Also returns the track
/// as it sounds, decoded again. None where there is nothing loud enough to measure. `mono`: in one
/// channel.
pub fn deliver(
    sound: &Sound,
    lufs: f64,
    peak: f64,
    work: &str,
    out: &str,
    mono: bool,
) -> (Option<Level>, Sound) {
    let raw = format!("{work}/cut.wav");
    let bits = if mono { "128k" } else { "192k" };
    let encode = |s: &Sound| -> Sound {
        wav(s, &raw, mono);
        let mut cmd = ffmpeg();
        cmd.extend(["-y", "-i", &raw, "-c:a", "aac", "-b:a", bits, out].map(String::from));
        run_analysis(cmd, true, false);
        played(out, None, mono)
    };
    let Some(before) = loudness(sound, mono) else {
        let as_it_is = encode(sound);
        return (None, as_it_is);
    };
    let mut ceiling = peak - 1.0;
    let mut gain = lufs - before;
    for turn in 0.. {
        // a limiter takes a little loudness away; past 12 dB more it only flattens the voice
        let mut ready = level::limited(sound, gain, ceiling);
        for _ in 0..4 {
            let off = loudness(&ready, mono).map_or(0.0, |l| lufs - l);
            if off.abs() < 0.1 || gain + off > lufs - before + 12.0 {
                break;
            }
            gain += off;
            ready = level::limited(sound, gain, ceiling);
        }
        let heard = encode(&ready);
        let got = Level {
            lufs: loudness(&heard, mono).unwrap_or(-70.0),
            peak: level::true_peak(&heard),
        };
        if got.peak <= peak || turn == 3 {
            return (Some(got), heard);
        }
        ceiling -= got.peak - peak + 0.2;
    }
    unreachable!("the fourth turn returns")
}

/// `sound` for the voice detector: 16 kHz, one channel.
pub fn thinned(sound: &Sound) -> Vec<f32> {
    // three samples become one behind a short low-pass, enough to hear who speaks
    const TAPS: [f32; 9] = [0.02, 0.06, 0.12, 0.18, 0.24, 0.18, 0.12, 0.06, 0.02];
    let n = sound.len();
    (0..n / 3)
        .map(|i| {
            let at = |k: usize| {
                let j = (3 * i + k).saturating_sub(4).min(n - 1);
                (sound[j][0] + sound[j][1]) / 2.0
            };
            TAPS.iter().enumerate().map(|(k, w)| at(k) * w).sum()
        })
        .collect()
}
