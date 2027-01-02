//! The sound of what is made: the used stretches one after the other, another file's sound instead or
//! music under it, louder or quieter, faded. It is worked out sample by sample here and encoded once.

use super::wish::Wish;
use super::work::{Part, Work};
use crate::make::clean::Noise;
use crate::make::level::{self, Limiter, Sound, TruePeak};
use crate::make::sound::{RATE, cut, cut_stream, pipe_filter_stream, played, thinned, wav};
use crate::make::source::Source;
use ffskill::decision::atempo_chain;
use ffskill::state::{die_hint, note};
use senses::voice;
use std::collections::HashMap;

const BLOCK: usize = 4800;

/// How far music stays under a voice, and under the rest of the sound, in dB.
const UNDER_VOICE: f64 = 19.0;
const UNDER_REST: f64 = 9.0;

fn samples(seconds: f64) -> u64 {
    (seconds * RATE as f64).round().max(0.0) as u64
}

fn silence(n: u64) -> Sound {
    vec![[0.0; 2]; n as usize]
}

/// Another file's sound from its beginning, `n` samples of it. `again`: from the start once more when
/// it is shorter; otherwise silence follows.
fn other(path: &str, n: u64, again: bool, flag: &str) -> Sound {
    let src = Source::any(path);
    if !src.sound {
        die_hint(
            format!("{flag} {path}: there is no sound in it"),
            "ffmpeg-skill probe FILE shows what is",
        );
    }
    let long = samples(src.seconds).max(1);
    if !again || long >= n {
        return cut(&src, &[(0, n)]);
    }
    let once = cut(&src, &[(0, long)]);
    let mut all = Sound::with_capacity(n as usize);
    while (all.len() as u64) < n {
        let left = n as usize - all.len();
        all.extend_from_slice(&once[..left.min(once.len())]);
    }
    all
}

/// `s` played `speed` times as fast at the same pitch.
fn faster(s: &Sound, speed: f64, dir: &str) -> Sound {
    let raw = format!("{dir}/speed.wav");
    wav(s, &raw, false);
    played(&raw, Some(&atempo_chain(speed, RATE as i64)), false)
}

/// Music under `s`: quieter while somebody speaks, a little louder where nobody does.
fn under(s: &mut Sound, music: &Sound) {
    let Some(loud) = level::loudness(music) else {
        note("the music is silent");
        return;
    };
    let voiced = voice::sure(&voice::chances(&thinned(s)));
    // where there is nothing to be heard over, it is as loud as the apps play
    let base = level::loudness(s).unwrap_or(-14.0 + UNDER_REST);
    let gain = |under: f64| base - under - loud;
    let step = voice::STEP * 3;
    // it goes down before the voice comes and takes its time to come back
    let speaks = |i: usize| {
        let block = i / step;
        voiced
            .iter()
            .skip(block.saturating_sub(12))
            .take(22)
            .any(|v| *v)
    };
    let (mut now, n) = (gain(UNDER_REST), s.len());
    for i in 0..n {
        if i % 480 == 0 {
            let goal = gain(if speaks(i) { UNDER_VOICE } else { UNDER_REST });
            now += (goal - now) * if goal < now { 0.06 } else { 0.02 };
        }
        let k = 10f64.powf(now / 20.0) as f32 * ends(i, n, 0.5, 2.0);
        s[i][0] += music[i][0] * k;
        s[i][1] += music[i][1] * k;
    }
}

/// How loud sample `i` of `n` is when the first `rise` and the last `fall` seconds fade.
fn ends(i: usize, n: usize, rise: f64, fall: f64) -> f32 {
    let part = |at: usize, seconds: f64| {
        if seconds > 0.0 {
            (at as f64 / (seconds * RATE as f64)).min(1.0)
        } else {
            1.0
        }
    };
    let k = part(i, rise).min(part(n - 1 - i, fall));
    // equal steps to the ear, not to the meter
    (k * k) as f32
}

