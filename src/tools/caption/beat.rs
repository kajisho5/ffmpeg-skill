//! `--animate beat`: the letters swell a little with every beat of the music.

use crate::analysis::decode_whole;
use crate::beats::{Ask, MIN_CONFIDENCE, grid};
use crate::state::die_hint;

const RATE: i64 = 22050;
/// What one look at the loudness takes in: a hundredth of a second.
const STEP: usize = 220;
/// The height on a beat, in hundredths of the letters' own, and how long it takes up and down, in ms.
const LARGE: i64 = 107;
const UP: i64 = 50;
const DOWN: i64 = 230;

/// When the beats of one of this file's sound tracks fall; refused where it has none to go by.
pub fn beats(path: &str, stream: i128) -> Vec<f64> {
    let pcm = decode_whole(path, &format!("a:{stream}"), RATE);
    let loud: Vec<f64> = (pcm.chunks(STEP))
        .map(|p| {
            let all: f64 = p.iter().map(|s| (*s as f64 / 32768.0).powi(2)).sum();
            (all / p.len() as f64).sqrt()
        })
        .collect();
    let found = grid(
        &loud,
        &Ask {
            step: STEP as f64 / RATE as f64,
            range: (60.0, 200.0),
            min_confidence: MIN_CONFIDENCE,
            seconds: pcm.len() as f64 / RATE as f64,
            pcm: &pcm,
            rate: RATE,
            alternatives: false,
        },
    );
    let all = found["beats"].as_array().into_iter().flatten();
    let all: Vec<f64> = all.filter_map(|b| b.as_f64()).collect();
    if found["usable"] != true || all.is_empty() {
        die_hint(
            format!("--animate beat: {path} has no steady beat to go by"),
            "--animate pop brings each caption in without one; `ffmpeg-skill scenes VIDEO --beats` shows what is heard",
        );
    }
    all
}

/// The tags that let a caption from `start` to `end` swell with them.
pub fn pulse(beats: &[f64], start: f64, end: f64) -> String {
    let ms = |t: f64| ((t - start) * 1000.0).round() as i64;
    let mut out = String::new();
    for b in beats
        .iter()
        .filter(|b| **b < end && ms(**b) + UP + DOWN > 0)
    {
        // one that fell just before the caption came: what is left of it
        let (a, top, z) = (ms(*b), ms(*b) + UP, ms(*b) + UP + DOWN);
        if top > 0 {
            out += &format!("\\t({},{top},\\fscx{LARGE}\\fscy{LARGE})", a.max(0));
        } else {
            let left = 100 + (LARGE - 100) * z / DOWN;
            out += &format!("\\fscx{left}\\fscy{left}");
        }
        out += &format!("\\t({},{z},\\fscx100\\fscy100)", top.max(0));
    }
    if out.is_empty() {
        out
    } else {
        format!("{{{out}}}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_swell_on_each_beat_and_are_their_own_size_between() {
        assert_eq!(pulse(&[0.5, 1.0, 9.0], 2.0, 3.0), "");
        assert_eq!(
            pulse(&[0.5, 2.5, 4.0], 2.0, 3.0),
            "{\\t(500,550,\\fscx107\\fscy107)\\t(550,780,\\fscx100\\fscy100)}"
        );
        // it came in the middle of one
        assert_eq!(
            pulse(&[1.9], 2.0, 3.0),
            "{\\fscx105\\fscy105\\t(0,180,\\fscx100\\fscy100)}"
        );
        assert_eq!(
            pulse(&[1.98], 2.0, 3.0),
            "{\\t(0,30,\\fscx107\\fscy107)\\t(30,260,\\fscx100\\fscy100)}"
        );
    }
}
