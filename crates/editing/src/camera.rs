//! Where to point a narrower frame at a wider picture. The camera holds still as long as the face
//! is well inside, moves only when it has to, starts and stops gently, and jumps only where the
//! picture jumps anyway (at a cut).

use crate::facts::Face;

/// A stretch of the finished video, in frames, whose picture runs on without a cut, and the faces
/// seen in it: (frame, faces).
#[derive(Clone, Debug, Default)]
pub struct Shot {
    pub from: u64,
    pub to: u64,
    pub seen: Vec<(u64, Vec<Face>)>,
    /// A same-shot observation outside a very short trim can guide placement only.
    pub borrowed: bool,
    /// Where somebody put the frame's middle by hand: nothing is followed.
    pub held: Option<f64>,
    /// About where the person to follow stands, when it is not the one who fills most of the picture.
    pub who: Option<f64>,
}

/// From one frame to another the frame's left edge goes from `x0` to `x1`, in parts of the
/// picture's width. A hold has both the same.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub from: u64,
    pub to: u64,
    pub x0: f64,
    pub x1: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Path {
    pub moves: Vec<Move>,
    /// Of the moments looked at: how many had a face, and in how many it is wholly in the frame.
    pub looked: usize,
    pub with_face: usize,
    pub in_frame: usize,
    /// In how many somebody else, about as near to the camera, is left of the frame and right of it.
    pub beside: (usize, usize),
    /// Half-open intervals on the shot grid, describing evidence for the plan.
    pub coverage: Vec<(u64, u64, &'static str)>,
}

impl Path {
    /// The side on which somebody else is most of the time, whom nobody sees.
    pub fn left_out(&self) -> Option<&'static str> {
        let (left, right) = self.beside;
        let often = left.max(right);
        (often >= 5 && 2 * often > self.with_face).then_some(if left > right {
            "left"
        } else {
            "right"
        })
    }
}

type Track = Vec<(usize, Face)>;

// Predict from up to three previous steps. Time is on the source frame grid,
// so extra observations at a cut do not shorten the allowed gap.
fn distance(shot: &Shot, track: &Track, i: usize, f: &Face, rate: f64) -> Option<f32> {
    let (j, last) = track.last()?;
    let dt = shot.seen[i].0 - shot.seen[*j].0;
    if dt as f64 > 1.6 * rate || (i > j + 1 && !(0.6..=1.7).contains(&(f.w / last.w))) {
        return None;
    }
    let (k, old) = &track[track.len().saturating_sub(4)];
    let span = shot.seen[*j].0 - shot.seen[*k].0;
    let scale = if span > 0 {
        (dt as f32 / span as f32).min(3.)
    } else {
        0.
    };
    let dx = (last.cx() - old.cx()) * scale;
    let dy = (last.cy() - old.cy()) * scale;
    let d = ((last.cx() + dx - f.cx()) / last.w.max(f.w))
        .hypot((last.cy() + dy - f.cy()) / last.h.max(f.h));
    (d < 1.2).then_some(d)
}

struct Followed {
    faces: Vec<(u64, Option<Face>)>,
    ambiguous: Vec<bool>,
}