/// Louder by so many dB from one moment to another. It takes 30 ms to get there, so nothing clicks.
fn louder(s: &mut Sound, by: f64, from: f64, to: f64) {
    let (k, rise) = (10f64.powf(by / 20.0), 0.03 * RATE as f64);
    let (a, b) = (from * RATE as f64, to * RATE as f64);
    let last = (b.ceil() as usize).min(s.len());
    let end = s.len() as f64;
    for (i, f) in s.iter_mut().enumerate().take(last).skip(a as usize) {
        // where it begins at 0 or lasts to the end there is nothing to come from
        let before = if from <= 0.0 { rise } else { i as f64 - a };
        let after = if b >= end { rise } else { b - i as f64 };
        let part = (before.min(after) / rise).clamp(0.0, 1.0);
        let k = (1.0 + (k - 1.0) * part) as f32;
        *f = [f[0] * k, f[1] * k];
    }
}

/// Hum and noise out of each input's sound, learned from all of the input that is heard about it.
#[derive(Default)]
struct Cleaner {
    known: HashMap<String, Noise>,
    /// How loud the quiet moments were before and after, and the hum that was there.
    was: Option<(f64, f64)>,
    hum: Option<f64>,
}

impl Cleaner {
    fn clean(&mut self, s: &mut Sound, src: &Source, from: f64, to: f64) {
        // half a minute around what is used tells the room too, and no more than ten minutes in all
        let all = (
            samples((from - 30.0).max(0.0)),
            samples((to + 30.0).min(src.seconds)),
        );
        let all = (all.0, all.1.min(all.0 + samples(600.0)));
        let noise = self
            .known
            .entry(src.path.clone())
            .or_insert_with(|| Noise::learn(&cut(src, &[all])));
        let went = noise.out_of(s);
        self.was = self.was.or(went);
        self.hum = self.hum.or(noise.hum.first().copied());
    }
    /// What came of it, measured.
    fn did(&self) -> String {
        let hum = self.hum.map(|hz| {
            let mains = if hz % 60.0 == 0.0 { 60 } else { 50 };
            format!("a hum of {mains} Hz")
        });
        let noise = self
            .was
            .map(|(a, b)| (a, a - b))
            .filter(|(a, by)| *a > -75.0 && *by >= 3.0)
            .map(|(_, by)| format!("{by:.0} dB of noise"));
        let all: Vec<String> = [hum, noise].into_iter().flatten().collect();
        if all.is_empty() {
            "there was no hum or steady noise worth taking out".into()
        } else {
            format!("took out {}", all.join(" and "))
        }
    }
}

/// The used stretches of a part, as fast as they are wanted.
fn of(p: &Part, w: &Wish, dir: &str, cleaner: &mut Cleaner) -> Sound {
    let kept = p.stretches();
    let pieces: Vec<(u64, u64)> = kept.iter().map(|k| (samples(k.0), samples(k.1))).collect();
    let mut s = cut(&p.src, &pieces);
    if w.clean
        && let (Some(a), Some(b)) = (kept.first(), kept.last())
    {
        cleaner.clean(&mut s, &p.src, a.0, b.1);
    }
    if w.speed == 1.0 {
        s
    } else {
        faster(&s, w.speed, dir)
    }
}

