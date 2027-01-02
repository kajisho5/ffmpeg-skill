//! Who is in the picture from when to when, and what has to be covered so that no face of theirs is seen.
//! A face that is lost for a moment stays covered: what is not known is hidden.

use editing::facts::{Face, Look};

/// Away for longer, somebody who comes back is counted as somebody else.
const LOST: f64 = 0.35;
/// A face that is found again after so long is covered all the way in between.
const BRIDGE: f64 = 2.0;
/// Seconds that are covered before a face is found first and after it is found last.
const BEFORE: f64 = 0.25;
const AFTER: f64 = 0.5;
/// Cells of the mask across the longer side of the picture.
const CELLS: f64 = 96.0;
/// Of two faces near each other each is the one it was where the other is farther from it by twice as much and
/// so many of its own sizes.
const CLEAR: f32 = 0.3;
/// Of its own sizes, how far a face gets in a second: two can have changed places since the last picture.
const QUICK: f64 = 7.5;
/// The least half of what is covered, in cells: less could fall between two of them.
const LEAST: f64 = 1.3;

/// One face for as long as it is surely the same one.
#[derive(Clone, Debug)]
pub struct Person {
    /// From 1, in the order they come.
    pub number: usize,
    pub seen: Vec<(f64, Face)>,
    /// The shot it is in, from and to.
    pub shot: (f64, f64),
}

impl Person {
    pub fn from(&self) -> f64 {
        self.seen[0].0
    }
    pub fn to(&self) -> f64 {
        self.seen[self.seen.len() - 1].0
    }
    /// The moment it is seen best: large and sure.
    pub fn best(&self) -> &(f64, Face) {
        let worth = |f: &Face| f.w * f.h * f.score * f.score;
        let best = self
            .seen
            .iter()
            .max_by(|a, b| worth(&a.1).total_cmp(&worth(&b.1)));
        best.expect("somebody was seen at least once")
    }
}

struct Open {
    seen: Vec<(f64, Face)>,
    shot: usize,
    /// Another face was so near that the two may have been mixed up.
    near: bool,
}

/// How far apart two faces are, in their own sizes.
fn distance(a: &Face, b: &Face) -> f32 {
    ((a.cx() - b.cx()) / a.w.max(1e-6)).hypot((a.cy() - b.cy()) / a.h.max(1e-6))
}

/// The same, and None where they are not the same one.
fn apart(a: &Face, b: &Face) -> Option<f32> {
    let size = (a.w * a.h).sqrt().max(1e-6);
    let grown = ((b.w * b.h).sqrt() / size).max(1e-6);
    let far = distance(a, b);
    (far < 0.9 && (0.5..2.0).contains(&grown)).then_some(far)
}

/// Whether nothing was found elsewhere. Without the marks in the faces, which are not kept from one call to the next:
/// the same file must give the same numbers each time.
fn same_places(a: &[Face], b: &[Face]) -> bool {
    let place = |f: &Face| [f.x, f.y, f.w, f.h, f.score];
    a.iter().map(place).eq(b.iter().map(place))
}

/// The two stand so close that one may be taken for the other.
fn touch(a: &Face, b: &Face) -> bool {
    (a.cx() - b.cx()).abs() < 0.6 * (a.w + b.w) / 2.0
        && (a.cy() - b.cy()).abs() < 0.6 * (a.h + b.h) / 2.0
}

/// Where a new shot begins. FFmpeg takes the second picture of a file for one wherever something moves, as it
/// has nothing to compare the first change with; where the same faces go on it is none.
pub fn shots(seen: &editing::facts::Seen) -> Vec<f64> {
    let mut cuts = seen.cuts.clone();
    if let [first, second, ..] = &seen.looks[..] {
        let goes_on = |f: &Face| second.faces.iter().any(|g| apart(f, g).is_some());
        if !first.faces.is_empty() && first.faces.iter().all(goes_on) {
            cuts.retain(|c| (c - second.t).abs() > 1e-6);
        }
    }
    cuts
}