fn followed(shot: &Shot, rate: f64) -> Followed {
    let mut tracks: Vec<Track> = vec![];
    let mut ambiguous = vec![false; shot.seen.len()];
    for (i, (_, faces)) in shot.seen.iter().enumerate() {
        // Match both ways before extending any track. Two plausible returns
        // or a near tie in a crossing cannot be settled by detection order.
        let mut pairs = vec![];
        for (k, track) in tracks.iter().enumerate() {
            for (j, face) in faces.iter().enumerate() {
                if let Some(d) = distance(shot, track, i, face, rate) {
                    pairs.push((k, j, d));
                }
            }
        }
        let gone = |t: &Track| t.last().is_some_and(|(last, _)| i > last + 1);
        let gaps: Vec<bool> = tracks.iter().map(gone).collect();
        let mut new = vec![];
        for (j, face) in faces.iter().enumerate() {
            let best = pairs
                .iter()
                .filter(|p| p.1 == j)
                .min_by(|a, b| a.2.total_cmp(&b.2));
            let Some(&(k, _, d)) = best else {
                new.push(vec![(i, face.clone())]);
                continue;
            };
            // after a gap the place is only foretold: another face has to be clearly further from it
            let apart = if gaps[k] { 0.5 } else { 0.2 };
            // The best track belongs to a much closer current face. The
            // newcomer gets a separate track regardless of detection order.
            if pairs
                .iter()
                .any(|&(a, b, e)| a == k && b != j && e + apart < d)
            {
                new.push(vec![(i, face.clone())]);
                continue;
            }
            if pairs
                .iter()
                .any(|&(a, b, e)| ((a == k) != (b == j)) && e <= d + apart)
            {
                ambiguous[i] = true;
                continue;
            }
            tracks[k].push((i, face.clone()));
        }
        tracks.extend(new);
    }
    // a lamp or a wet road is taken for a face now and then, but not twice at the same place
    let looks = shot.seen.len();
    if shot.who.is_none() && looks >= 5 {
        tracks.retain(|t| t.len() >= (looks / 10).max(2));
    }
    let weight =
        |t: &Vec<(usize, Face)>| -> f32 { t.iter().map(|(_, f)| f.w * f.h * f.score).sum() };
    let main = match shot.who {
        Some(x) => tracks.into_iter().min_by(|a, b| {
            let apart = |t: &Vec<(usize, Face)>| {
                t.iter()
                    .map(|(_, f)| (f.cx() as f64 - x).abs())
                    .fold(f64::INFINITY, f64::min)
            };
            apart(a).total_cmp(&apart(b))
        }),
        None => tracks
            .into_iter()
            .max_by(|a, b| weight(a).total_cmp(&weight(b))),
    };
    let mut out: Vec<(u64, Option<Face>)> = shot.seen.iter().map(|(n, _)| (*n, None)).collect();
    for (i, f) in main.into_iter().flatten() {
        out[i].1 = Some(f);
    }
    Followed {
        faces: out,
        ambiguous,
    }
}

/// The way through `room` (for each moment the lowest and highest place allowed) that changes as
/// little as it can: a string pulled tight between the walls.
fn tight(room: &[(f64, f64)], start: f64) -> Vec<f64> {
    let n = room.len();
    let mut path = vec![start.clamp(room[0].0, room[0].1)];
    while path.len() < n {
        let (i, y) = (path.len() - 1, path[path.len() - 1]);
        // the steepest and flattest straight lines from here that stay between the walls
        let (mut low, mut high) = (f64::NEG_INFINITY, f64::INFINITY);
        let (mut at_low, mut at_high) = (i + 1, i + 1);
        let mut turn = None;
        for (j, (lo, hi)) in room.iter().enumerate().skip(i + 1) {
            let d = (j - i) as f64;
            let (a, b) = ((lo - y) / d, (hi - y) / d);
            if a > high {
                turn = Some((at_high, high));
                break;
            }
            if b < low {
                turn = Some((at_low, low));
                break;
            }
            if a >= low {
                (low, at_low) = (a, j);
            }
            if b <= high {
                (high, at_high) = (b, j);
            }
        }
        // nothing in the way: level if level is allowed, else as level as allowed
        let (to, slope) = turn.unwrap_or_else(|| {
            let s = 0f64.clamp(low, high);
            let to = if s == low {
                at_low
            } else if s == high {
                at_high
            } else {
                n - 1
            };
            (to, s)
        });
        for j in i + 1..=to {
            path.push(y + slope * (j - i) as f64);
        }
    }
    path
}

