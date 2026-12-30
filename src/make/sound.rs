//! The sound of a job: heard once for the words, then cut to the same frames as the picture and
//! brought to its loudness.

use super::level::{self, Limiter, Loudness, Sound, TruePeak};
use super::source::Source;
use ffskill::analysis::run_analysis;
use ffskill::runner::{fail, limit_for, require_tool, stream_child, timed_out};
use ffskill::state::die;
use senses::voice;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

pub const RATE: u64 = 48000;
const BLOCK: usize = 4800;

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

fn wav_header(frames: u64, mono: bool) -> [u8; 44] {
    let channels = if mono { 1u8 } else { 2 };
    let each = channels * 4;
    let bytes = frames.saturating_mul(each as u64).min(u32::MAX as u64 - 44) as u32;
    let mut head = [0u8; 44];
    head[0..4].copy_from_slice(b"RIFF");
    head[4..8].copy_from_slice(&(bytes + 36).to_le_bytes());
    head[8..16].copy_from_slice(b"WAVEfmt ");
    head[16..20].copy_from_slice(&16u32.to_le_bytes());
    head[20..24].copy_from_slice(&[3, 0, channels, 0]);
    head[24..28].copy_from_slice(&(RATE as u32).to_le_bytes());
    head[28..32].copy_from_slice(&(RATE as u32 * each as u32).to_le_bytes());
    head[32..36].copy_from_slice(&[each, 0, 32, 0]);
    head[36..40].copy_from_slice(b"data");
    head[40..44].copy_from_slice(&bytes.to_le_bytes());
    head
}

/// Write a sound as a WAV file of 32-bit floats. `mono`: of one channel, both being the same.
pub fn wav(sound: &[[f32; 2]], path: &str, mono: bool) {
    wav_stream(path, mono, |emit| emit(sound));
}

