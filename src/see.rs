//! What is in the picture over time: the faces and the subtitles it already has, a few times a second,
//! and where one shot ends and the next begins, normally in one pass over the file. ffmpeg hands the pictures over; the program's own
//! face finder (the `senses` crate) looks at them.

use crate::analysis::{PROBED_VIDEO, seek_args};
use crate::runner::{limit_for, require_tool, stream_child, timed_out};
use crate::state::joined;
pub use editing::facts::{Look, Seen};
use senses::faces::{Eye, Face, Finder};
use senses::written::Watcher;
use std::sync::{Arc, Mutex, OnceLock, mpsc};

/// Minimum scene change score for a new shot.
const ANOTHER_SHOT: f64 = 0.1;
/// Pictures that are looked at at the same time, at most.
const EYES: usize = 8;
/// Of so many pictures one is always looked at.
const STRIDE: usize = 8;
/// Nobody at two moments: somebody may still come and go in between, so these are never further apart.
const NOBODY: usize = 4;
/// Two pictures that differ by more than this, of 255, may be two shots.
const JUMP: u32 = 12;

/// A picture two stretches have in common: whichever needs its faces first looks for them.
struct Still {
    picture: Vec<u8>,
    faces: OnceLock<Vec<Face>>,
}

/// Pictures between two that are looked at. Where the faces of the two are alike those between are too, and
/// nobody looks; where they are not, one half-way is looked at, and so on.
struct Stretch {
    /// The number of its first picture.
    at: usize,
    first: Arc<Still>,
    between: Vec<Vec<u8>>,
    last: Arc<Still>,
    /// Whether another shot begins behind its first picture, behind its second, ...
    jumps: Vec<bool>,
    /// It is the last one: nobody else tells about its last picture.
    ends: bool,
}

/// The faces of one picture in the order of those of another one, where they are the same people who hardly
/// moved.
fn same(a: &[Face], b: &[Face]) -> Option<Vec<Face>> {
    const NEAR: f32 = 0.02;
    if a.len() != b.len() {
        return None;
    }
    let mut left = b.to_vec();
    let own = a.iter().map(|f| {
        let near = |g: &Face| {
            let size = g.w / f.w.max(1e-6);
            let (x, y) = ((g.cx() - f.cx()).abs(), (g.cy() - f.cy()).abs());
            x < NEAR && y < NEAR && (0.88..1.14).contains(&size)
        };
        left.iter().position(near).map(|i| left.swap_remove(i))
    });
    own.collect()
}

/// A face on its way from one place to another, `k` of the way.
fn between(a: &Face, b: &Face, k: f32) -> Face {
    let to = |a: f32, b: f32| a + (b - a) * k;
    let mut marks = a.marks;
    for (m, n) in marks.iter_mut().zip(b.marks) {
        *m = (to(m.0, n.0), to(m.1, n.1));
    }
    Face {
        score: a.score.min(b.score),
        x: to(a.x, b.x),
        y: to(a.y, b.y),
        w: to(a.w, b.w),
        h: to(a.h, b.h),
        marks,
    }
}

impl Stretch {
    /// Whether something stood in a picture between two that neither of them has: a small square that is another
    /// one in both. Somebody may have come and gone.
    fn came_and_went(&self, (i, j): (usize, usize), (w, h): (usize, usize)) -> bool {
        const SIDE: usize = 8;
        const OTHER: u32 = 14;
        let end = self.between.len() + 1;
        let picture = |n: usize| match n {
            0 => &self.first.picture,
            n if n == end => &self.last.picture,
            n => &self.between[n - 1],
        };
        let (a, b) = (picture(i), picture(j));
        let mut apart = vec![(0u32, 0u32); w / SIDE];
        (i + 1..j).any(|n| {
            let m = picture(n);
            (0..h / SIDE).any(|row| {
                apart.fill((0, 0));
                for y in row * SIDE..(row + 1) * SIDE {
                    let line = y * w * 3..(y + 1) * w * 3;
                    let (a, m, b) = (&a[line.clone()], &m[line.clone()], &b[line]);
                    for (k, s) in apart.iter_mut().enumerate() {
                        for x in k * SIDE..(k + 1) * SIDE {
                            let c = m[3 * x + 1];
                            s.0 += c.abs_diff(a[3 * x + 1]) as u32;
                            s.1 += c.abs_diff(b[3 * x + 1]) as u32;
                        }
                    }
                }
                let most = OTHER * (SIDE * SIDE) as u32;
                apart.iter().any(|s| s.0 > most && s.1 > most)
            })
        })
    }