/// A picture is shown until the next one comes, which in an uneven recording may be seconds later: what was seen
/// in it is seen all that time.
pub fn lasting(looks: &[Look], end: f64) -> Vec<Look> {
    const STEP: f64 = 0.2;
    let mut out = vec![];
    for (i, l) in looks.iter().enumerate() {
        out.push(l.clone());
        let next = looks.get(i + 1).map_or(end, |n| n.t);
        let more = ((next - l.t) / STEP - 0.25).ceil().max(1.0) as usize;
        out.extend((1..more).map(|n| Look {
            t: l.t + n as f64 * STEP,
            faces: l.faces.clone(),
        }));
    }
    out
}

/// The numbers of people who were counted before stay theirs; whoever is new comes behind them.
pub fn renumbered(before: &[Person], mut now: Vec<Person>) -> Vec<Person> {
    let mut next = before.iter().map(|p| p.number).max().unwrap_or(0);
    let together = |a: &Person, b: &Person| {
        let mut with = b.seen.iter().peekable();
        let mut n = 0;
        for (t, f) in &a.seen {
            while with.next_if(|w| w.0 < t - 1e-6).is_some() {}
            n += with
                .peek()
                .is_some_and(|w| (w.0 - t).abs() < 1e-6 && w.1.overlap(f) > 0.5)
                as usize;
        }
        n
    };
    let mut theirs = vec![None; now.len()];
    for b in before {
        let free = (0..now.len()).filter(|i| theirs[*i].is_none());
        let best = free
            .map(|i| (together(b, &now[i]), i))
            .max_by_key(|m| (m.0, usize::MAX - m.1));
        if let Some((_, i)) = best.filter(|m| m.0 > 0) {
            theirs[i] = Some(b.number);
        }
    }
    for (p, number) in now.iter_mut().zip(theirs) {
        p.number = number.unwrap_or_else(|| {
            next += 1;
            next
        });
    }
    now.sort_by_key(|p| p.number);
    now
}