/// The sound, and what was done to it that is worth a word. None: what is made has no sound.
pub fn sound(w: &Wish, work: &Work, dir: &str) -> Option<(Sound, Vec<String>)> {
    let any = work.parts.iter().any(|p| p.src.sound);
    if w.mute || !(any || w.audio.is_some() || w.music.is_some()) {
        return None;
    }
    let total = samples(work.seconds());
    let mut cleaner = Cleaner::default();
    let mut all = silence(total);
    if let Some(f) = &w.audio {
        all = other(f, total, false, "--audio");
        if w.clean {
            cleaner.clean(&mut all, &Source::any(f), 0.0, work.seconds());
        }
    } else {
        let melt = samples(work.frame.seconds(work.overlap)) as usize;
        for (i, p) in work.parts.iter().enumerate().filter(|(_, p)| p.src.sound) {
            // every part begins and ends where its picture does
            let first = work.begins(i);
            let from = samples(work.frame.seconds(first)) as usize;
            let to = samples(work.frame.seconds(first + p.frames)) as usize;
            let mut s = of(p, w, dir, &mut cleaner);
            s.resize(to - from, [0.0; 2]);
            let long = s.len();
            for (j, f) in s.iter().enumerate() {
                // two that melt into each other are together as loud as one
                let near =
                    |n: usize| ((n as f64 + 0.5) / melt as f64 * 0.5 * std::f64::consts::PI).sin();
                let mut k = 1.0;
                if i > 0 && j < melt {
                    k = near(j);
                }
                if i + 1 < work.parts.len() && long - 1 - j < melt {
                    k *= near(long - 1 - j);
                }
                if let Some(a) = all.get_mut(from + j) {
                    a[0] += f[0] * k as f32;
                    a[1] += f[1] * k as f32;
                }
            }
        }
    }
    let mut did = vec![];
    if w.clean {
        did.push(cleaner.did());
    }
    did.extend(told(w));
    if w.delay != 0.0 {
        let by = samples(w.delay.abs()) as usize;
        if w.delay > 0.0 {
            all.splice(0..0, silence(by as u64));
        } else {
            all.drain(..by.min(all.len()));
        }
        all.resize(total as usize, [0.0; 2]);
    }
    if let Some(f) = &w.music {
        let music = other(f, total, true, "--music");
        under(&mut all, &music);
    }
    if w.fade != (0.0, 0.0) {
        let n = all.len();
        for (i, f) in all.iter_mut().enumerate() {
            let k = ends(i, n, w.fade.0, w.fade.1);
            *f = [f[0] * k, f[1] * k];
        }
    }
    for (by, from, to) in &w.gains {
        louder(&mut all, *by, *from, *to);
    }
    let loud = 10f64.powf(w.gain / 20.0) as f32;
    let over = w.gain > 0.0 || w.gains.iter().any(|g| g.0 > 0.0) || w.music.is_some();
    if over && w.lufs.is_none() && level::true_peak(&all) + w.gain > -1.0 {
        // what would be cut off is held down
        all = level::limited(&all, w.gain, -1.0);
        note("the loudest moments were held at -1 dBTP so they do not distort");
    } else if w.gain != 0.0 {
        for f in &mut all {
            *f = [f[0] * loud, f[1] * loud];
        }
    }
    Some((all, did))
}

/// Prepared sound pipeline that streams samples in fixed-size blocks so memory stays O(1) with
/// respect to clip duration.
pub struct StreamPlan<'a> {
    w: &'a Wish,
    work: &'a Work,
    did: Vec<String>,
    limit_gain: bool,
    cached: Option<Sound>,
}

impl<'a> StreamPlan<'a> {
    pub fn did(&self) -> &[String] {
        &self.did
    }

