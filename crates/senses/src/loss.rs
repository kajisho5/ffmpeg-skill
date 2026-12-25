//! What of a picture is lost by compressing it, as an eye sees it. An error on a quiet wall shows, and the
//! same error in leaves or in something that moves does not: the squared error of every block is weighed
//! by how much goes on in it. The measure follows XPSNR (Helmrich et al., 2020), in decibels.

/// Compares one picture after the other with what became of it. Only the brightness counts.
pub struct Loss {
    wide: usize,
    high: usize,
    block: usize,
    /// What a block with nothing going on in it would weigh 1 against.
    usual: f64,
    before: Vec<u8>,
}

impl Loss {
    pub fn new(wide: usize, high: usize) -> Loss {
        // as large to the eye in a small picture as in a large one
        let part = (wide * high) as f64 / (3840.0 * 2160.0);
        let block = (4.0 * (32.0 * part.sqrt() + 0.5).floor()).max(8.0) as usize;
        Loss {
            wide,
            high,
            block,
            usual: (16.0 * 128.0 / part.max(1e-5).sqrt()).sqrt(),
            before: vec![],
        }
    }

    /// How near `after` is to `was`, both brightness of 8 bits: 30 is plainly worse, 50 the same.
    pub fn next(&mut self, was: &[u8], after: &[u8]) -> f64 {
        let (w, h, n) = (self.wide, self.high, self.block);
        let mut weighed = 0.0;
        for top in (0..h).step_by(n) {
            for left in (0..w).step_by(n) {
                let (bottom, right) = ((top + n).min(h), (left + n).min(w));
                let (mut lost, mut still, mut moves) = (0u64, 0u64, 0u64);
                for y in top..bottom {
                    let row = |y: usize| &was[y * w..(y + 1) * w];
                    let (a, b) = (&row(y)[left..right], &after[y * w + left..y * w + right]);
                    lost += a
                        .iter()
                        .zip(b)
                        .map(|(a, b)| (a.abs_diff(*b) as u64).pow(2))
                        .sum::<u64>();
                    if !self.before.is_empty() {
                        let p = &self.before[y * w + left..y * w + right];
                        moves += a
                            .iter()
                            .zip(p)
                            .map(|(a, p)| a.abs_diff(*p) as u64)
                            .sum::<u64>();
                    }
                    if y == 0 || y + 1 == h {
                        continue;
                    }
                    let (up, here, down) = (row(y - 1), row(y), row(y + 1));
                    for x in left.max(1)..right.min(w - 1) {
                        let v = |r: &[u8], x: usize| r[x] as i32;
                        let edge = 12 * v(here, x)
                            - 2 * (v(here, x - 1) + v(here, x + 1) + v(up, x) + v(down, x))
                            - (v(up, x - 1) + v(up, x + 1) + v(down, x - 1) + v(down, x + 1));
                        still += edge.unsigned_abs() as u64;
                    }
                }
                let size = ((bottom - top) * (right - left)) as f64;
                let goes_on = 1.0 + still as f64 / size + 2.0 * moves as f64 / size;
                weighed += lost as f64 * self.usual / goes_on.max(4.0);
            }
        }
        self.before = was.to_vec();
        10.0 * ((w * h) as f64 * 255.0 * 255.0 / weighed.max(1e-3)).log10()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture that is flat on the left and full of detail on the right.
    fn picture() -> Vec<u8> {
        let at = |i: usize| match (i % 320 < 160, (i * 7919) % 97) {
            (true, _) => 100,
            (false, n) => 80 + n as u8,
        };
        (0..320 * 180).map(at).collect()
    }

    fn with_error(left: bool) -> Vec<u8> {
        let mut p = picture();
        for (i, v) in p.iter_mut().enumerate() {
            if (i % 320 < 160) == left && (i / 2) % 2 == 0 {
                *v += 4;
            }
        }
        p
    }

    #[test]
    fn an_error_shows_where_nothing_goes_on() {
        let score = |after: &[u8]| Loss::new(320, 180).next(&picture(), after);
        assert!(score(&picture()) > 80.0);
        assert!(score(&with_error(true)) + 3.0 < score(&with_error(false)));
    }

    #[test]
    fn an_error_in_what_moves_shows_less() {
        let mut still = Loss::new(320, 180);
        still.next(&picture(), &picture());
        let mut moving = Loss::new(320, 180);
        moving.next(&vec![0; 320 * 180], &picture());
        let after = with_error(true);
        assert!(still.next(&picture(), &after) + 3.0 < moving.next(&picture(), &after));
    }
}
