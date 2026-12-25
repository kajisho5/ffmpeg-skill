//! The picture encoded in stretches that are kept. The next time only those are encoded in which something
//! changed: another word in a caption is a matter of seconds, however long the clip is. And several are encoded
//! at the same time, which uses the machine better than one encode does.
//!
//! A stretch ends where the source passes its next mark, not where the clip does: so a sentence taken out near
//! the beginning leaves all that follows as it is.

use super::graph::framed_as;
use super::render::{How, Shot, encode};
use super::source::{Source, by_clock};
use editing::camera::{Move, Path};
use editing::plan::{Plan, Window};
use ffskill::analysis::run_analysis;
use ffskill::cache;
use ffskill::runner::{ffmpeg_base, run_ffmpeg};
use ffskill::state::joined;
use senses::film::Strip;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Seconds of the source from one mark to the next.
const MARK: f64 = 10.0;
/// Less than this many frames are no stretch of their own.
const FEW: u64 = 12;

/// Where in the finished clip a stretch lies, and the pieces of the source it is.
#[derive(Debug, PartialEq)]
struct Stretch {
    from: u64,
    to: u64,
    pieces: Vec<(u64, u64)>,
}

fn stretches(pieces: &[(u64, u64)], mark: u64) -> Vec<Stretch> {
    let mut all: Vec<(u64, Stretch)> = vec![];
    let mut put = |x: u64, y: u64| {
        let long = y - x;
        match all.last_mut() {
            Some((m, s)) if *m == x / mark || s.to - s.from < FEW => {
                s.to += long;
                match s.pieces.last_mut() {
                    Some(p) if p.1 == x => p.1 = y,
                    _ => s.pieces.push((x, y)),
                }
            }
            last => {
                let from = last.map_or(0, |l| l.1.to);
                let one = Stretch {
                    from,
                    to: from + long,
                    pieces: vec![(x, y)],
                };
                all.push((x / mark, one));
            }
        }
    };
    for (x, y) in pieces {
        let mut at = *x;
        // cut where the clip is cut anyway; only what is longer than from mark to mark is divided
        while y - at > mark {
            let next = (at / mark + 1) * mark;
            put(at, next);
            at = next;
        }
        if at < *y {
            put(at, *y);
        }
    }
    all.into_iter().map(|a| a.1).collect()
}

/// The part of a way that lies between two frames, on a clock that begins there.
fn between(moves: &[Move], from: u64, to: u64) -> Vec<Move> {
    let inside = moves.iter().filter(|m| m.from < to && m.to > from);
    let inside = inside.map(|m| {
        let (a, b) = (m.from.max(from), m.to.min(to));
        let each = (m.x1 - m.x0) / (m.to - m.from) as f64;
        let x = |n: u64| m.x0 + each * (n - m.from) as f64;
        Move {
            from: a - from,
            to: b - from,
            x0: x(a),
            x1: if m.x0 == m.x1 { m.x0 } else { x(b) },
        }
    });
    inside.collect()
}

/// How many are encoded at the same time: an encoder has threads of its own, but not work for all of them.
fn at_once(frame: (u32, u32)) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    let large = (frame.0 as f64 * frame.1 as f64) / (1920.0 * 1080.0);
    let most = (4.0 / large.max(1.0)) as usize;
    (cores / 2 + 1).clamp(1, most.max(1))
}