/// Plan the frame's way. `wide`: the frame's width in parts of the picture's. `rate`: frames per
/// second.
pub fn plan(shots: &[Shot], wide: f64, rate: f64) -> Path {
    let middle = (1.0 - wide) / 2.0;
    let last = 1.0 - wide;
    let mut path = Path::default();
    let mut place = middle;
    let mut known = false;
    for shot in shots {
        let Followed {
            faces: seen,
            ambiguous,
        } = followed(shot, rate);
        let mut lost = false;
        let mut tracked = false;
        let mut record = |a, b, status| {
            if a >= b {
                return;
            }
            match path.coverage.last_mut() {
                Some((_, end, same)) if *end == a && *same == status => *end = b,
                _ => path.coverage.push((a, b, status)),
            }
        };
        record(
            shot.from,
            seen.first().map_or(shot.to, |s| s.0),
            if shot.held.is_some() {
                "manual"
            } else if shot.borrowed {
                "fallback"
            } else {
                "unmeasured"
            },
        );
        for (i, (at, face)) in seen.iter().enumerate() {
            let state = if shot.held.is_some() {
                "manual"
            } else if shot.borrowed {
                "fallback"
            } else if face.is_some() {
                let state = if lost && tracked {
                    "reacquired"
                } else {
                    "visible"
                };
                tracked = true;
                lost = false;
                state
            } else {
                lost = true;
                if ambiguous[i] { "ambiguous" } else { "lost" }
            };
            record(*at, seen.get(i + 1).map_or(shot.to, |s| s.0), state);
        }
        let faces: Vec<(u64, &Face)> = seen
            .iter()
            .filter_map(|(n, f)| Some((*n, f.as_ref()?)))
            .collect();
        if !shot.borrowed {
            path.looked += seen.len();
            path.with_face += faces.len();
        }
        let still = |x: f64| Move {
            from: shot.from,
            to: shot.to,
            x0: x,
            x1: x,
        };
        if let Some(middle) = shot.held {
            place = (middle - wide / 2.0).clamp(0.0, last);
            path.moves.push(still(place));
            known = true;
        } else if faces.is_empty() {
            // a short look away keeps the frame where it was; a longer one shows the middle
            if !known || (shot.to - shot.from) as f64 / rate > 2.5 {
                place = middle;
            }
            path.moves.push(still(place));
        } else {
            known = true;
            follow(&mut path, &mut place, shot, &faces, wide, rate);
        }
        if shot.borrowed {
            continue;
        }
        for (n, f) in &faces {
            let x = at(&path.moves, *n);
            if f.x as f64 >= x - 0.002 && (f.x + f.w) as f64 <= x + wide + 0.002 {
                path.in_frame += 1;
            }
            let there = shot.seen.iter().find(|s| s.0 == *n);
            let others = there.iter().flat_map(|s| &s.1);
            for o in others.filter(|o| o.w > 0.55 * f.w && (o.cx() - f.cx()).abs() > f.w) {
                if (o.cx() as f64) < x {
                    path.beside.0 += 1;
                } else if o.cx() as f64 > x + wide {
                    path.beside.1 += 1;
                }
            }
        }
    }
    path
}

/// One shot with a face in it: still if the face stays well inside, else after it.
fn follow(
    path: &mut Path,
    place: &mut f64,
    shot: &Shot,
    faces: &[(u64, &Face)],
    wide: f64,
    rate: f64,
) {
    let last = 1.0 - wide;
    let ideal = |f: &Face| (f.cx() as f64 - wide / 2.0).clamp(0.0, last);
    // the face may wander this far from the middle of the frame before the camera follows
    let room: Vec<(f64, f64)> = faces
        .iter()
        .map(|(_, f)| {
            let slack = (0.16 * wide).min(((wide - f.w as f64) / 2.0 - 0.03 * wide).max(0.0));
            let x = f.cx() as f64 - wide / 2.0;
            ((x - slack).clamp(0.0, last), (x + slack).clamp(0.0, last))
        })
        .collect();
    let mut centres: Vec<f64> = faces.iter().map(|(_, f)| ideal(f)).collect();
    centres.sort_by(f64::total_cmp);
    let typical = centres[centres.len() / 2];
    let (lo, hi) = room
        .iter()
        .fold((0f64, last), |a, r| (a.0.max(r.0), a.1.min(r.1)));
    if lo <= hi {
        *place = typical.clamp(lo, hi);
        path.moves.push(Move {
            from: shot.from,
            to: shot.to,
            x0: *place,
            x1: *place,
        });
        return;
    }
    let first: Vec<f64> = faces
        .iter()
        .take(((rate / 2.0) as usize).max(1))
        .map(|(_, f)| ideal(f))
        .collect();
    let way = tight(&room, first.iter().sum::<f64>() / first.len() as f64);
    let frames: Vec<u64> = faces.iter().map(|f| f.0).collect();
    *place = glide(&mut path.moves, shot, &frames, &way, rate);
}

