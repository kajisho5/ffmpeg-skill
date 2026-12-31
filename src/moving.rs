//! `--keep-moving` of silence and edit: the pauses in which the picture changes, as on a screen recording after a
//! click, where nothing is said while something is shown.

use crate::analysis::{PROBED_VIDEO, picture_seek, probe_soft};
use crate::runner::{limit_for, require_tool, stream_child, timed_out};

/// Pictures a second that are looked at, and their size: a pointer or a cursor is a few cells of it at most.
const RATE: f64 = 5.0;
const WIDE: usize = 160;
const HIGH: usize = 90;
/// How much lighter or darker a cell has to be, and the part of all cells that makes a change of the picture.
const STEP: u8 = 20;
/// A pointer that moves changes the cells it leaves and those it comes to: this is above twice a large one.
const PART: f64 = 0.005;
/// The picture a pause is compared with is from so long before it: what a click changes at once counts too.
const BEFORE: f64 = 0.25;

/// A pause in which the picture changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moving {
    pub from: f64,
    pub to: f64,
    /// where the change is first seen, and the largest part of the picture that is other than before the pause
    pub at: f64,
    pub part: f64,
}

/// For each of `pauses` the change of the picture in it, if there is one. `None`: the picture could not be read.
/// A pause is the whole silence, with the parts of it that stay beside the speech anyway: a change is often there.
///
/// The file is read once, from its beginning to the end of the last pause. A recording of a screen may hold a picture
/// only where something changes: what is in view when a pause begins can be from long before it, and `fps` before
/// anything is left out goes on showing it.
pub fn moving(path: &str, pauses: &[(f64, f64)]) -> Option<Vec<Option<Moving>>> {
    let mut looks: Vec<Look> = pauses.iter().map(|p| Look::of(*p)).collect();
    let Some(end) = pauses.iter().map(|p| p.1).reduce(f64::max) else {
        return Some(vec![]);
    };
    let (pre, head) = picture_seek(&probe_soft(path), 0.0, Some(end));
    let mut cmd = vec![require_tool("ffmpeg")];
    cmd.extend(["-hide_banner", "-loglevel", "error", "-nostdin"].map(String::from));
    cmd.extend(pre);
    cmd.extend([
        "-i".into(),
        path.into(),
        "-map".into(),
        format!("0:{PROBED_VIDEO}"),
    ]);
    cmd.extend([
        "-vf".into(),
        format!("{head}fps={RATE}:start_time=0,scale={WIDE}:{HIGH}:flags=area,format=gray"),
    ]);
    cmd.extend(["-f", "rawvideo", "-"].map(String::from));
    let mut i = 0;
    let limit = limit_for(&cmd);
    let Some(out) = stream_child(&cmd, WIDE * HIGH, limit, |picture| {
        looks.iter_mut().for_each(|l| l.see(i, &picture));
        i += 1;
        true
    }) else {
        timed_out(&cmd, limit.unwrap_or(0.0));
    };
    (out.code == 0).then(|| looks.into_iter().map(|l| l.found).collect())
}

/// One pause while the pictures go by: the numbers of the picture before it and of its last one.
struct Look {
    pause: (f64, f64),
    first: usize,
    last: usize,
    before: Vec<u8>,
    found: Option<Moving>,
}

impl Look {
    fn of(pause: (f64, f64)) -> Look {
        Look {
            pause,
            first: ((pause.0 - BEFORE).max(0.0) * RATE) as usize,
            last: (pause.1 * RATE) as usize,
            before: vec![],
            found: None,
        }
    }

    fn see(&mut self, i: usize, picture: &[u8]) {
        if i == self.first {
            self.before = picture.to_vec();
        } else if i > self.first && i <= self.last {
            let part = other(&self.before, picture);
            if part >= PART {
                let (from, to) = self.pause;
                let at = (i as f64 / RATE).clamp(from, to);
                let m = self.found.get_or_insert(Moving { from, to, at, part });
                m.part = m.part.max(part);
            }
        } else if i > self.last {
            self.before = vec![];
        }
    }
}

/// The part of the cells that are clearly lighter or darker in `b` than in `a`.
fn other(a: &[u8], b: &[u8]) -> f64 {
    let n = a.iter().zip(b).filter(|(x, y)| x.abs_diff(**y) >= STEP);
    n.count() as f64 / a.len().max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pointer_is_no_change_of_the_picture_and_a_menu_is() {
        let still = vec![200u8; WIDE * HIGH];
        let at = |x: usize, wide: usize, high: usize, to: u8| {
            let mut f = still.clone();
            for y in 40..40 + high {
                f[y * WIDE + x..y * WIDE + x + wide].fill(to);
            }
            f
        };
        let square = |wide, high, to| at(30, wide, high, to);
        assert!(other(&still, &square(3, 3, 0)) < PART);
        // a large one, from one place to another
        assert!(other(&at(30, 5, 5, 0), &at(90, 5, 5, 0)) < PART);
        assert!(other(&still, &square(20, 20, 185)) < PART);
        assert!(other(&still, &square(20, 6, 60)) >= PART);
    }

    #[test]
    fn a_pause_is_held_against_what_was_in_view_before_it() {
        let (light, dark) = (vec![200u8; 100], vec![20u8; 100]);
        let seen = |pause, change: usize| {
            let mut l = Look::of(pause);
            (0..50).for_each(|i| l.see(i, if i < change { &light } else { &dark }));
            l.found.map(|m| m.at)
        };
        assert_eq!(seen((2.0, 4.0), 14), Some(2.8));
        // at once, which a click does; long before; after it; and a pause between two pictures
        assert_eq!(seen((2.0, 4.0), 10), Some(2.0));
        assert_eq!(seen((2.0, 4.0), 5), None);
        assert_eq!(seen((2.0, 4.0), 21), None);
        assert_eq!(seen((0.0, 0.03), 14), None);
    }
}
