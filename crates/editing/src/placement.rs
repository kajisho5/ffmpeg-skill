//! Place already chosen, half-open ranges of one source on a continuous local clock.
//! The caller owns the frame grid, the order (including repeats), and the part's
//! start and speed in the final mix. In particular, no rounding or sorting here.

use std::ops::{Add, Sub};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement<T> {
    pub start: T,
    pub end: T,
    pub record: T,
    pub record_end: T,
}

/// Frames for the picture and ripple EDL, seconds for the speech and chapter clocks.
/// Compute each offset from the preceding end, including for repeated source ranges.
pub fn placed<T>(ranges: impl IntoIterator<Item = (T, T)>) -> impl Iterator<Item = Placement<T>>
where
    T: Copy + Default + Add<Output = T> + Sub<Output = T>,
{
    let mut record = T::default();
    ranges.into_iter().map(move |(start, end)| {
        let record_end = record + (end - start);
        let here = Placement {
            start,
            end,
            record,
            record_end,
        };
        record = record_end;
        here
    })
}

impl Placement<u64> {
    /// The source frames seen in a window on the local record clock.
    pub fn source_between(self, from: u64, to: u64) -> Option<(u64, u64)> {
        let a = from.max(self.record);
        let b = to.min(self.record_end);
        (a < b).then(|| {
            (
                self.start + (a - self.record),
                self.start + (b - self.record),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_window_can_span_two_uses_of_the_same_source_frames() {
        let map = placed([(60_u64, 85), (10, 35), (10, 35)]).collect::<Vec<_>>();
        let window = |a, b| {
            map.iter()
                .filter_map(|p| p.source_between(a, b))
                .collect::<Vec<_>>()
        };
        assert_eq!(window(24, 51), [(84, 85), (10, 35), (10, 11)]);
        assert_eq!(window(25, 50), [(10, 35)]);
        assert!(window(75, 76).is_empty());
        assert!(window(50, 50).is_empty());
    }

    #[test]
    fn exact_frame_positions_need_no_float_conversion() {
        let start = 1_i128 << 54;
        let last = placed([(start, start + 21), (start + 50, start + 60)])
            .last()
            .unwrap();
        assert_eq!((last.record, last.record_end), (21, 31));
    }
}