/// Turn a way with corners into moves: smoothed over 0.6 s, then as few straight pieces as follow it
/// within a hair. Returns where it ends.
fn glide(moves: &mut Vec<Move>, shot: &Shot, frames: &[u64], way: &[f64], rate: f64) -> f64 {
    let n = (shot.to - shot.from) as usize;
    let value = |f: u64| -> f64 {
        let i = frames.partition_point(|x| *x <= f);
        if i == 0 {
            return way[0];
        }
        if i == frames.len() {
            return way[i - 1];
        }
        let (a, b) = (frames[i - 1], frames[i]);
        way[i - 1] + (way[i] - way[i - 1]) * (f - a) as f64 / (b - a) as f64
    };
    let raw: Vec<f64> = (0..n).map(|i| value(shot.from + i as u64)).collect();
    let r = (0.3 * rate) as usize;
    let mut smooth: Vec<f64> = (0..n)
        .map(|i| {
            let (a, b) = (i.saturating_sub(r), (i + r + 1).min(n));
            raw[a..b].iter().sum::<f64>() / (b - a) as f64
        })
        .collect();
    // A pan may cover at most one picture width per second. A cut starts
    // a fresh path, so a jump at its boundary is still instantaneous.
    let step = 1.0 / rate;
    for k in 1..n {
        smooth[k] = smooth[k].clamp(smooth[k - 1] - step, smooth[k - 1] + step);
    }
    let mut i = 0;
    while i < n {
        let mut to = (i + 1).min(n - 1);
        // as far as one straight piece stays within a thousandth of the picture
        while to + 1 < n {
            let next = to + 1;
            let line = |k: usize| {
                smooth[i] + (smooth[next] - smooth[i]) * (k - i) as f64 / (next - i) as f64
            };
            if (i..=next)
                .step_by(((next - i) / 16).max(1))
                .any(|k| (line(k) - smooth[k]).abs() > 0.001)
            {
                break;
            }
            to = next;
        }
        let end = if to + 1 >= n { n } else { to };
        moves.push(Move {
            from: shot.from + i as u64,
            to: shot.from + end.max(i + 1) as u64,
            x0: smooth[i],
            x1: smooth[to],
        });
        i = end.max(i + 1);
    }
    smooth[n - 1]
}