    pub fn stream(&self, emit: &mut dyn FnMut(&[[f32; 2]])) {
        if let Some(s) = &self.cached {
            for chunk in s.chunks(BLOCK) {
                emit(chunk);
            }
            return;
        }
        if self.limit_gain {
            let mut lim = Limiter::new(self.w.gain, -1.0);
            let mut batch: Vec<[f32; 2]> = Vec::with_capacity(BLOCK);
            raw_stream(self.w, self.work, &mut |block| {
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
        } else if self.w.gain != 0.0 {
            let loud = 10f64.powf(self.w.gain / 20.0) as f32;
            let mut scaled: Vec<[f32; 2]> = Vec::with_capacity(BLOCK);
            raw_stream(self.w, self.work, &mut |block| {
                scaled.clear();
                scaled.extend(block.iter().map(|f| [f[0] * loud, f[1] * loud]));
                emit(&scaled);
            });
        } else {
            raw_stream(self.w, self.work, emit);
        }
    }
}

/// What is done to the sound, in the words of the answer.
fn told(w: &Wish) -> Vec<String> {
    use ffskill::py::g;
    let mut did = vec![];
    if let Some(f) = &w.audio {
        did.push(format!("the sound of {f} instead"));
    }
    if w.delay != 0.0 {
        let way = if w.delay > 0.0 { "later" } else { "earlier" };
        did.push(format!("the sound {} s {way}", g(w.delay.abs())));
    }
    if let Some(f) = &w.music {
        did.push(format!("{f} under the sound"));
    }
    if w.gain != 0.0 {
        did.push(format!("{:+.1} dB", w.gain).replace(".0 dB", " dB"));
    }
    for (by, from, to) in &w.gains {
        did.push(format!("{by:+.0} dB from {} to {} s", g(*from), g(*to)));
    }
    did
}

/// Prepare a streaming sound pipeline for `edit`. Falls back to in-memory assembly only for
/// `--clean` and `--music`, while all other edits stream in O(1) memory.
pub fn prepare<'a>(w: &'a Wish, work: &'a Work, dir: &str) -> Option<StreamPlan<'a>> {
    let any = work.parts.iter().any(|p| p.src.sound);
    if w.mute || !(any || w.audio.is_some() || w.music.is_some()) {
        return None;
    }
    if w.clean || w.music.is_some() {
        let (s, did) = sound(w, work, dir)?;
        return Some(StreamPlan {
            w,
            work,
            did,
            limit_gain: false,
            cached: Some(s),
        });
    }
    let did = told(w);
    let over = w.gain > 0.0 || w.gains.iter().any(|g| g.0 > 0.0) || w.music.is_some();
    let mut limit_gain = false;
    if over && w.lufs.is_none() {
        let mut peak = TruePeak::new();
        raw_stream(w, work, &mut |block| peak.push(block));
        if peak.finish() + w.gain > -1.0 {
            limit_gain = true;
            note("the loudest moments were held at -1 dBTP so they do not distort");
        }
    }
    Some(StreamPlan {
        w,
        work,
        did,
        limit_gain,
        cached: None,
    })
}

fn emit_zeros(mut n: usize, emit: &mut dyn FnMut(&[[f32; 2]])) {
    let zeros = [[0.0f32; 2]; BLOCK];
    while n > 0 {
        let take = n.min(BLOCK);
        emit(&zeros[..take]);
        n -= take;
    }
}

/// Stream the assembled sound after delay, fade, and timed gains, before final gain/limiting.
fn raw_stream(w: &Wish, work: &Work, emit: &mut dyn FnMut(&[[f32; 2]])) {
    let total = samples(work.seconds()) as usize;
    let has_fade = w.fade != (0.0, 0.0);
    let has_gains = !w.gains.is_empty();
    let rise = 0.03 * RATE as f64;
    let gains: Vec<(f64, f64, f64, usize, f64)> = w
        .gains
        .iter()
        .map(|&(by, from, to)| {
            let k = 10f64.powf(by / 20.0);
            let (a, b) = (from * RATE as f64, to * RATE as f64);
            let last = (b.ceil() as usize).min(total);
            (k, from, a, last, b)
        })
        .collect();

    let mut out_idx = 0usize;
    let mut work_buf: Vec<[f32; 2]> = Vec::with_capacity(BLOCK);
    let push_block = |out_idx: &mut usize,
                      work_buf: &mut Vec<[f32; 2]>,
                      block: &[[f32; 2]],
                      emit: &mut dyn FnMut(&[[f32; 2]])| {
        if *out_idx >= total || block.is_empty() {
            return;
        }
        let take = block.len().min(total - *out_idx);
        let slice = &block[..take];
        if !has_fade && !has_gains {
            emit(slice);
            *out_idx += take;
            return;
        }
        work_buf.clear();
        let end_f = total as f64;
        for (offset, &sample) in slice.iter().enumerate() {
            let i = *out_idx + offset;
            let mut f = sample;
            if has_fade {
                let k = ends(i, total, w.fade.0, w.fade.1);
                f = [f[0] * k, f[1] * k];
            }
            for &(k_gain, from, a, last, b) in &gains {
                if i >= a as usize && i < last {
                    let before = if from <= 0.0 { rise } else { i as f64 - a };
                    let after = if b >= end_f { rise } else { b - i as f64 };
                    let part = (before.min(after) / rise).clamp(0.0, 1.0);
                    let k = (1.0 + (k_gain - 1.0) * part) as f32;
                    f = [f[0] * k, f[1] * k];
                }
            }
            work_buf.push(f);
        }
        emit(work_buf);
        *out_idx += take;
    };

    let by = samples(w.delay.abs()) as usize;
    if w.delay > 0.0 {
        emit_zeros(by.min(total), &mut |b| {
            push_block(&mut out_idx, &mut work_buf, b, emit)
        });
        parts_stream(w, work, total, &mut |block| {
            push_block(&mut out_idx, &mut work_buf, block, emit);
        });
    } else if w.delay < 0.0 {
        let mut to_skip = by;
        parts_stream(w, work, total, &mut |block| {
            if to_skip >= block.len() {
                to_skip -= block.len();
                return;
            }
            let slice = &block[to_skip..];
            to_skip = 0;
            push_block(&mut out_idx, &mut work_buf, slice, emit);
        });
    } else {
        parts_stream(w, work, total, &mut |block| {
            push_block(&mut out_idx, &mut work_buf, block, emit);
        });
    }
    if out_idx < total {
        let rem = total - out_idx;
        emit_zeros(rem, &mut |b| {
            push_block(&mut out_idx, &mut work_buf, b, emit)
        });
    }
}

/// Stream the raw assembled parts (or `--audio` replacement), with crossfades and speed, up to
/// `total` samples.
fn parts_stream(w: &Wish, work: &Work, total: usize, emit: &mut dyn FnMut(&[[f32; 2]])) {
    if let Some(f) = &w.audio {
        let src = Source::any(f);
        if !src.sound {
            die_hint(
                format!("--audio {f}: there is no sound in it"),
                "ffmpeg-skill probe FILE shows what is",
            );
        }
        cut_stream(&src, &[(0, total as u64)], emit);
        return;
    }

    let melt = samples(work.frame.seconds(work.overlap)) as usize;
    let audio_parts: Vec<(usize, &Part, usize, usize)> = work
        .parts
        .iter()
        .enumerate()
        .filter(|(_, p)| p.src.sound)
        .map(|(i, p)| {
            let first = work.begins(i);
            let from = samples(work.frame.seconds(first)) as usize;
            let to = samples(work.frame.seconds(first + p.frames)) as usize;
            (i, p, from, to)
        })
        .collect();

    let mut emitted = 0usize;
    let mut buf: Vec<[f32; 2]> = Vec::new();
    let flush_up_to = |target: usize,
                       emitted: &mut usize,
                       buf: &mut Vec<[f32; 2]>,
                       emit: &mut dyn FnMut(&[[f32; 2]])| {
        let target = target.min(total);
        while *emitted < target {
            if !buf.is_empty() {
                let n = buf.len().min(target - *emitted);
                for chunk in buf[..n].chunks(BLOCK) {
                    emit(chunk);
                }
                buf.drain(..n);
                *emitted += n;
            } else {
                let gap = target - *emitted;
                emit_zeros(gap, emit);
                *emitted += gap;
            }
        }
    };

    for (pos, &(i, p, from, to)) in audio_parts.iter().enumerate() {
        let long = to.saturating_sub(from);
        let next_from = audio_parts.get(pos + 1).map_or(total, |np| np.2).min(total);
        flush_up_to(from, &mut emitted, &mut buf, emit);

        let kept = p.stretches();
        let pieces: Vec<(u64, u64)> = kept.iter().map(|k| (samples(k.0), samples(k.1))).collect();
        let mut j = 0usize;
        let has_prev = i > 0;
        let has_next = i + 1 < work.parts.len();
        let mut on_block = |block: &[[f32; 2]]| {
            for &f in block {
                if j >= long {
                    break;
                }
                let near =
                    |n: usize| ((n as f64 + 0.5) / melt as f64 * 0.5 * std::f64::consts::PI).sin();
                let mut k = 1.0;
                if has_prev && j < melt {
                    k = near(j);
                }
                if has_next && long - 1 - j < melt {
                    k *= near(long - 1 - j);
                }
                let out_pos = from + j;
                if out_pos < total {
                    let rel = out_pos - emitted;
                    if rel >= buf.len() {
                        buf.resize(rel + 1, [0.0; 2]);
                    }
                    buf[rel][0] += f[0] * k as f32;
                    buf[rel][1] += f[1] * k as f32;
                }
                j += 1;
            }
            // past `from + j` the buffer holds only the part before: this one has yet to join it there
            let done = next_from.min(from + j);
            if buf.len() >= BLOCK && emitted < done {
                let avail = buf.len().min(done - emitted);
                if avail >= BLOCK {
                    flush_up_to(emitted + avail, &mut emitted, &mut buf, emit);
                }
            }
        };

        if w.speed == 1.0 {
            cut_stream(&p.src, &pieces, &mut on_block);
        } else {
            let filter = atempo_chain(w.speed, RATE as i64);
            let src = &p.src;
            pipe_filter_stream(
                &filter,
                move |push| cut_stream(src, &pieces, push),
                &mut on_block,
            );
        }
    }
    flush_up_to(total, &mut emitted, &mut buf, emit);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::work;
    use std::process::Command;

    fn make_clip(path: &str, seconds: f64) {
        let status = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                &format!("color=c=black:s=160x90:r=10:d={seconds}"),
                "-f",
                "lavfi",
                "-i",
                &format!("sine=frequency=440:sample_rate=16000:duration={seconds}"),
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
                "-ac",
                "1",
                path,
            ])
            .status()
            .expect("ffmpeg must be available");
        assert!(status.success(), "ffmpeg failed to create test clip");
    }