    /// `keen`: nobody may be missed, however short.
    fn faces(&self, eye: &Eye, (w, h): (usize, usize), keen: bool) -> Vec<(usize, Vec<Face>)> {
        let look = |s: &Still| s.faces.get_or_init(|| eye.faces(&s.picture, w, h)).clone();
        let (a, b) = (look(&self.first), look(&self.last));
        let end = self.between.len() + 1;
        let mut out = vec![(self.at, a.clone())];
        if self.ends {
            out.push((self.at + end, b.clone()));
        }
        let mut open = vec![((0, a), (end, b))];
        while let Some(((i, a), (j, b))) = open.pop() {
            if j - i < 2 {
                continue;
            }
            let alike = match same(&a, &b) {
                _ if self.jumps[i..j].contains(&true) => None,
                Some(_) if a.is_empty() && j - i > NOBODY => None,
                Some(_) if keen && self.came_and_went((i, j), (w, h)) => None,
                s => s,
            };
            if let Some(b) = alike {
                for n in i + 1..j {
                    let k = (n - i) as f32 / (j - i) as f32;
                    let faces = a.iter().zip(&b).map(|(a, b)| between(a, b, k));
                    out.push((self.at + n, faces.collect()));
                }
                continue;
            }
            let n = (i + j) / 2;
            let faces = eye.faces(&self.between[n - 1], w, h);
            out.push((self.at + n, faces.clone()));
            open.push(((i, a), (n, faces.clone())));
            open.push(((n, faces), (j, b)));
        }
        out
    }
}

/// Between two times of a file, `rate` looks a second. `shown`: the size the picture is shown at. Err: why
/// nothing could be looked at.
pub fn look(
    finder: &Finder,
    path: &str,
    shown: (i64, i64),
    from: f64,
    to: f64,
    rate: f64,
) -> Result<Seen, String> {
    sample(finder, path, shown, from, to, rate, None)
}