/// Where the frame is at `frame`.
pub fn at(moves: &[Move], frame: u64) -> f64 {
    let Some(m) = moves
        .iter()
        .find(|m| m.from <= frame && frame < m.to)
        .or(moves.last())
    else {
        return 0.0;
    };
    if m.to <= m.from + 1 {
        return m.x0;
    }
    m.x0 + (m.x1 - m.x0) * (frame.min(m.to) - m.from) as f64 / (m.to - m.from) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(cx: f32, w: f32) -> Face {
        Face {
            score: 0.9,
            x: cx - w / 2.0,
            y: 0.2,
            w,
            h: w * 1.7,
            marks: [(0.0, 0.0); 5],
        }
    }

    fn shot(from: u64, to: u64, centre: impl Fn(u64) -> Option<f32>) -> Shot {
        Shot {
            from,
            to,
            seen: (from..to)
                .step_by(6)
                .map(|n| (n, centre(n).map(|c| face(c, 0.1)).into_iter().collect()))
                .collect(),
            ..Shot::default()
        }
    }

    const WIDE: f64 = 0.31640625;

    #[test]
    fn a_unique_return_can_bridge_a_gap_but_not_a_pair_or_a_long_absence() {
        let mut s = shot(0, 150, |n| {
            (!(60..=90).contains(&n)).then_some(0.2 + n as f32 / 240.)
        });
        let p = plan(&[s.clone()], WIDE, 30.);
        assert_eq!(p.with_face, 19);
        assert!(p.coverage.contains(&(96, 102, "reacquired")));
        s.seen[16].1.push(face(0.61, 0.1));
        let a = plan(&[s.clone()], WIDE, 30.);
        assert!(a.coverage.contains(&(96, 102, "ambiguous")));
        s.seen[16].1.pop();
        assert!(plan(&[s], WIDE, 15.).with_face < 19);
    }

    #[test]
    fn a_face_that_returns_is_followed_again_past_another_who_is_clearly_further() {
        let each = [(0.52, "reacquired", 19), (0.57, "ambiguous", 10)];
        for ((other, state, seen), at) in each.into_iter().flat_map(|e| [(e, 0), (e, 1)]) {
            let mut s = shot(0, 150, |n| {
                (!(60..=90).contains(&n)).then_some(0.2 + n as f32 / 240.)
            });
            s.seen[16].1.insert(at, face(other, 0.1));
            let p = plan(&[s], WIDE, 30.);
            assert!(p.coverage.contains(&(96, 102, state)), "{:?}", p.coverage);
            assert!(p.with_face >= seen, "{}", p.with_face);
        }
    }

    #[test]
    fn a_walker_at_one_picture_a_second_is_followed() {
        let mut s = shot(0, 12, |_| None);
        s.seen = (0..12)
            .map(|n| (n, vec![face(0.2 + 0.05 * n as f32, 0.1)]))
            .collect();
        let p = plan(&[s], WIDE, 1.0);
        assert!(
            p.moves.iter().all(|m| m.x0.is_finite() && m.x1.is_finite()),
            "{p:?}"
        );
        assert_eq!(p.in_frame, p.with_face);
    }

    #[test]
    fn manual_position_with_no_samples_is_not_mistaken_for_a_lost_track() {
        let mut s = Shot {
            to: 50,
            ..Shot::default()
        };
        assert_eq!(
            plan(&[s.clone()], WIDE, 25.).coverage,
            [(0, 50, "unmeasured")]
        );
        s.held = Some(0.3);
        assert_eq!(plan(&[s], WIDE, 25.).coverage, [(0, 50, "manual")]);
    }

    #[test]
    fn a_borrowed_face_only_guides_placement() {
        let mut short = shot(0, 2, |_| Some(0.8));
        short.borrowed = true;
        short.seen[0].0 = 1;
        let p = plan(&[short], WIDE, 25.);
        assert!(p.moves[0].x0 > 0.5);
        assert_eq!(p.coverage, [(0, 2, "fallback")]);
        assert_eq!((p.looked, p.with_face, p.in_frame), (0, 0, 0));
    }

    #[test]
    fn a_larger_newcomer_next_to_a_live_track_can_be_selected() {
        for reverse in [true, false] {
            let mut s = shot(0, 60, |_| Some(0.3));
            for (_, faces) in s.seen.iter_mut().skip(1) {
                faces.push(face(0.49, 0.2));
                if reverse {
                    faces.reverse();
                }
            }
            let p = plan(&[s], WIDE, 30.);
            assert_eq!(p.with_face, 9);
            assert!((p.moves[0].x0 + WIDE / 2. - 0.49).abs() < 0.01);
        }
    }

    #[test]
    fn a_talker_who_sways_gets_a_still_camera() {
        let s = shot(0, 300, |n| Some(0.6 + 0.02 * (n as f32 / 20.0).sin()));
        let p = plan(&[s], WIDE, 30.0);
        assert_eq!(p.moves.len(), 1);
        assert_eq!(p.moves[0].x0, p.moves[0].x1);
        assert!((p.moves[0].x0 + WIDE / 2.0 - 0.6).abs() < 0.02);
        assert_eq!((p.with_face, p.in_frame), (50, 50));
    }

    #[test]
    fn a_walker_is_followed_and_never_lost() {
        let s = shot(0, 300, |n| Some(0.2 + 0.6 * n as f32 / 300.0));
        let p = plan(&[s], WIDE, 30.0);
        assert!(p.moves.len() > 1 && p.in_frame == p.with_face, "{p:?}");
        // the pieces join, and no frame jumps
        for w in p.moves.windows(2) {
            assert_eq!(w[0].to, w[1].from);
        }
        let steps = (1..300).map(|n| (at(&p.moves, n) - at(&p.moves, n - 1)).abs());
        assert!(steps.fold(0.0, f64::max) < 0.006);
        assert_eq!((p.moves[0].from, p.moves[p.moves.len() - 1].to), (0, 300));
    }

    #[test]
    fn a_new_shot_may_jump_and_an_empty_one_keeps_still() {
        let shots = [
            shot(0, 60, |_| Some(0.2)),
            shot(60, 90, |_| None),
            shot(90, 150, |_| Some(0.8)),
            shot(150, 300, |_| None),
        ];
        let p = plan(&shots, WIDE, 30.0);
        let x: Vec<f64> = p.moves.iter().map(|m| m.x0).collect();
        assert_eq!(p.moves.len(), 4);
        assert!(
            x[0] < 0.1 && x[1] == x[0] && x[2] > 0.6 && (x[3] - (1.0 - WIDE) / 2.0).abs() < 1e-9
        );
    }

    #[test]
    fn a_hand_or_a_choice_comes_before_the_biggest_face() {
        let mut two = shot(0, 90, |_| Some(0.25));
        for (_, faces) in &mut two.seen {
            faces.push(face(0.75, 0.2));
        }
        let big = plan(&[two.clone()], WIDE, 30.0).moves[0].x0 + WIDE / 2.0;
        two.who = Some(0.2);
        let asked = plan(&[two.clone()], WIDE, 30.0).moves[0].x0 + WIDE / 2.0;
        assert_eq!(plan(&[two.clone()], WIDE, 30.0).left_out(), Some("right"));
        two.held = Some(0.5);
        let put = plan(&[two], WIDE, 30.0).moves[0].x0 + WIDE / 2.0;
        assert!(
            (big - 0.75).abs() < 0.01 && (asked - 0.25).abs() < 0.01 && (put - 0.5).abs() < 1e-9
        );
    }

    #[test]
    fn a_face_seen_once_is_none() {
        let p = plan(&[shot(0, 180, |n| (n == 60).then_some(0.9))], WIDE, 30.0);
        assert!((p.moves[0].x0 - (1.0 - WIDE) / 2.0).abs() < 1e-9);
        // in a moment as short as that it may be all there is to see
        let p = plan(&[shot(0, 12, |n| (n == 6).then_some(0.9))], WIDE, 30.0);
        assert!(p.moves[0].x0 > 0.6);
    }

    #[test]
    fn a_passer_by_does_not_take_the_camera() {
        let mut s = shot(0, 300, |_| Some(0.3));
        for (i, (_, faces)) in s.seen.iter_mut().enumerate() {
            if (10..20).contains(&i) {
                faces.push(face(0.9, 0.04));
            }
        }
        let p = plan(&[s], WIDE, 30.0);
        assert_eq!(p.moves.len(), 1);
        assert!((p.moves[0].x0 + WIDE / 2.0 - 0.3).abs() < 0.01);
    }
}