/// The clip's picture, put together from stretches; None where it is better encoded in one go, or where one
/// could not be made: the one encode says why.
pub fn film(
    src: &Source,
    plan: &Plan,
    films: &[(Strip, (u32, u32))],
    how: &How,
    keep: bool,
    work: &str,
) -> Option<String> {
    let frame = &plan.frame;
    let mark = (MARK * src.rate.0 as f64 / src.rate.1 as f64).round() as u64;
    // such a stream is read from its beginning, or half a minute early, however little of it is wanted
    if by_clock(&src.meta) || frame.frames < mark / 2 {
        return None;
    }
    let all = stretches(&plan.pieces, mark.max(FEW));
    if all.len() < 2 {
        return None;
    }
    let moves = &plan.window.path.moves;
    let glides = moves.iter().any(|m| m.x0 != m.x1);
    let shelf = cache::Shelf::new(keep, work);
    let mut made = vec![];
    for (i, s) in all.iter().enumerate() {
        let window = Window {
            path: Path {
                moves: between(moves, s.from, s.to),
                ..Path::default()
            },
            ..plan.window.clone()
        };
        let size = (frame.width, frame.height);
        let shot = Shot {
            pieces: &s.pieces,
            window: framed_as(src.shown, &window, size, src, glides),
            frames: s.to - s.from,
        };
        let mut over = vec![];
        for (k, (strip, at)) in films.iter().enumerate() {
            let part = format!("{work}/part-{i}-{k}.mov");
            if strip.part(s.from, s.to, &part).ok()? {
                over.push((part, *at));
            }
        }
        let cmd = encode(src, &shot, &over, None, how, "");
        let parts: Vec<&str> = over.iter().map(|o| o.0.as_str()).collect();
        let name = shelf.name(&cmd, &src.path, &parts)?;
        made.push((cmd, name));
    }
    let next = AtomicUsize::new(0);
    let help = || {
        let mut fine = true;
        while let Some((cmd, name)) = made.get(next.fetch_add(1, Ordering::Relaxed)) {
            fine &= shelf.once(name, |to| {
                let mut cmd = cmd.clone();
                cmd.pop();
                cmd.extend(["-f", "mp4", to].map(String::from));
                run_analysis(cmd, false, false).code == 0
            });
            if !fine {
                next.store(made.len(), Ordering::Relaxed);
            }
        }
        fine
    };
    let fine = std::thread::scope(|s| {
        let helpers: Vec<_> = (1..at_once((frame.width, frame.height)).min(made.len()))
            .map(|_| s.spawn(help))
            .collect();
        helpers.into_iter().map(joined).fold(help(), |a, b| a && b)
    });
    if !fine {
        return None;
    }
    let to = format!("{work}/picture.mp4");
    let parts: Vec<String> = made.into_iter().map(|m| m.1).collect();
    let pictures = senses::splice::splice(&parts, &to).ok()?;
    shelf.tidy();
    (pictures == frame.frames).then_some(to)
}

/// The finished picture and the finished sound in one file, both as they are.
pub fn with_sound(film: &str, sound: Option<String>, output: &str) -> ffskill::runner::Output {
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), film.into()]);
    if let Some(s) = &sound {
        cmd.extend(["-i".into(), s.clone()]);
    }
    cmd.extend(["-map", "0:v:0"].map(String::from));
    if sound.is_some() {
        cmd.extend(["-map", "1:a:0"].map(String::from));
    }
    let rest = [
        "-c",
        "copy",
        "-map_metadata",
        "-1",
        "-movflags",
        "+faststart",
        output,
    ];
    cmd.extend(rest.map(String::from));
    run_ffmpeg(cmd, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole(all: &[Stretch]) -> Vec<(u64, u64)> {
        all.iter().flat_map(|s| s.pieces.clone()).collect()
    }

    #[test]
    fn a_piece_taken_out_early_leaves_the_later_stretches_as_they_are() {
        let pieces = [
            (0, 40),
            (50, 130),
            (310, 400),
            (420, 590),
            (640, 700),
            (905, 1100),
        ];
        let all = stretches(&pieces, 300);
        assert_eq!(whole(&all), pieces);
        let less = stretches(&pieces[1..], 300);
        let same = |s: &Stretch| s.pieces.clone();
        assert_eq!(
            all[1..].iter().map(same).collect::<Vec<_>>(),
            less[1..].iter().map(same).collect::<Vec<_>>()
        );
        assert_eq!(all.last().unwrap().to, 635);
        assert!(all.windows(2).all(|w| w[0].to == w[1].from));
    }

    #[test]
    fn a_long_piece_is_divided_at_the_marks_and_a_scrap_is_none_of_its_own() {
        let all = stretches(&[(100, 1000)], 300);
        let cut: Vec<_> = all.iter().map(|s| s.pieces[0]).collect();
        assert_eq!(cut, [(100, 300), (300, 600), (600, 900), (900, 1000)]);
        let all = stretches(&[(295, 1000)], 300);
        assert_eq!(all[0].pieces, [(295, 600)]);
        // what goes back in the source stays in its order
        let all = stretches(&[(600, 700), (0, 100)], 300);
        assert_eq!(whole(&all), [(600, 700), (0, 100)]);
    }

    #[test]
    fn a_part_of_a_way_goes_where_the_whole_does() {
        let hold = |from, to, x| Move {
            from,
            to,
            x0: x,
            x1: x,
        };
        let glide = Move {
            from: 50,
            to: 150,
            x0: 0.2,
            x1: 0.4,
        };
        let moves = [hold(0, 50, 0.2), glide, hold(150, 300, 0.4)];
        for (from, to) in [(0, 100), (100, 220), (60, 90), (150, 300)] {
            let part = between(&moves, from, to);
            for n in from..to {
                let (a, b) = (
                    editing::camera::at(&moves, n),
                    editing::camera::at(&part, n - from),
                );
                assert!((a - b).abs() < 1e-9, "{from}..{to} at {n}: {a} {b}");
            }
        }
    }
}