fn sample(
    finder: &Finder,
    path: &str,
    shown: (i64, i64),
    from: f64,
    to: f64,
    rate: f64,
    cut_flags: Option<&[bool]>,
) -> Result<Seen, String> {
    let ((sw, sh), (pw, ph)) = finder.sizes(shown.0, shown.1);
    let from = from.max(0.0);
    let (pre, head) = seek_args(path, from, Some((to - from).max(1.0 / rate)));
    // `head` leaves the pictures on the file's own clock
    // Keep the first frame in each sampling bucket *and* the first frame of
    // every detected shot. Never relabel the last frame of a bucket as its first.
    // Read integer microseconds: pts_time loses precision in long recordings.
    let graph = format!(
        "[0:{PROBED_VIDEO}]{head}settb=AVTB,\
         select='isnan(prev_selected_t)+gt(floor(t*{rate}+1e-7),floor(prev_selected_t*{rate}+1e-7))+gte(scene,{ANOTHER_SHOT})',\
         metadata=mode=print:key=lavfi.scene_score,\
         scale={sw}:{sh}:flags=area,pad={pw}:{ph},format=bgr24[look]"
    );
    let mut cmd: Vec<String> = [
        &require_tool("ffmpeg"),
        "-hide_banner",
        "-loglevel",
        "info",
        "-nostats",
    ]
    .map(String::from)
    .to_vec();
    cmd.push("-nostdin".into());
    cmd.extend(pre);
    cmd.extend(
        [
            "-i",
            path,
            "-filter_complex",
            &graph,
            "-map",
            "[look]",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "-",
        ]
        .map(String::from),
    );
    let mut seen = Seen::default();
    let (kx, ky) = (pw as f32 / sw as f32, ph as f32 / sh as f32);
    let limit = limit_for(&cmd);
    let mut watcher = Watcher::new(sw, sh);
    let mut grey = vec![0u8; sw * sh];
    let mut before = vec![0u8; sw * sh];
    // a stretch does not depend on the one before it, so as many are looked at as there are cores; only the
    // subtitles are followed from one picture to the next
    let eyes = std::thread::available_parallelism().map_or(1, |n| n.get().min(EYES));
    let (hand, stretches) = mpsc::sync_channel::<Stretch>(eyes);
    let stretches = Mutex::new(stretches);
    let mut found: Vec<(usize, Vec<Face>)> = vec![];
    let mut boundaries = vec![];
    let ran = std::thread::scope(|s| {
        let looking = || {
            let eye = finder.eye();
            let mut own = vec![];
            let next = || stretches.lock().ok()?.recv().ok();
            while let Some(s) = next() {
                own.extend(s.faces(&eye, (pw, ph), finder.is_keen()));
            }
            own
        };
        let looking: Vec<_> = (0..eyes).map(|_| s.spawn(looking)).collect();
        let mut n = 0;
        let still = |picture| {
            Arc::new(Still {
                picture,
                faces: OnceLock::new(),
            })
        };
        // the last one that is looked at in any case, and what came since
        let mut first: Option<(usize, Arc<Still>)> = None;
        let (mut held, mut jumps): (Vec<Vec<u8>>, Vec<bool>) = (vec![], vec![]);
        let ran = stream_child(&cmd, pw * ph * 3, limit, |picture| {
            for (g, p) in grey.chunks_exact_mut(sw).zip(picture.chunks_exact(pw * 3)) {
                for (g, c) in g.iter_mut().zip(p.as_chunks::<3>().0) {
                    *g = ((29 * c[0] as u32 + 150 * c[1] as u32 + 77 * c[2] as u32) >> 8) as u8;
                }
            }
            watcher.look(&grey);
            n += 1;
            let apart: u64 = grey
                .iter()
                .zip(&before)
                .map(|(a, b)| a.abs_diff(*b) as u64)
                .sum();
            std::mem::swap(&mut grey, &mut before);
            let boundary = apart > JUMP as u64 * (sw * sh) as u64
                || cut_flags.is_some_and(|flags| flags.get(n - 1) == Some(&true));
            boundaries.push(boundary);
            if n > 1 {
                jumps.push(boundary);
            }
            if (n - 1) % STRIDE != 0 {
                held.push(picture);
                return true;
            }
            let last = still(picture);
            let begun = first.replace((n - 1, last.clone()));
            let Some((at, first)) = begun else {
                return true;
            };
            hand.send(Stretch {
                at,
                first,
                between: std::mem::take(&mut held),
                last,
                jumps: std::mem::take(&mut jumps),
                ends: false,
            })
            .is_ok()
        });
        if let Some((at, first)) = first {
            // the rest ends with its last picture; where that is all there is, it is both
            let last = held.pop().map_or_else(|| first.clone(), still);
            let _ = hand.send(Stretch {
                at,
                first,
                between: held,
                last,
                ends: !jumps.is_empty(),
                jumps,
            });
        }
        drop(hand);
        for l in looking {
            found.extend(joined(l));
        }
        ran
    });
    let Some(ran) = ran else {
        timed_out(&cmd, limit.unwrap_or(0.0));
    };
    if ran.code != 0 {
        let said = ran.stderr.lines().rev().map(str::trim);
        let why = said.clone().find(|l| {
            let l = l.to_lowercase();
            l.contains("no such") || l.contains("error") || l.contains("invalid")
        });
        let why = why.or(said.clone().find(|l| !l.is_empty()));
        return Err(format!(
            "ffmpeg ended with {} ({})",
            ran.code,
            why.unwrap_or("without a word")
        ));
    }
    let mut samples = vec![];
    let mut pts = None;
    for line in ran
        .stderr
        .lines()
        .filter(|line| line.contains("Parsed_metadata_"))
    {
        if let Some((_, rest)) = line.split_once(" pts:") {
            pts = rest
                .split_whitespace()
                .next()
                .and_then(|n| n.parse::<i64>().ok());
        } else if let Some((_, score)) = line.split_once("lavfi.scene_score=")
            && let (Some(t), Ok(score)) = (pts.take(), score.trim().parse::<f64>())
        {
            samples.push((t as f64 / 1e6, score));
        }
    }
    if samples.len() != found.len() {
        return Err("could not match face observations to source timestamps".into());
    }
    // Scene scores arrive on stderr after the streaming workers have finished.
    // A subtle cut can pass the small grey image's jump test. Replay only in
    // that case and force the true boundaries through every interpolation span.
    let cuts: Vec<bool> = samples
        .iter()
        .map(|&(t, score)| t > from && score >= ANOTHER_SHOT)
        .collect();
    if cuts
        .iter()
        .zip(&boundaries)
        .any(|(&cut, &split)| cut && !split)
    {
        if cut_flags.is_some() {
            return Err("scene boundaries changed during analysis".into());
        }
        return sample(finder, path, shown, from, to, rate, Some(&cuts));
    }
    found.sort_by_key(|f| f.0);
    for ((_, mut faces), (t, score)) in found.into_iter().zip(samples) {
        for f in &mut faces {
            // from parts of the padded picture to parts of the picture itself
            (f.x, f.w) = (f.x * kx, f.w * kx);
            (f.y, f.h) = (f.y * ky, f.h * ky);
            for m in &mut f.marks {
                *m = (m.0 * kx, m.1 * ky);
            }
        }
        if score >= ANOTHER_SHOT && t > from {
            seen.cuts.push(t);
        }
        seen.looks.push(Look { t, faces });
    }
    seen.written = watcher.done();
    Ok(seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(x: f32, w: f32) -> Face {
        Face {
            score: 0.9,
            x,
            y: 0.3,
            w,
            h: w * 1.3,
            marks: [(x, 0.3); 5],
        }
    }

    #[test]
    fn people_who_hardly_move_are_the_same_whoever_is_named_first() {
        let (a, b) = (face(0.2, 0.1), face(0.6, 0.1));
        let (c, d) = (face(0.61, 0.104), face(0.2, 0.1));
        assert_eq!(
            same(&[a.clone(), b.clone()], &[c.clone(), d.clone()]),
            Some(vec![d, c])
        );
        assert_eq!(same(std::slice::from_ref(&a), &[face(0.23, 0.1)]), None);
        assert_eq!(same(std::slice::from_ref(&a), &[face(0.2, 0.13)]), None);
        assert_eq!(same(std::slice::from_ref(&a), &[]), None);
        let half = between(&a, &face(0.21, 0.12), 0.5);
        assert!((half.x - 0.205).abs() < 1e-6 && (half.w - 0.11).abs() < 1e-6);
    }
}