    #[test]
    fn streaming_sound_matches_whole_buffer_across_cut_fade_delay_and_gain() {
        let dir = ffskill::runner::make_temp_dir("test-stream-sound-");
        let clip = format!("{dir}/clip.mp4");
        make_clip(&clip, 4.0);

        let src = Source::any(&clip);
        let frame = editing::captions::Frame {
            width: 160,
            height: 90,
            rate: (10, 1),
            frames: 30,
        };
        let work = work::Work {
            language: None,
            source_seconds: 4.0,
            kind: crate::edit::out::Kind::Video,
            output: format!("{dir}/out.mp4"),
            parts: vec![work::Part {
                src,
                source_offset: 0.0,
                pieces: vec![(0, 15), (25, 40)],
                frames: 30,
                views: vec![],
            }],
            frame,
            overlap: 0,
            keep_picture: false,
            keep_sound: false,
            mono: true,
            did: vec![],
            switches: Default::default(),
            caption_reports: vec![],
            faces: vec![],
            about: None,
            cues: None,
            tracks: vec![],
            own_tracks: vec![],
            caption_clock_mismatch: None,
        };

        let w = Wish {
            inputs: vec![crate::edit::wish::Input {
                path: clip.clone(),
                only: vec![],
            }],
            output: Some(work.output.clone()),
            from: None,
            to: None,
            long: None,
            last: None,
            cut: vec![(1.5, 2.5)],
            no_pauses: false,
            keep_moving: false,
            protect: vec![],
            no_ums: false,
            trim: false,
            crossfade: 0.0,
            speed: 1.0,
            size: None,
            shape: None,
            fit: None,
            centre: false,
            focus: None,
            views: vec![],
            speaker_plan: None,
            turn: 0,
            mirror: (false, false),
            fps: None,
            gray: false,
            brightness: 0.0,
            contrast: 1.0,
            saturation: 1.0,
            captions: None,
            caption_source: false,
            caption_clock_explicit: false,
            more_captions: vec![],
            captions_to: vec![],
            old_captions: editing::edit::Old::Auto,
            title: None,
            letters: vec![],
            letters_at: None,
            letters_ink: editing::style::Ink::WHITE,
            letters_size: None,
            downwards: false,
            logo: None,
            behind: None,
            logo_at: "top-right".into(),
            logo_size: None,
            fade: (0.2, 0.2),
            mute: false,
            gain: 3.0,
            gains: vec![(2.0, 0.5, 1.2)],
            lufs: None,
            audio: None,
            music: None,
            clean: false,
            delay: 0.1,
            chapters: vec![],
            chapters_file: None,
            tags: vec![],
            no_tags: false,
            place: None,
            most_bytes: None,
            ext: None,
            at: None,
            crf: None,
            preset: None,
            smaller: false,
        };

        let (whole, whole_did) = sound(&w, &work, &dir).expect("whole sound");
        let plan = prepare(&w, &work, &dir).expect("stream plan");
        assert_eq!(whole_did, plan.did());

        let mut streamed = Sound::new();
        plan.stream(&mut |block| streamed.extend_from_slice(block));

        assert_eq!(whole.len(), streamed.len(), "sample counts must match");
        for (i, (a, b)) in whole.iter().zip(&streamed).enumerate() {
            assert!(
                (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6,
                "sample {i} differed: {a:?} vs {b:?}"
            );
        }

        // Also check negative delay.
        let mut w_neg = w;
        w_neg.delay = -0.15;
        let (whole_neg, _) = sound(&w_neg, &work, &dir).expect("whole neg sound");
        let plan_neg = prepare(&w_neg, &work, &dir).expect("stream neg plan");
        let mut streamed_neg = Sound::new();
        plan_neg.stream(&mut |block| streamed_neg.extend_from_slice(block));
        assert_eq!(whole_neg.len(), streamed_neg.len());
        for (i, (a, b)) in whole_neg.iter().zip(&streamed_neg).enumerate() {
            assert!(
                (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6,
                "neg delay sample {i} differed: {a:?} vs {b:?}"
            );
        }

        // Two parts whose crossfade is longer than one block, as they are and through a speed filter
        // (whose blocks come in uneven lengths).
        let mut w_melt = w_neg;
        (w_melt.delay, w_melt.cut) = (0.0, vec![]);
        for (speed, frames) in [(1.0, 20), (1.25, 16)] {
            w_melt.speed = speed;
            for overlap in [1, 2, 5] {
                let mut two = work::Work {
                    language: None,
                    source_seconds: 4.0,
                    kind: crate::edit::out::Kind::Video,
                    output: work.output.clone(),
                    parts: vec![],
                    frame: work.frame,
                    overlap,
                    keep_picture: false,
                    keep_sound: false,
                    mono: true,
                    did: vec![],
                    switches: Default::default(),
                    caption_reports: vec![],
                    faces: vec![],
                    about: None,
                    cues: None,
                    tracks: vec![],
                    own_tracks: vec![],
                    caption_clock_mismatch: None,
                };
                for pieces in [(0, 20), (20, 40)] {
                    two.parts.push(work::Part {
                        src: Source::any(&clip),
                        source_offset: 0.0,
                        pieces: vec![pieces],
                        frames,
                        views: vec![],
                    });
                }
                two.frame.frames = 2 * frames - overlap;
                let (whole, _) = sound(&w_melt, &two, &dir).expect("whole melted sound");
                let plan = prepare(&w_melt, &two, &dir).expect("stream melted plan");
                let mut streamed = Sound::new();
                plan.stream(&mut |block| streamed.extend_from_slice(block));
                assert_eq!(
                    whole.len(),
                    streamed.len(),
                    "speed {speed}, overlap {overlap}"
                );
                let furthest = whole
                    .iter()
                    .zip(&streamed)
                    .map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()))
                    .fold(0.0, f32::max);
                assert!(
                    furthest < 1e-4,
                    "speed {speed}, overlap {overlap}: {furthest}"
                );
            }
        }

        ffskill::runner::remove_temp_dir(&dir);
    }

