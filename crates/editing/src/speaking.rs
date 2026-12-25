//! From the chance that somebody speaks, 31 times a second, to the stretches in which they do.

/// Samples one answer covers, at 16 kHz: 32 ms.
pub const STEP: usize = 512;

/// The stretches of speech in seconds. Speech starts where the chance passes one half and ends
/// where it stays under 0.35 for `gap` seconds; what is shorter than `least` is a click.
pub fn spans(chances: &[f32], gap: f64, least: f64) -> Vec<(f64, f64)> {
    let s = STEP as f64 / 16000.0;
    let mut out: Vec<(f64, f64)> = vec![];
    let mut start: Option<usize> = None;
    let mut last = 0;
    for (i, p) in chances.iter().enumerate() {
        match start {
            None if *p >= 0.5 => (start, last) = (Some(i), i),
            Some(_) if *p >= 0.35 => last = i,
            Some(from) if (i - last) as f64 * s > gap => {
                out.push((from as f64 * s, (last + 1) as f64 * s));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(from) = start {
        out.push((from as f64 * s, (last + 1) as f64 * s));
    }
    out.retain(|(a, b)| b - a >= least);
    out
}

/// Which blocks hold a voice for certain: those of every rise above 0.4 that reaches 0.7. A breath or
/// a click passes one half and goes no further.
pub fn sure(chances: &[f32]) -> Vec<bool> {
    let mut out = vec![false; chances.len()];
    let mut i = 0;
    while i < chances.len() {
        if chances[i] < 0.4 {
            i += 1;
            continue;
        }
        let end = chances[i..]
            .iter()
            .position(|p| *p < 0.4)
            .map_or(chances.len(), |n| i + n);
        if chances[i..end].iter().any(|p| *p >= 0.7) {
            out[i..end].fill(true);
        }
        i = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_breath_is_not_a_voice() {
        let s = sure(&[0.1, 0.5, 0.6, 0.1, 0.45, 0.9, 0.8, 0.2, 0.41]);
        assert_eq!(
            s,
            [false, false, false, false, true, true, true, false, false]
        );
    }

    #[test]
    fn a_short_dip_does_not_end_a_stretch() {
        let mut c = vec![0.9; 20];
        c.extend([0.1; 3]);
        c.extend([0.9; 20]);
        c.extend([0.1; 40]);
        assert_eq!(spans(&c, 0.2, 0.1).len(), 1);
        assert_eq!(spans(&c, 0.05, 0.1).len(), 2);
    }
}
