//! `look --strip`: a whole video as one picture. Time goes from left to right, row under row; every column is the
//! middle of one moment, pressed together to a line. What stays the same makes a band, a cut a sharp edge, a slow
//! move a slope: where something happens is seen at a glance, and read off the marks below.

/// Columns, rows, and moments in a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub wide: usize,
    pub rows: usize,
    pub each: f64,
}

/// How high a row is, and the room for the times under it.
pub const HIGH: usize = 120;
pub const UNDER: usize = 26;

impl Shape {
    /// A row for every two minutes, eight at most.
    pub fn of(seconds: f64, wide: usize) -> Shape {
        let rows = (seconds / 120.0).ceil().clamp(1.0, 8.0) as usize;
        Shape {
            wide,
            rows,
            each: (wide * rows) as f64 / seconds,
        }
    }

    /// Seconds between two marks: round ones, with room for what is written there.
    fn step(&self) -> f64 {
        let room = 110.0 / self.each;
        let round = [
            0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0,
        ];
        round
            .into_iter()
            .find(|s| *s >= room)
            .unwrap_or_else(|| (room / 3600.0).ceil() * 3600.0)
    }

    /// The filters from the source's pictures to the finished one. `font` empty: no times are written.
    pub fn filters(&self, from: f64, font: &str) -> String {
        let (wide, rows, each) = (self.wide, self.rows, self.each);
        let mut all = format!(
            "fps={each:.6}:start_time=0:round=near,crop=iw/3:ih,scale=1:{HIGH}:flags=area,setsar=1,\
             tile={wide}x1,tile=1x{rows}:padding={UNDER}:color=0x07111C,pad=iw:ih+{UNDER}:0:0:0x07111C"
        );
        if font.is_empty() {
            return all;
        }
        let end = from + (wide * rows) as f64 / each;
        let step = self.step();
        let mut t = (from / step).ceil() * step;
        while t < end {
            let column = ((t - from) * each) as usize;
            let (row, x) = (column / wide, column % wide);
            let y = row * (HIGH + UNDER) + HIGH;
            all += &format!(",drawbox=x={x}:y={y}:w=2:h=7:color=0x2CE683:t=fill");
            if x + 60 < wide {
                let said = said(t).replace(':', "\\:");
                all += &format!(
                    ",drawtext=text='{said}':{font}fontcolor=0xE2E8F0:fontsize=16:x={}:y={}",
                    x + 6,
                    y + 7
                );
            }
            t += step;
        }
        all
    }

    /// The moments at which the picture becomes another one, out of the finished one's pixels.
    pub fn changes(&self, rgb: &[u8], from: f64) -> Vec<f64> {
        let line = self.wide * 3;
        let pixel = |c: usize, y: usize| {
            let at = ((c / self.wide) * (HIGH + UNDER) + y) * line + (c % self.wide) * 3;
            &rgb[at..at + 3]
        };
        // a short video has more columns than pictures: ten looks a second are enough
        let every = (self.each / 10.0).ceil().max(1.0) as usize;
        let apart: Vec<f64> = (1..self.wide * self.rows / every)
            .map(|c| {
                let sum: u32 = (0..HIGH)
                    .flat_map(|y| pixel((c - 1) * every, y).iter().zip(pixel(c * every, y)))
                    .map(|(a, b)| a.abs_diff(*b) as u32)
                    .sum();
                sum as f64 / (HIGH * 3) as f64
            })
            .collect();
        let mut sorted = apart.clone();
        sorted.sort_by(f64::total_cmp);
        let usual = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
        let much = (6.0 * usual).max(10.0);
        let mut found: Vec<(usize, f64)> = vec![];
        // somebody running past changes the picture again and again: a cut does it once
        let alone = |i: usize| {
            let near = apart[i.saturating_sub(10)..(i + 11).min(apart.len())].to_vec();
            let mut near: Vec<f64> = near.into_iter().filter(|d| *d < apart[i]).collect();
            near.sort_by(f64::total_cmp);
            near.get(near.len() * 3 / 4)
                .is_none_or(|n| apart[i] > 2.5 * n)
        };
        for (i, d) in apart.iter().copied().enumerate() {
            if d <= much || !alone(i) {
                continue;
            }
            match found.last_mut() {
                // a flash or a melt is one change
                Some(last) if i - last.0 <= 3 => {
                    if d > last.1 {
                        *last = (i, d);
                    }
                }
                _ => found.push((i, d)),
            }
        }
        let when = |i: usize| from + ((i + 1) * every) as f64 / self.each;
        found.into_iter().map(|(i, _)| when(i)).collect()
    }
}

/// A moment as people write it: 1:05, 0:03.5, 1:02:00.
pub fn said(t: f64) -> String {
    let t = (t * 10.0).round() / 10.0;
    let (h, m, s) = (t as u64 / 3600, t as u64 / 60 % 60, t % 60.0);
    let s = if s.fract() < 0.05 {
        format!("{s:02.0}")
    } else {
        format!("{s:04.1}")
    };
    if h > 0 {
        format!("{h}:{m:02}:{s}")
    } else {
        format!("{m}:{s}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_has_a_row_for_every_two_minutes() {
        let rows = |s| Shape::of(s, 1280).rows;
        assert_eq!([rows(8.0), rows(210.0), rows(7200.0)], [1, 2, 8]);
        assert_eq!(Shape::of(128.0, 1280).each, 20.0);
    }

    #[test]
    fn a_change_is_told_with_its_moment() {
        let s = Shape {
            wide: 100,
            rows: 2,
            each: 10.0,
        };
        let mut rgb = vec![0u8; 100 * 3 * 2 * (HIGH + UNDER)];
        // red until 4 s, blue until 14 s, which is in the second row, then red
        for c in 0..200 {
            let k = if (40..140).contains(&c) { 2 } else { 0 };
            for y in 0..HIGH {
                rgb[((c / 100) * (HIGH + UNDER) + y) * 300 + (c % 100) * 3 + k] = 200;
            }
        }
        assert_eq!(s.changes(&rgb, 5.0), [9.0, 19.0]);
    }

    #[test]
    fn moments_are_written_as_people_do() {
        let all = [0.0, 65.0, 3.5, 3720.0, 59.96].map(said);
        assert_eq!(all, ["0:00", "1:05", "0:03.5", "1:02:00", "1:00"]);
    }
}