    #[cfg(target_os = "linux")]
    fn rss_kib() -> Option<u64> {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                return rest.split_whitespace().next()?.parse().ok();
            }
        }
        None
    }

    #[test]
    fn streaming_hour_of_audio_uses_constant_memory() {
        // One hour at 48 kHz = 172,800,000 stereo frames (~1.38 GB if buffered whole).
        // Use a 1 kHz stereo sine at -23 dBFS (exact 48-sample period at 48 kHz).
        #[cfg(target_os = "linux")]
        let rss_before = rss_kib();
        let total_frames: usize = 48_000 * 3600;
        let amp = 10f64.powf(-23.0 / 20.0);
        let mut chunk = [[0.0f32; 2]; BLOCK];
        for (i, frame) in chunk.iter_mut().enumerate() {
            let v =
                (amp * (2.0 * std::f64::consts::PI * 1000.0 * i as f64 / RATE as f64).sin()) as f32;
            *frame = [v, v];
        }
        let mut loud = level::Loudness::new();
        let mut peak = level::TruePeak::new();
        let mut lim = level::Limiter::new(3.0, -1.0);
        let mut emitted = 0usize;
        let mut done = 0usize;
        while done < total_frames {
            let take = BLOCK.min(total_frames - done);
            let slice = &chunk[..take];
            loud.push(slice);
            peak.push(slice);
            lim.push(slice, |_| emitted += 1);
            done += take;
        }
        lim.finish(|_| emitted += 1);
        assert_eq!(emitted, total_frames);
        let lufs = loud.finish().expect("1 kHz -23 dBFS sine passes gate");
        assert!(
            (lufs + 23.0).abs() < 0.1,
            "expected ~-23.0 LUFS, got {lufs}"
        );
        let tp = peak.finish();
        assert!((tp + 23.0).abs() < 0.5, "expected ~-23.0 dBTP, got {tp}");
        #[cfg(target_os = "linux")]
        if let (Some(before), Some(after)) = (rss_before, rss_kib()) {
            let delta = after.saturating_sub(before);
            assert!(
                delta < 64 * 1024,
                "expected O(1) memory (<64 MiB RSS growth) for 1 h audio, grew by {delta} KiB"
            );
        }
    }
}
