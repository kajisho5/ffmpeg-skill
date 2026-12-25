//! The sound of what is made: the used stretches one after the other, another file's sound instead or
//! music under it, louder or quieter, faded. It is worked out sample by sample here and encoded once.

use super::wish::Wish;
use super::work::{Part, Work};
use crate::make::clean::Noise;
use crate::make::level::{self, Sound};
use crate::make::sound::{RATE, cut, played, thinned, wav};
use crate::make::source::Source;
use ffskill::decision::atempo_chain;
use ffskill::state::{die_hint, note};
use senses::voice;
use std::collections::HashMap;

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
    if w.delay != 0.0 {
        let by = samples(w.delay.abs()) as usize;
        if w.delay > 0.0 {
            all.splice(0..0, silence(by as u64));
        } else {
            all.drain(..by.min(all.len()));
        }
        all.resize(total as usize, [0.0; 2]);
        let way = if w.delay > 0.0 { "later" } else { "earlier" };
        did.push(format!(
            "the sound {} s {way}",
            ffskill::py::g(w.delay.abs())
        ));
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
        did.push(format!(
            "{:+.0} dB from {} to {} s",
            by,
            ffskill::py::g(*from),
            ffskill::py::g(*to)
        ));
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
