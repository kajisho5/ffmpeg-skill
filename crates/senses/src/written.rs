//! Subtitles a picture already has. Nothing is read: thin light strokes stand close together in a row,
//! stay where they are for a moment and then all change at once, in the same rows. Rain, leaves and
//! bricks have strokes as well, but never so many side by side that stay and then go; a station's logo
//! has them, but it never goes.

use editing::facts::Written;
use std::collections::VecDeque;

/// How much lighter a stroke is than what lies at both sides of it.
const LIGHTER: u8 = 40;
/// The looks before and after one that tell what is always there.
const AROUND: usize = 25;
/// What is there in more of them than this (of a hundred) is a part of the scene.
const ALWAYS: usize = 62;
/// Points of strokes in the fullest stretch of a row, a seventh of the picture long, that letters have.
const NEED: f32 = 15.0;

pub struct Watcher {
    w: usize,
    h: usize,
    /// The strokes of the last looks, a byte for each point; the first of them is look `first`.
    strokes: VecDeque<Vec<u8>>,
    first: usize,
    /// In how many of those looks each point was a stroke.
    often: Vec<u8>,
    looks: usize,
    /// The looks that had rows of letters: those rows, and where in each the strokes stand.
    found: Vec<Vec<(usize, Vec<u64>)>>,
}

/// Each point that is lighter than what lies at both sides of it, two to four points away.
fn strokes(grey: &[u8], w: usize, out: &mut [u8]) {
    out.fill(0);
    for (g, o) in grey.chunks_exact(w).zip(out.chunks_exact_mut(w)) {
        for d in 2..=4 {
            if w <= 2 * d {
                break;
            }
            let (left, right) = (&g[..w - 2 * d], &g[2 * d..]);
            let (here, o) = (&g[d..w - d], &mut o[d..w - d]);
            for x in 0..here.len() {
                let beside = left[x].max(right[x]);
                o[x] |= (here[x].saturating_sub(beside) > LIGHTER) as u8;
            }
        }
    }
}

impl Watcher {
    pub fn new(w: usize, h: usize) -> Watcher {
        Watcher {
            w,
            h,
            strokes: VecDeque::new(),
            first: 0,
            often: vec![0; w * h],
            looks: 0,
            found: vec![],
        }
    }

    /// The next picture, a byte for each point, a fifth of a second after the last.
    pub fn look(&mut self, grey: &[u8]) {
        if self.w < 16 || self.h < 16 || grey.len() < self.w * self.h {
            return;
        }
        // the oldest is not needed again: its place is taken
        let mut s = if self.strokes.len() > 2 * AROUND {
            self.forget()
        } else {
            vec![0; self.w * self.h]
        };
        strokes(&grey[..self.w * self.h], self.w, &mut s);
        for (o, s) in self.often.iter_mut().zip(&s) {
            *o += s;
        }
        self.strokes.push_back(s);
        self.looks += 1;
        if self.looks > AROUND {
            self.weigh(self.looks - 1 - AROUND);
        }
    }

    fn forget(&mut self) -> Vec<u8> {
        let s = self.strokes.pop_front().unwrap_or_default();
        self.first += 1;
        for (o, s) in self.often.iter_mut().zip(&s) {
            *o -= s;
        }
        s
    }

    /// The rows of letters in look `n`: strokes that stay for the two looks after it.
    fn weigh(&mut self, n: usize) {
        let at = n - self.first;
        if at + 2 >= self.strokes.len() {
            return;
        }
        let (w, all) = (self.w, self.strokes.len());
        let (a, b, c) = (
            &self.strokes[at],
            &self.strokes[at + 1],
            &self.strokes[at + 2],
        );
        let most = (ALWAYS * all / 100) as u8;
        let long = w * 15 / 100;
        let mut stays = vec![0u8; w];
        let row = |y: usize, stays: &mut Vec<u8>| {
            let r = y * w..(y + 1) * w;
            let both = a[r.clone()].iter().zip(&b[r.clone()]).zip(&c[r.clone()]);
            for ((s, ((a, b), c)), o) in stays.iter_mut().zip(both).zip(&self.often[r]) {
                *s = a & b & c & (*o <= most) as u8;
            }
        };
        let mut full = vec![0f32; self.h];
        for (y, f) in full.iter_mut().enumerate() {
            row(y, &mut stays);
            let mut now: u32 = stays[..long].iter().map(|s| *s as u32).sum();
            let mut most = now;
            for x in long..w {
                now = now + stays[x] as u32 - stays[x - long] as u32;
                most = most.max(now);
            }
            *f = most as f32;
        }
        let mut rows = vec![];
        for y in 0..self.h {
            let near = &full[y.saturating_sub(2)..(y + 3).min(self.h)];
            if near.iter().sum::<f32>() / 5.0 < NEED {
                continue;
            }
            row(y, &mut stays);
            let mut bits = vec![0u64; w.div_ceil(64)];
            for (x, s) in stays.iter().enumerate() {
                bits[x / 64] |= (*s as u64) << (x % 64);
            }
            rows.push((y, bits));
        }
        if !rows.is_empty() {
            self.found.push(rows);
        }
    }

