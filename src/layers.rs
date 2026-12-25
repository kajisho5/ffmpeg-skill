//! What the tools that draw a layer over a picture share (graphics, overlay): where the layer
//! landed, measured from the run's own graph (_common.placement); the source's alpha, measured
//! and checked after a run that does not keep it (_common.alpha, without --keep-alpha's alpha
//! lines); a VP9 layer's alpha decoder; the platform safe margins in pixels; the base chain a
//! converted layer is overlaid on; and the AAC copy a drawing stage keeps.

use crate::decision::{aac_args, cfr_filter, truthy};
use crate::runner::{capture_plain, guard_input_names, limit_for, refuse_url_media, require_tool};
use crate::state::note;
use serde_json::{Value, json};

fn video(meta: &Value) -> &Value {
    &meta["video"]
}

/// layer_base_chain(meta): an untagged picture's BT.709 label and limited range, for a picture
/// that converted RGB layers are overlaid on.
pub fn layer_base_chain(meta: &Value) -> String {
    if crate::color::rgb_chain_to_bt709(meta, "yuva420p").is_empty() {
        return String::new();
    }
    crate::color::label_chain(meta, meta) + &crate::color::range_chain(meta, meta)
}

/// kept_audio_args(meta, output, stream): AAC copied into a container that holds it.
pub fn kept_audio_args(meta: &Value, output: &str, stream: i128) -> Vec<String> {
    let tracks: Vec<Value> = match meta["audio_streams"].as_array() {
        Some(a) if !a.is_empty() => a.clone(),
        _ => vec![if meta["audio"].is_object() {
            meta["audio"].clone()
        } else {
            json!({})
        }],
    };
    let track = if 0 <= stream && (stream as usize) < tracks.len() {
        tracks[stream as usize].clone()
    } else {
        json!({})
    };
    let ext = crate::runner::ext_of(output).to_lowercase();
    if track["codec"] == "aac" && [".mp4", ".mov", ".m4v", ".mkv"].contains(&ext.as_str()) {
        vec!["-c:a".into(), "copy".into()]
    } else {
        aac_args()
    }
}

/// _platforms.safe_margins_px(name, w, h): (top, bottom, left, right) in whole pixels.
pub fn safe_margins_px(name: &str, w: i64, h: i64) -> (i64, i64, i64, i64) {
    let (_, s) = crate::platforms::frame_and_safe(name).unwrap();
    let r = |f: f64, n: i64| (f * n as f64).round_ties_even() as i64;
    (r(s.top, h), r(s.bottom, h), r(s.left, w), r(s.right, w))
}

// ---- placement (#547) -------------------------------------------------------------------------

const SLACK: u8 = 8;

fn render(
    rest: &[String],
    colour: &str,
    w: usize,
    h: usize,
    pix: Option<&str>,
    times: &[f64],
) -> Option<Vec<u8>> {
    let mut when = String::new();
    for (k, t) in times.iter().enumerate() {
        when += &format!("if(eq(N,{k}),{t:.6},");
    }
    when += "0";
    when += &")".repeat(times.len());
    let src = format!(
        "color=c={colour}:s={w}x{h}:r=1:d={}{},settb=AVTB,setpts='({when})/TB'",
        times.len(),
        pix.map(|p| format!(",format={p}")).unwrap_or_default()
    );
    let mut cmd: Vec<String> = vec![
        require_tool("ffmpeg"),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-filter_threads".into(),
        "1".into(),
        "-copyts".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        src,
    ];
    cmd.extend(rest.iter().cloned());
    refuse_url_media(&cmd);
    let cmd = guard_input_names(cmd);
    let limit = limit_for(&cmd);
    let Some(out) = capture_plain(&cmd, limit, false) else {
        crate::runner::timed_out(&cmd, limit.unwrap_or(0.0))
    };
    (out.code == 0 && out.raw.len() == times.len() * w * h).then_some(out.raw)
}

fn bbox(drawn: &[bool], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let (mut left, mut right, mut top, mut bottom) = (w, None::<usize>, None::<usize>, 0);
    for r in 0..h {
        let row = &drawn[r * w..(r + 1) * w];
        if let Some(first) = row.iter().position(|d| *d) {
            let last = row.iter().rposition(|d| *d).unwrap();
            left = left.min(first);
            right = Some(right.map_or(last, |x| x.max(last)));
            top.get_or_insert(r);
            bottom = r;
        }
    }
    let top = top?;
    let right = right?;
    Some((left, top, right - left + 1, bottom - top + 1))
}