/// Stream a sound directly to a WAV file of 32-bit floats without holding all samples in memory.
pub fn wav_stream(path: &str, mono: bool, produce: impl FnOnce(&mut dyn FnMut(&[[f32; 2]]))) {
    let write = || -> std::io::Result<()> {
        let mut out = BufWriter::new(ffskill::files::own_file(path)?);
        let channels = if mono { 1usize } else { 2 };
        out.write_all(&wav_header(0, mono))?;
        let mut frames = 0u64;
        let mut err: Option<std::io::Error> = None;
        produce(&mut |block| {
            if err.is_some() {
                return;
            }
            for f in block {
                for side in &f[..channels] {
                    if let Err(e) = out.write_all(&side.to_le_bytes()) {
                        err = Some(e);
                        return;
                    }
                }
            }
            frames += block.len() as u64;
        });
        if let Some(e) = err {
            return Err(e);
        }
        out.flush()?;
        let mut file = out.into_inner().map_err(|e| e.into_error())?;
        file.seek(SeekFrom::Start(0))?;
        file.write_all(&wav_header(frames, mono))?;
        file.flush()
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
    let wanted: usize = pieces.iter().map(|p| (p.1 - p.0) as usize).sum();
    let mut out = Sound::with_capacity(wanted);
    cut_stream(src, pieces, |block| out.extend_from_slice(block));
    out
}

/// Stream the kept pieces of `src` in fixed-size blocks without allocating the whole sound.
pub fn cut_stream(src: &Source, pieces: &[(u64, u64)], mut emit: impl FnMut(&[[f32; 2]])) {
    // what goes back in the source is read by itself
    for forward in pieces.chunk_by(|a, b| a.1 <= b.0) {
        cut_forward_stream(src, forward, &mut emit);
    }
}

fn cut_forward_stream(src: &Source, pieces: &[(u64, u64)], emit: &mut dyn FnMut(&[[f32; 2]])) {
    const FADE: u64 = RATE / 200;
    let (Some(first), Some(last)) = (pieces.first(), pieces.last()) else {
        return;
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
    let mut buf: Vec<[f32; 2]> = Vec::with_capacity(BLOCK);
    let mut written = 0u64;
    let mut at = from;
    let mut i = 0;
    let ran = stream_child(&cmd, 8 * BLOCK, limit, |block| {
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
                buf.push([f[0] * k, f[1] * k]);
                written += 1;
                if buf.len() >= BLOCK {
                    emit(&buf);
                    buf.clear();
                }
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
    if !buf.is_empty() {
        emit(&buf);
        buf.clear();
    }
    // a sound track shorter than the picture ends in silence
    if written < wanted {
        let mut left = (wanted - written) as usize;
        let zeros = [[0.0f32; 2]; BLOCK];
        while left > 0 {
            let take = left.min(BLOCK);
            emit(&zeros[..take]);
            left -= take;
        }
    }
}

/// Read raw f32le stereo frames from `reader` until EOF, calling `emit` in blocks without dropping
/// trailing samples.
fn read_f32le_stereo(
    mut reader: impl Read,
    mut emit: impl FnMut(&[[f32; 2]]),
) -> std::io::Result<()> {
    let mut raw = vec![0u8; 8 * BLOCK];
    let mut carry = [0u8; 8];
    let mut carry_len = 0usize;
    let mut frames: Vec<[f32; 2]> = Vec::with_capacity(BLOCK + 1);
    loop {
        let n = reader.read(&mut raw)?;
        if n == 0 {
            break;
        }
        let mut slice = &raw[..n];
        frames.clear();
        if carry_len > 0 {
            let need = 8 - carry_len;
            if slice.len() < need {
                carry[carry_len..carry_len + slice.len()].copy_from_slice(slice);
                carry_len += slice.len();
                continue;
            }
            carry[carry_len..8].copy_from_slice(&slice[..need]);
            frames.push([
                f32::from_le_bytes([carry[0], carry[1], carry[2], carry[3]]),
                f32::from_le_bytes([carry[4], carry[5], carry[6], carry[7]]),
            ]);
            slice = &slice[need..];
            carry_len = 0;
        }
        let (chunks, rem) = slice.as_chunks::<8>();
        for b in chunks {
            frames.push([
                f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                f32::from_le_bytes([b[4], b[5], b[6], b[7]]),
            ]);
        }
        if !rem.is_empty() {
            carry[..rem.len()].copy_from_slice(rem);
            carry_len = rem.len();
        }
        if !frames.is_empty() {
            emit(&frames);
        }
    }
    Ok(())
}

/// Stream a file as it sounds, through `filters` if any: two channels, 48 kHz. `mono`: it has one.
pub fn played_stream(path: &str, filters: Option<&str>, mono: bool, emit: impl FnMut(&[[f32; 2]])) {
    let mut cmd = ffmpeg();
    cmd.extend(["-i", path, "-map", "0:a:0"].map(String::from));
    let all: Vec<&str> = filters.into_iter().chain(mono.then_some(BOTH)).collect();
    if !all.is_empty() {
        cmd.extend(["-af".into(), all.join(",")]);
    }
    cmd.extend(["-ar", "48000", "-ac", "2", "-f", "f32le", "-"].map(String::from));
    let mut child = Command::new(&cmd[0])
        .args(&cmd[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| die(format!("could not run ffmpeg: {e}")));
    let mut err_pipe = child.stderr.take().unwrap();
    let err_h = std::thread::spawn(move || {
        let mut s = Vec::new();
        let _ = err_pipe.read_to_end(&mut s);
        s
    });
    let stdout = child.stdout.take().unwrap();
    let read_res = read_f32le_stereo(stdout, emit);
    let status = child
        .wait()
        .unwrap_or_else(|e| die(format!("could not wait for ffmpeg: {e}")));
    let stderr = String::from_utf8_lossy(&err_h.join().unwrap_or_default()).into_owned();
    let code = status.code().unwrap_or(-1);
    if code != 0 {
        fail(&cmd, i64::from(code), &stderr, None);
    }
    if let Err(e) = read_res {
        die(format!("could not read sound from ffmpeg: {e}"));
    }
}

/// Measure integrated loudness (LUFS) and true peak (dBTP) of a file in a single streaming pass.
pub fn measure_file(path: &str, mono: bool) -> (Option<f64>, f64) {
    let mut loud = Loudness::new();
    let mut peak = TruePeak::new();
    played_stream(path, None, mono, |block| {
        loud.push(block);
        peak.push(block);
    });
    let lufs = loud.finish().map(|l| l - if mono { TWICE } else { 0.0 });
    (lufs, peak.finish())
}

/// Stream 48 kHz stereo samples through an FFmpeg audio filter graph (`atempo`, etc.) in O(1) memory.
pub fn pipe_filter_stream<P, E>(filters: &str, produce: P, mut emit: E)
where
    P: FnOnce(&mut dyn FnMut(&[[f32; 2]])) + Send,
    E: FnMut(&[[f32; 2]]),
{
    let mut cmd = ffmpeg();
    cmd.extend(
        [
            "-f", "f32le", "-ar", "48000", "-ac", "2", "-i", "pipe:0", "-af", filters, "-ar",
            "48000", "-ac", "2", "-f", "f32le", "pipe:1",
        ]
        .map(String::from),
    );
    let mut child = Command::new(&cmd[0])
        .args(&cmd[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| die(format!("could not run ffmpeg: {e}")));
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut err_pipe = child.stderr.take().unwrap();
    let (write_res, read_res, stderr) = std::thread::scope(|s| {
        let err_h = s.spawn(move || {
            let mut buf = Vec::new();
            let _ = err_pipe.read_to_end(&mut buf);
            buf
        });
        let writer = s.spawn(move || -> std::io::Result<()> {
            let mut w = BufWriter::new(stdin);
            let mut err: Option<std::io::Error> = None;
            produce(&mut |block| {
                if err.is_some() {
                    return;
                }
                for f in block {
                    if let Err(e) = w
                        .write_all(&f[0].to_le_bytes())
                        .and_then(|()| w.write_all(&f[1].to_le_bytes()))
                    {
                        err = Some(e);
                        return;
                    }
                }
            });
            if let Some(e) = err {
                return Err(e);
            }
            w.flush()
        });
        let read_res = read_f32le_stereo(stdout, &mut emit);
        let write_res = writer
            .join()
            .unwrap_or_else(|_| Err(std::io::Error::other("filter writer panicked")));
        let stderr = String::from_utf8_lossy(&err_h.join().unwrap_or_default()).into_owned();
        (write_res, read_res, stderr)
    });
    let status = child
        .wait()
        .unwrap_or_else(|e| die(format!("could not wait for ffmpeg: {e}")));
    let code = status.code().unwrap_or(-1);
    if code != 0 {
        fail(&cmd, i64::from(code), &stderr, None);
    }
    if let Err(e) = write_res
        && e.kind() != std::io::ErrorKind::BrokenPipe
    {
        die(format!("could not write sound to ffmpeg: {e}"));
    }
    if let Err(e) = read_res {
        die(format!("could not read filtered sound from ffmpeg: {e}"));
    }
}

/// Pipe 48 kHz samples directly into FFmpeg to encode an AAC track without writing an intermediate WAV.
pub fn encode_aac_stream(out: &str, mono: bool, produce: impl FnOnce(&mut dyn FnMut(&[[f32; 2]]))) {
    let channels = if mono { "1" } else { "2" };
    let bits = if mono { "128k" } else { "192k" };
    let mut cmd = ffmpeg();
    cmd.extend(
        [
            "-y", "-f", "f32le", "-ar", "48000", "-ac", channels, "-i", "pipe:0", "-c:a", "aac",
            "-b:a", bits, out,
        ]
        .map(String::from),
    );
    let mut child = Command::new(&cmd[0])
        .args(&cmd[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| die(format!("could not run ffmpeg: {e}")));
    let mut err_pipe = child.stderr.take().unwrap();
    let err_h = std::thread::spawn(move || {
        let mut s = Vec::new();
        let _ = err_pipe.read_to_end(&mut s);
        s
    });
    let write_res = {
        let mut w = BufWriter::new(child.stdin.take().unwrap());
        let ch = if mono { 1usize } else { 2 };
        let mut err: Option<std::io::Error> = None;
        produce(&mut |block| {
            if err.is_some() {
                return;
            }
            for f in block {
                for side in &f[..ch] {
                    if let Err(e) = w.write_all(&side.to_le_bytes()) {
                        err = Some(e);
                        return;
                    }
                }
            }
        });
        match err {
            Some(e) => Err(e),
            None => w.flush(),
        }
    };
    let status = child
        .wait()
        .unwrap_or_else(|e| die(format!("could not wait for ffmpeg: {e}")));
    let stderr = String::from_utf8_lossy(&err_h.join().unwrap_or_default()).into_owned();
    let code = status.code().unwrap_or(-1);
    if code != 0 {
        fail(&cmd, i64::from(code), &stderr, None);
    }
    if let Err(e) = write_res {
        die(format!("could not write sound to ffmpeg: {e}"));
    }
}

/// A file as it sounds, through `filters` if any: two channels, 48 kHz. `mono`: it has one.
pub fn played(path: &str, filters: Option<&str>, mono: bool) -> Sound {
    let mut out = Sound::new();
    played_stream(path, filters, mono, |block| out.extend_from_slice(block));
    out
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

/// Streaming version of [`deliver`]: measures loudness, limits, and pipes directly to AAC in O(1)
/// memory without writing an intermediate WAV file.
pub fn deliver_stream<F>(
    mut produce: F,
    lufs: f64,
    peak: f64,
    out: &str,
    mono: bool,
) -> Option<Level>
where
    F: FnMut(&mut dyn FnMut(&[[f32; 2]])),
{
    let mut meter = Loudness::new();
    produce(&mut |block| meter.push(block));
    let Some(before) = meter.finish().map(|l| l - if mono { TWICE } else { 0.0 }) else {
        encode_aac_stream(out, mono, |emit| produce(emit));
        return None;
    };
    let mut ceiling = peak - 1.0;
    let mut gain = lufs - before;
    for turn in 0.. {
        // a limiter takes a little loudness away; past 12 dB more it only flattens the voice
        for _ in 0..4 {
            let mut lim = Limiter::new(gain, ceiling);
            let mut m = Loudness::new();
            let mut batch: Vec<[f32; 2]> = Vec::with_capacity(BLOCK);
            produce(&mut |block| {
                lim.push(block, |f| {
                    batch.push(f);
                    if batch.len() >= BLOCK {
                        m.push(&batch);
                        batch.clear();
                    }
                });
            });
            lim.finish(|f| {
                batch.push(f);
                if batch.len() >= BLOCK {
                    m.push(&batch);
                    batch.clear();
                }
            });
            if !batch.is_empty() {
                m.push(&batch);
            }
            let measured = m.finish().map(|l| l - if mono { TWICE } else { 0.0 });
            let off = measured.map_or(0.0, |l| lufs - l);
            if off.abs() < 0.1 || gain + off > lufs - before + 12.0 {
                break;
            }
            gain += off;
        }
        encode_aac_stream(out, mono, |emit| {
            let mut lim = Limiter::new(gain, ceiling);
            let mut batch: Vec<[f32; 2]> = Vec::with_capacity(BLOCK);
            produce(&mut |block| {
                lim.push(block, |f| {
                    batch.push(f);
                    if batch.len() >= BLOCK {
                        emit(&batch);
                        batch.clear();
                    }
                });
            });
            lim.finish(|f| {
                batch.push(f);
                if batch.len() >= BLOCK {
                    emit(&batch);
                    batch.clear();
                }
            });
            if !batch.is_empty() {
                emit(&batch);
            }
        });
        let (heard_lufs, heard_peak) = measure_file(out, mono);
        let got = Level {
            lufs: heard_lufs.unwrap_or(-70.0),
            peak: heard_peak,
        };
        if got.peak <= peak || turn == 3 {
            return Some(got);
        }
        ceiling -= got.peak - peak + 0.2;
    }
    unreachable!("the fourth turn returns")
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
