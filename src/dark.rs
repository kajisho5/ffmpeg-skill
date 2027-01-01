//! Whether a video shows nothing: somebody who cannot look at it would hand on a black picture as done.

use crate::analysis::run_analysis;
use crate::runner::require_tool;
use serde_json::Value;

/// So many moments are looked at before every picture is.
const LOOKS: usize = 9;
/// Of 255: a pixel that is no brighter is black, as in ffmpeg's blackdetect.
const BLACK: u8 = 26;
const SMALL: &str = "scale=w='min(iw,480)':h=-2:flags=area:out_range=tv";

/// Whether the video of `path` is black all the way.
pub fn all_black(path: &str, meta: &Value) -> bool {
    let v = &meta["video"];
    let long = v["duration"].as_f64().or(meta["duration"].as_f64());
    black(path, meta, &[(0.0, long.unwrap_or(0.0))], true)
}

/// Whether it is in these stretches. The first picture that shows something ends it, so a video with a picture costs
/// one; of a black one every picture is looked at before it is called so.
pub fn black_in(path: &str, meta: &Value, stretches: &[(f64, f64)]) -> bool {
    black(path, meta, stretches, false)
}

/// `whole`: every picture there is, also of a file that does not say how long it is.
fn black(path: &str, meta: &Value, stretches: &[(f64, f64)], whole: bool) -> bool {
    let v = &meta["video"];
    let all: f64 = stretches.iter().map(|s| s.1 - s.0).sum();
    if v.is_null() || stretches.is_empty() {
        return false;
    }
    let see_through = crate::alpha::in_pixels(v["pix_fmt"].as_str().unwrap_or(""));
    // from the middle outwards: a beginning is black more often
    let looks = if all < 0.5 { 1 } else { LOOKS };
    let mut at: Vec<f64> = (0..looks)
        .map(|i| (i as f64 + 0.5) / looks as f64)
        .collect();
    at.sort_by(|a, b| (a - 0.5).abs().total_cmp(&(b - 0.5).abs()));
    for part in at {
        let mut left = all * part;
        let mut moment = stretches[0].0;
        for (from, to) in stretches {
            moment = from + left.min(to - from);
            left -= to - from;
            if left <= 0.0 {
                break;
            }
        }
        // where the picture ends before the sound, there is none to look at
        if shows(path, Some(moment), see_through, None) == Some(true) {
            return false;
        }
    }
    shows(path, None, see_through, (!whole).then_some(stretches)) == Some(false)
}

/// Whether the picture at `t`, or any of these stretches, is more than black; None where that cannot be said. Letters
/// alone on a transparent picture are black wherever none stand, so what can be seen through counts as shown.
fn shows(
    path: &str,
    t: Option<f64>,
    see_through: bool,
    stretches: Option<&[(f64, f64)]>,
) -> Option<bool> {
    let mut cmd = vec![require_tool("ffmpeg")];
    cmd.extend(["-hide_banner", "-loglevel", "error", "-nostdin"].map(String::from));
    if let Some(t) = t {
        cmd.extend(["-ss".into(), format!("{t:.3}")]);
    }
    cmd.extend(["-i", path, "-map", "0:V:0"].map(String::from));
    let mut chain = vec![];
    if let Some(s) = stretches {
        let between = |s: &(f64, f64)| format!("between(t,{:.3},{:.3})", s.0, s.1);
        let all: Vec<String> = s.iter().map(between).collect();
        chain.push(format!("select='{}'", all.join("+")));
    }
    if see_through {
        // white wherever it can be seen through, and the picture elsewhere
        chain.push(format!("{SMALL},format=rgba,split[p][q];[q]alphaextract,negate[a];[p]format=gray[g];[g][a]blend=all_mode=lighten"));
    } else {
        chain.push(SMALL.into());
    }
    // of 16 to 235, as video has it
    let least = 16.0 + f64::from(BLACK) * 219.0 / 255.0;
    chain.push(format!("format=yuv420p,signalstats,metadata=mode=select:key=lavfi.signalstats.YMAX:value={least:.0}:function=greater"));
    cmd.extend(["-vf".into(), chain.join(",")]);
    if t.is_some() {
        // one picture goes in
        let at = cmd.len() - 1;
        cmd[at] = format!("trim=end_frame=1,{}", cmd[at]);
    }
    cmd.extend(["-frames:v", "1", "-f", "framecrc", "-"].map(String::from));
    let o = run_analysis(cmd, false, false);
    let some = o
        .raw
        .split(|b| *b == b'\n')
        .any(|l| !l.is_empty() && l[0] != b'#');
    (some || o.ok()).then_some(some)
}