/// measure_placement(cmd, meta, out_video, times): the box of what `cmd` drew.
pub fn measure_placement(cmd: &[String], meta: &Value, out_video: &Value, times: &[f64]) -> Value {
    let w = out_video["width"].as_i64().unwrap_or(0).max(0) as usize;
    let h = out_video["height"].as_i64().unwrap_or(0).max(0) as usize;
    let mut ts: Vec<f64> = times.iter().map(|t| crate::round_to(*t, 6)).collect();
    ts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ts.dedup();
    let graph_at = cmd
        .iter()
        .position(|a| a == "-filter_complex" || a == "-vf")
        .unwrap_or(0);
    let mut reason = "no frame size, instant or filter graph to measure".to_string();
    let mut found = None;
    if w > 0 && h > 0 && !ts.is_empty() && graph_at > 0 && cmd.iter().any(|a| a == "-i") {
        let first = cmd.iter().position(|a| a == "-i").unwrap();
        let last = (0..graph_at).filter(|k| cmd[*k] == "-i").max().unwrap();
        let mut graph = cmd[graph_at + 1].clone();
        let conform = cfr_filter(meta, None);
        if !conform.is_empty() {
            graph = graph
                .replace(&format!("[0:v]{conform}[cfrin];"), "")
                .replace("[cfrin]", "[0:v]")
                .replace(&format!(",{conform}"), "")
                .replace(&format!("{conform},"), "");
        }
        let mapped;
        if cmd[graph_at] == "-filter_complex" {
            let m = (graph_at..cmd.len()).find(|k| cmd[*k] == "-map").unwrap();
            graph = format!("{graph};{}format=gray[mgray]", cmd[m + 1]);
            mapped = "[mgray]".to_string();
        } else {
            graph = format!("{graph},format=gray");
            mapped = "0:v:0".to_string();
        }
        let mut rest: Vec<String> = cmd[first + 2..last + 2].to_vec();
        rest.extend([
            cmd[graph_at].clone(),
            graph,
            "-map".into(),
            mapped,
            "-fps_mode".into(),
            "passthrough".into(),
            "-frames:v".into(),
            ts.len().to_string(),
            "-f".into(),
            "rawvideo".into(),
            "-".into(),
        ]);
        let pix = video(meta)["pix_fmt"].as_str().filter(|p| !p.is_empty());
        let dark = render(&rest, "black", w, h, pix, &ts);
        let light = render(&rest, "white", w, h, pix, &ts);
        reason = format!(
            "ffmpeg did not give {} frame(s) of {w}x{h} from the filter graph",
            ts.len()
        );
        if let (Some(dark), Some(light)) = (dark, light) {
            let lo = dark
                .iter()
                .min()
                .copied()
                .unwrap_or(0)
                .saturating_add(SLACK);
            let hi = light
                .iter()
                .max()
                .copied()
                .unwrap_or(255)
                .saturating_sub(SLACK);
            let size = w * h;
            let mut drawn = vec![false; size];
            for k in 0..ts.len() {
                for p in 0..size {
                    let still = dark[k * size + p] <= lo && light[k * size + p] >= hi;
                    if !still {
                        drawn[p] = true;
                    }
                }
            }
            found = bbox(&drawn, w, h);
            reason = "nothing of the layer is in the frame at the sampled instants".into();
        }
    }
    let Some((x, y, bw, bh)) = found else {
        note(format!("placement: not measured: {reason}"));
        return json!({"measured": false, "reason": reason});
    };
    let mut edges = vec![];
    for (n, on) in [
        ("left", x == 0),
        ("right", x + bw == w),
        ("top", y == 0),
        ("bottom", y + bh == h),
    ] {
        if on {
            edges.push(n);
        }
    }
    json!({"measured": true, "x": x, "y": y, "width": bw, "height": bh, "frame_width": w,
           "frame_height": h, "touches_edge": edges, "samples": ts.len()})
}

/// window_expr(start, end, meta, half_open), ending the run as Python does where frame_window()'s
/// math.floor/math.ceil meets a bound past a float (OverflowError: an --end of 1e308 times the
/// frame rate is infinity).
pub fn window_expr_checked(
    start: Option<f64>,
    end: Option<f64>,
    meta: &Value,
    half_open: bool,
) -> String {
    let rate = crate::decision::frame_rate(meta);
    if rate != 0.0 && !truthy(&video(meta)["variable_frame_rate_suspected"]) {
        let v0 = crate::decision::stream_starts(meta).0;
        for t in [start, end].into_iter().flatten() {
            if !((t - v0) * rate).is_finite() {
                crate::state::die(format!(
                    "a layer at {} s: no frame is there",
                    crate::py::g(t)
                ));
            }
        }
    }
    crate::decision::window_expr(start, end, meta, half_open)
}
