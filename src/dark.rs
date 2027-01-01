//! Whether a video shows nothing: somebody who cannot look at it would hand on a black picture as done.

use crate::analysis::run_analysis;
use crate::runner::require_tool;
use serde_json::Value;

/// So many moments are looked at before a video is called black.
const LOOKS: usize = 9;
/// Of 255: a pixel that is no brighter is black, as in ffmpeg's blackdetect.
const BLACK: u8 = 26;

/// The moments at which the video of `path` is black, if that is every one that was looked at. The first one that
/// shows something ends it, so a video with a picture costs one frame.
pub fn all_black(path: &str, meta: &Value) -> Option<usize> {
    let v = &meta["video"];
    // letters alone on a transparent picture are black wherever none stand
    if v.is_null() || crate::alpha::in_pixels(v["pix_fmt"].as_str().unwrap_or("")) {
        return None;
    }
    let long = v["duration"].as_f64().or(meta["duration"].as_f64());
    let long = long.unwrap_or(0.0);
    // from the middle outwards: a beginning is black more often
    let looks = if long < 0.5 { 1 } else { LOOKS };
    let mut at: Vec<f64> = (0..looks)
        .map(|i| (i as f64 + 0.5) / looks as f64)
        .collect();
    at.sort_by(|a, b| (a - 0.5).abs().total_cmp(&(b - 0.5).abs()));
    for part in at {
        if brightest(path, long * part)? > BLACK {
            return None;
        }
    }
    Some(looks)
}

/// The brightest pixel of the frame at `t`; None where none decodes.
fn brightest(path: &str, t: f64) -> Option<u8> {
    let mut cmd = vec![require_tool("ffmpeg")];
    let t = format!("{t:.3}");
    let words = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-ss",
        &t,
        "-i",
        path,
        "-map",
        "0:V:0",
        "-frames:v",
        "1",
        "-vf",
        "scale=w='min(iw,480)':h=-2:flags=area,format=gray",
        "-f",
        "rawvideo",
        "-",
    ];
    cmd.extend(words.map(String::from));
    let o = run_analysis(cmd, false, false);
    o.raw.iter().max().copied().filter(|_| o.ok())
}