/// Everybody who is seen, each number one face that is surely the same. `cuts`: where a new shot begins.
pub fn people(looks: &[Look], cuts: &[f64], end: f64) -> Vec<Person> {
    let shot_of = |t: f64| cuts.partition_point(|c| *c <= t + 1e-6);
    let mut open: Vec<Open> = vec![];
    let mut done: Vec<Open> = vec![];
    let mut last: Option<&Look> = None; // the picture before this one, when it came
    for l in looks {
        // one that stays is the same picture again
        let moved = last.is_none_or(|p| !same_places(&p.faces, &l.faces));
        let since = last.map_or(0.0, |p| l.t - p.t);
        let clear = CLEAR.max((QUICK * since) as f32);
        if moved {
            last = Some(l);
        }
        let shot = shot_of(l.t);
        let over = |o: &Open| o.shot != shot || l.t - o.seen[o.seen.len() - 1].0 > LOST;
        done.extend(open.extract_if(.., |o| over(o)));
        let crowd: Vec<bool> = l
            .faces
            .iter()
            .enumerate()
            .map(|(i, f)| {
                l.faces
                    .iter()
                    .enumerate()
                    .any(|(j, g)| i != j && touch(f, g))
            })
            .collect();
        let mut pairs: Vec<(f32, usize, usize)> = vec![];
        // farther away than anybody gets from one picture to the next, but not in the time between these two
        let mut all: Vec<(f32, usize, usize)> = vec![];
        for (i, o) in open.iter().enumerate() {
            for (j, f) in l.faces.iter().enumerate() {
                all.push((distance(&o.seen[o.seen.len() - 1].1, f), i, j));
                if let Some(d) = apart(&o.seen[o.seen.len() - 1].1, f) {
                    pairs.push((d, i, j));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        // which face goes on with whom, whether there is another it could be, and whether it may well be that one
        let mut with = vec![None; l.faces.len()];
        let mut taken = vec![false; open.len()];
        for &(d, i, j) in &pairs {
            let rival = |p: &&(f32, usize, usize)| (p.2 == j) != (p.1 == i);
            if with[j].is_none() && !taken[i] {
                let doubt = moved && all.iter().filter(rival).any(|r| r.0 < 2.0 * d + clear);
                with[j] = Some((i, pairs.iter().any(|p| rival(&p)), doubt));
                taken[i] = true;
            }
        }
        let mut new = vec![];
        let mut over = vec![];
        for (j, f) in l.faces.iter().enumerate() {
            let near = crowd[j] || with[j].is_some_and(|w| w.1);
            match with[j] {
                // in a crowd, or out of it again, or not surely the same: whoever it is now has a number of their own
                Some((i, _, false)) if open[i].near == near => open[i].seen.push((l.t, f.clone())),
                other => {
                    // it goes on under the new number, so nobody is compared with the old one again
                    over.extend(other.map(|w| w.0));
                    new.push(Open {
                        seen: vec![(l.t, f.clone())],
                        shot,
                        near,
                    });
                }
            }
        }
        let mut n = 0..;
        done.extend(open.extract_if(.., |_| n.next().is_some_and(|i| over.contains(&i))));
        open.extend(new);
    }
    done.extend(open);
    done.sort_by(|a, b| {
        let key = |o: &Open| (o.seen[0].0, o.seen[0].1.x);
        let (a, b) = (key(a), key(b));
        a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
    });
    let shot = |n: usize| {
        let from = n.checked_sub(1).map_or(f64::NEG_INFINITY, |n| cuts[n]);
        (from, cuts.get(n).copied().unwrap_or(end))
    };
    let number = |(i, o): (usize, Open)| Person {
        number: i + 1,
        shot: shot(o.shot),
        seen: o.seen,
    };
    done.into_iter().enumerate().map(number).collect()
}

/// A place in the picture that is covered, in parts of it: its middle, and half its width and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Spot {
    /// The whole head: what is found reaches from the brows to the chin.
    fn of(f: &Face) -> Spot {
        Spot {
            x: f.cx(),
            y: f.cy() - 0.06 * f.h,
            w: 0.72 * f.w,
            h: 0.8 * f.h,
        }
    }
    fn to(&self, o: &Spot, k: f32) -> Spot {
        let to = |a: f32, b: f32| a + (b - a) * k;
        Spot {
            x: to(self.x, o.x),
            y: to(self.y, o.y),
            w: to(self.w, o.w),
            h: to(self.h, o.h),
        }
    }
    fn grown(&self, k: f32) -> Spot {
        Spot {
            w: self.w * k,
            h: self.h * k,
            ..*self
        }
    }
    /// It is leaving the picture, or coming into it.
    fn at_edge(&self) -> bool {
        self.x - self.w < 0.01
            || self.x + self.w > 0.99
            || self.y - self.h < 0.01
            || self.y + self.h > 0.99
    }
}

/// What is covered from one moment to another: a spot on its way. Times and places, the first to the last.
pub struct Cover {
    way: Vec<(f64, Spot)>,
}

impl Cover {
    fn at(&self, t: f64) -> Option<Spot> {
        let (first, last) = (self.way.first()?, self.way.last()?);
        if t < first.0 || t > last.0 {
            return None;
        }
        let n = self.way.partition_point(|w| w.0 <= t);
        let Some(next) = self.way.get(n) else {
            return Some(last.1);
        };
        let here = &self.way[n - 1];
        let k = (t - here.0) / (next.0 - here.0).max(1e-9);
        Some(here.1.to(&next.1, k as f32))
    }
}

/// What is covered, and the moments in which a face was lost and may have been seen: from and to.
pub struct Hidden {
    pub covers: Vec<Cover>,
    pub unsure: Vec<(f64, f64)>,
}

/// Cover these people.
pub fn hide(people: &[&Person], end: f64) -> Hidden {
    let mut covers = vec![];
    let mut unsure = vec![];
    let mut follows: Vec<bool> = vec![false; people.len()];
    let mut goes_on: Vec<bool> = vec![false; people.len()];
    for (i, a) in people.iter().enumerate() {
        // the next one in the same place of the same shot: the same face, found again
        let (t, was) = &a.seen[a.seen.len() - 1];
        let next = people.iter().enumerate().filter(|(j, b)| {
            let gap = b.from() - t;
            !follows[*j] && b.shot == a.shot && gap > 0.0 && gap <= BRIDGE && {
                let now = &b.seen[0].1;
                let far = ((was.cx() - now.cx()) / was.w).hypot((was.cy() - now.cy()) / was.h);
                far < 1.0 + 2.0 * gap as f32
            }
        });
        let next = next.min_by(|(_, a), (_, b)| a.from().total_cmp(&b.from()));
        if let Some((j, b)) = next {
            (goes_on[i], follows[j]) = (true, true);
            let (one, other) = (Spot::of(was), Spot::of(&b.seen[0].1));
            covers.push(Cover {
                way: vec![(*t, one.grown(1.2)), (b.from(), other.grown(1.2))],
            });
            if b.from() - t > LOST {
                unsure.push((*t, b.from()));
            }
        }
    }
    for (i, p) in people.iter().enumerate() {
        let mut way: Vec<(f64, Spot)> = p.seen.iter().map(|(t, f)| (*t, Spot::of(f))).collect();
        let (first, last) = (way[0], way[way.len() - 1]);
        let from = (first.0 - BEFORE).max(p.shot.0);
        let to = (last.0 + AFTER).min(p.shot.1);
        if from < first.0 {
            way.insert(0, (from, first.1.grown(1.15)));
        }
        if to > last.0 {
            way.push((to, last.1.grown(1.25)));
        }
        covers.push(Cover { way });
        // it was there and then it was not, in the middle of the picture
        let begins = first.0 - p.shot.0.max(0.0) > BEFORE && !follows[i] && !first.1.at_edge();
        if begins {
            unsure.push((from, first.0));
        }
        let ends = p.shot.1.min(end) - last.0 > AFTER && !goes_on[i] && !last.1.at_edge();
        if ends {
            unsure.push((last.0, to));
        }
    }
    unsure.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut joined: Vec<(f64, f64)> = vec![];
    for u in unsure {
        match joined.last_mut() {
            Some(j) if u.0 <= j.1 + 0.5 => j.1 = j.1.max(u.1),
            _ => joined.push(u),
        }
    }
    Hidden {
        covers,
        unsure: joined,
    }
}

/// The size of the mask for a picture of `w` x `h`.
pub fn cells(w: i64, h: i64) -> (usize, usize) {
    let k = CELLS / w.max(h) as f64;
    let side = |n: i64| ((n as f64 * k).round() as usize).max(2);
    (side(w), side(h))
}

/// The mask from `from` to `to`: each cell says how deep inside what is covered its middle is, 128 on
/// the edge. Blown up to the picture's size and cut at 128 that is a smooth outline.
pub fn mask(covers: &[Cover], (from, to): (f64, f64), (w, h): (usize, usize)) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    // a little to both sides: a picture's time is rounded
    let (from, to) = (from - 0.0005, to + 0.0005);
    for c in covers {
        let first = c.way.partition_point(|p| p.0 <= from);
        let inside = c.way[first..].iter().map(|p| p.0).take_while(|t| *t < to);
        for t in [from, to].into_iter().chain(inside) {
            let Some(s) = c.at(t) else {
                continue;
            };
            let (cx, cy) = (s.x as f64 * w as f64 - 0.5, s.y as f64 * h as f64 - 0.5);
            let rx = (s.w as f64 * w as f64).max(LEAST);
            let ry = (s.h as f64 * h as f64).max(LEAST);
            let range = |c: f64, r: f64, n: usize| {
                let from = (c - r - 3.0).floor().clamp(0.0, n as f64);
                let to = (c + r + 4.0).ceil().clamp(0.0, n as f64);
                from as usize..to as usize
            };
            for y in range(cy, ry, h) {
                for x in range(cx, rx, w) {
                    let far = ((x as f64 - cx) / rx).hypot((y as f64 - cy) / ry);
                    let deep = 128.0 + 40.0 * (1.0 - far) * rx.min(ry);
                    let cell = &mut out[y * w + x];
                    *cell = (*cell).max(deep.clamp(0.0, 255.0) as u8);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(x: f32, y: f32) -> Face {
        Face {
            score: 0.9,
            x,
            y,
            w: 0.1,
            h: 0.15,
            marks: [(x, y); 5],
        }
    }
    fn look(t: f64, at: &[(f32, f32)]) -> Look {
        Look {
            t,
            faces: at.iter().map(|p| face(p.0, p.1)).collect(),
        }
    }
    fn covered(h: &Hidden, t: f64, x: f32, y: f32) -> bool {
        let m = mask(&h.covers, (t, t + 0.04), (96, 54));
        m[(y * 54.0) as usize * 96 + (x * 96.0) as usize] >= 128
    }

    #[test]
    fn somebody_who_walks_is_one_person_and_covered_all_the_way() {
        let looks: Vec<Look> = (0..50)
            .map(|i| look(i as f64 * 0.04, &[(0.1 + 0.01 * i as f32, 0.3)]))
            .collect();
        let all = people(&looks, &[], 2.0);
        assert_eq!(all.len(), 1);
        let h = hide(&[&all[0]], 2.0);
        for i in 0..50 {
            assert!(covered(&h, i as f64 * 0.04, 0.15 + 0.01 * i as f32, 0.37));
        }
        assert!(!covered(&h, 0.0, 0.8, 0.37));
        assert!(h.unsure.is_empty());
    }

    #[test]
    fn a_face_that_is_lost_for_a_moment_stays_covered_and_is_named() {
        let at = |i: usize| i as f64 * 0.04;
        let looks: Vec<Look> = (0..100)
            .map(|i| {
                look(
                    at(i),
                    if (40..65).contains(&i) {
                        &[]
                    } else {
                        &[(0.4, 0.3)]
                    },
                )
            })
            .collect();
        let all = people(&looks, &[], 4.0);
        assert_eq!(all.len(), 2);
        let h = hide(&all.iter().collect::<Vec<_>>(), 4.0);
        assert!((0..100).all(|i| covered(&h, at(i), 0.45, 0.37)));
        assert_eq!(h.unsure.len(), 1);
    }

    #[test]
    fn a_new_shot_has_new_people_and_no_old_cover() {
        let looks: Vec<Look> = (0..50)
            .map(|i| {
                let here: &[(f32, f32)] = if i < 25 { &[(0.4, 0.3)] } else { &[] };
                look(i as f64 * 0.04, here)
            })
            .collect();
        let all = people(&looks, &[1.0], 2.0);
        let h = hide(&[&all[0]], 2.0);
        assert!(covered(&h, 0.96, 0.45, 0.37) && !covered(&h, 1.04, 0.45, 0.37));
        assert!(h.unsure.is_empty());
        let both: Vec<Look> = (0..50)
            .map(|i| look(i as f64 * 0.04, &[(0.4, 0.3)]))
            .collect();
        assert_eq!(people(&both, &[1.0], 2.0).len(), 2);
    }

    #[test]
    fn two_who_cross_are_not_taken_for_each_other() {
        let looks: Vec<Look> = (0..60)
            .map(|i| {
                let x = 0.01 * i as f32;
                look(i as f64 * 0.04, &[(0.1 + x, 0.3), (0.7 - x, 0.32)])
            })
            .collect();
        let all = people(&looks, &[], 2.4);
        // nobody is the same number before and after
        let through = |p: &&Person| p.from() < 0.8 && p.to() > 1.6;
        assert_eq!(all.iter().filter(through).count(), 0, "{all:?}");
    }

    #[test]
    fn no_number_goes_from_one_to_another_who_is_near() {
        // the height says who is who
        for (apart, step) in [(0.002, 0.01), (0.01, 0.02), (0.02, 0.03), (0.03, 0.045)] {
            for begin in 0..5 {
                let looks: Vec<Look> = (0..40)
                    .map(|i| {
                        let x = step * i as f32;
                        let b = 0.75 - 0.007 * begin as f32;
                        look(i as f64 * 0.04, &[(0.1 + x, 0.3), (b - x, 0.3 + apart)])
                    })
                    .collect();
                for p in people(&looks, &[], 2.0) {
                    let same = |s: &(f64, Face)| s.1.y == p.seen[0].1.y;
                    assert!(p.seen.iter().all(same), "{apart} {step} {begin}: {p:?}");
                }
            }
        }
        // two who change places from one picture to the next, where these are far apart in time or one stays long
        let w = face(0., 0.).w;
        for (every, near) in [
            (0.1, 0.5),
            (0.2, 0.8),
            (2.0, 0.8),
            (0.2, 1.0),
            (0.5, 1.5),
            (2.0, 1.0),
            (2.0, 2.5),
        ] {
            let looks: Vec<Look> = (0..8)
                .map(|i| {
                    let (a, b) = if i < 4 { (0.0, near) } else { (near, 0.0) };
                    look(
                        i as f64 * every,
                        &[(0.4 + a * w, 0.3), (0.4 + b * w, 0.302)],
                    )
                })
                .collect();
            for p in people(&lasting(&looks, 8.0 * every), &[], 8.0 * every) {
                let same = |s: &(f64, Face)| s.1.y == p.seen[0].1.y;
                assert!(p.seen.iter().all(same), "{every}: {p:?}");
            }
        }
        // the same with what is left of a face when it was kept from the last call
        let bare = |looks: &[Look]| -> Vec<Look> {
            let mut looks = looks.to_vec();
            for f in looks.iter_mut().flat_map(|l| &mut l.faces) {
                f.marks = Default::default();
            }
            looks
        };
        let mut looks = vec![
            look(0.0, &[(0.4, 0.3), (0.45, 0.3)]),
            look(0.1, &[(0.4, 0.3), (0.45, 0.3)]),
        ];
        looks[1].faces[0].marks[0].0 += 0.01;
        let numbers = |looks: &[Look]| {
            people(looks, &[], 1.0)
                .iter()
                .map(|p| p.seen.len())
                .collect::<Vec<_>>()
        };
        assert_eq!(numbers(&looks), numbers(&bare(&looks)));
        // two who sit cheek to cheek are not somebody else in every picture
        let looks: Vec<Look> = (0..50)
            .map(|i| {
                look(
                    i as f64 * 0.04,
                    &[(0.4, 0.3), (0.4 + face(0., 0.).w * 0.7, 0.3)],
                )
            })
            .collect();
        assert_eq!(people(&looks, &[], 2.0).len(), 4);
    }

    #[test]
    fn the_smallest_face_is_covered_wherever_it_stands() {
        for i in 0..40 {
            let (x, y) = (0.3 + 0.0013 * i as f32, 0.3 + 0.0017 * i as f32);
            let tiny = Face {
                w: 0.008,
                h: 0.02,
                ..face(x, y)
            };
            let s = Spot::of(&tiny);
            let c = Cover {
                way: vec![(0.0, s), (1.0, s)],
            };
            let m = mask(&[c], (0.5, 0.54), (96, 54));
            // between the middles of the cells, as it is blown up
            let value = |x: f64, y: f64| {
                let (fx, fy) = (x * 96.0 - 0.5, y * 54.0 - 0.5);
                let (a, b) = (fx.floor(), fy.floor());
                let at = |i: f64, j: f64| m[(b + j) as usize * 96 + (a + i) as usize] as f64;
                let (kx, ky) = (fx - a, fy - b);
                (at(0., 0.) * (1. - kx) + at(1., 0.) * kx) * (1. - ky)
                    + (at(0., 1.) * (1. - kx) + at(1., 1.) * kx) * ky
            };
            for (px, py) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5)] {
                let v = value((x + 0.008 * px) as f64, (y + 0.02 * py) as f64);
                assert!(v >= 128.0, "{i} {px} {py}: {v}");
            }
        }
    }
}