    /// Where letters were, from the top of the picture down.
    pub fn done(mut self) -> Vec<Written> {
        for n in self.looks.saturating_sub(AROUND)..self.looks {
            while self.first + AROUND < n {
                self.forget();
            }
            self.weigh(n);
        }
        let mut often = vec![0usize; self.h];
        for (y, _) in self.found.iter().flatten() {
            often[*y] += 1;
        }
        let least = (self.looks / 25).max(2);
        let mut groups: Vec<(usize, usize)> = vec![];
        for y in (0..self.h).filter(|y| often[*y] >= least) {
            match groups.last_mut() {
                // two lines of one text
                Some(g) if y - g.1 <= self.h * 35 / 1000 => g.1 = y,
                _ => groups.push((y, y)),
            }
        }
        let high = self.h as f32;
        groups
            .iter()
            .map(|(from, to)| {
                let (mut looks, mut pages) = (0, 0);
                let mut page: Vec<&(usize, Vec<u64>)> = vec![];
                for rows in &self.found {
                    let here: Vec<_> = rows
                        .iter()
                        .filter(|r| (*from..=*to).contains(&r.0))
                        .collect();
                    if here.is_empty() {
                        continue;
                    }
                    looks += 1;
                    let count = |rows: &[&(usize, Vec<u64>)]| -> u32 {
                        rows.iter().flat_map(|r| &r.1).map(|b| b.count_ones()).sum()
                    };
                    let both: u32 = here
                        .iter()
                        .filter_map(|r| Some((r, page.iter().find(|p| p.0 == r.0)?)))
                        .flat_map(|(r, p)| r.1.iter().zip(&p.1))
                        .map(|(a, b)| (a & b).count_ones())
                        .sum();
                    if 2 * both < count(&here).min(count(&page)) || page.is_empty() {
                        pages += 1;
                    }
                    page = here;
                }
                Written {
                    top: *from as f32 / high,
                    bottom: (*to + 1) as f32 / high,
                    looks,
                    pages,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 320;
    const H: usize = 180;

    /// Something like letters: strokes two points wide with gaps between them, others for each `text`.
    fn letters(on: &mut [u8], text: u32, (top, high): (usize, usize)) {
        let mut seed = text.wrapping_mul(2654435761) | 1;
        let mut x = 90;
        while x < 230 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            for y in top..top + high {
                on[y * W + x] = 250;
                on[y * W + x + 1] = 250;
            }
            x += 4 + (seed % 5) as usize;
        }
    }

    fn watch(looks: usize, draw: impl Fn(usize, &mut [u8])) -> Vec<Written> {
        let mut w = Watcher::new(W, H);
        for i in 0..looks {
            // a scene that moves
            let mut p: Vec<u8> = (0..W * H)
                .map(|k| (60.0 + 50.0 * ((k % W + 3 * i) as f32 / 23.0).sin()) as u8)
                .collect();
            draw(i, &mut p);
            w.look(&p);
        }
        w.done()
    }

    #[test]
    fn lines_that_change_in_the_same_rows_are_found() {
        let found = watch(100, |i, p| {
            if i % 10 < 8 {
                letters(p, 1 + i as u32 / 10, (160, 9));
            }
        });
        assert_eq!(found.len(), 1, "{found:?}");
        let f = found[0];
        assert!((f.top - 160.0 / 180.0).abs() < 0.02 && (f.bottom - 169.0 / 180.0).abs() < 0.02);
        assert!((9..=11).contains(&f.pages), "{f:?}");
    }

    #[test]
    fn what_never_changes_and_what_never_stays_is_not_letters() {
        assert!(watch(100, |_, p| letters(p, 7, (160, 9))).is_empty());
        assert!(watch(100, |i, p| letters(p, i as u32, (160, 9))).is_empty());
        assert!(watch(100, |_, _| {}).is_empty());
        assert!(watch(2, |_, p| letters(p, 7, (160, 9))).is_empty());
    }
}
