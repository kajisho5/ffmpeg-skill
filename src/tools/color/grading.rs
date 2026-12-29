//! Primary correction, curves and LUT matrix conversions for the color tool.
//! The parent owns command parsing, FFmpeg execution and measurement.
use crate::alpha;
use crate::color::keeps_source_tags;
use crate::decision::is_rgb;
use crate::py::g;
use crate::state::die;
use serde_json::Value;

pub(super) const CURVES_PRESETS: [&str; 10] = [
    "color_negative",
    "cross_process",
    "darker",
    "increase_contrast",
    "lighter",
    "linear_contrast",
    "medium_contrast",
    "negative",
    "strong_contrast",
    "vintage",
];
// flag, default, lo, hi, unit
pub(super) const CORRECTION: [(&str, f64, f64, f64, &str); 8] = [
    ("exposure", 0.0, -3.0, 3.0, "stops"),
    ("contrast", 1.0, 0.0, 2.0, "x"),
    ("saturation", 1.0, 0.0, 2.0, "x"),
    ("temperature", 6500.0, 2000.0, 12000.0, "K"),
    ("tint", 0.0, -1.0, 1.0, "x"),
    ("gamma", 1.0, 0.1, 10.0, "x"),
    ("lift", 0.0, -1.0, 1.0, "x"),
    ("gain", 0.0, -1.0, 1.0, "x"),
];
pub(super) const LEVELS: [(&str, i128); 4] = [
    ("levels_in_black", 0),
    ("levels_in_white", 255),
    ("levels_out_black", 0),
    ("levels_out_white", 255),
];

/// A run of filters that take RGB between two matching conversions, or their matrices would differ.
/// `rgb_in`: the picture comes in as RGB, so the way in has no matrix.
fn rgb_stage(filters: &[String], out_fmt: &str, matrix: &str, rgb_in: bool) -> String {
    let way_in = match rgb_in {
        true => String::new(),
        false => format!("scale=in_color_matrix={matrix},"),
    };
    format!(
        "{way_in}format=gbrpf32le,{},scale=out_color_matrix={matrix},format={out_fmt}",
        filters.join(",")
    )
}

/// working_matrix(): the matrix of the YUV that the grade of an RGB source writes on a line with an
/// alpha plane; None everywhere else. A line that stores RGB takes the grade's own YUV back by FFmpeg's
/// BT.601.
pub(super) fn working_matrix(meta: &Value) -> Option<&'static str> {
    if alpha::rgb_to_bt709_line(meta, None) {
        return Some("bt709");
    }
    (alpha::rgb_line() && is_rgb(meta)).then_some("bt601")
}

/// lut_legs(): to RGB and back to YUV around a LUT, in the matrix the picture has there.
pub(super) fn lut_legs(meta: &Value, out_fmt: &str) -> (String, String) {
    let own = working_matrix(meta).filter(|_| keeps_source_tags());
    let kept = match meta["video"]["color_space"].as_str() {
        _ if !keeps_source_tags() => "bt709",
        Some("smpte170m" | "bt470bg") => "bt601",
        Some("smpte240m") => "smpte240m",
        Some("fcc") => "fcc",
        _ => "bt709",
    };
    let matrix = own.unwrap_or(kept);
    // a picture that is RGB already has no matrix to name on the way in
    let to_rgb = match own {
        Some(_) => "format=gbrpf32le".to_string(),
        None => format!("scale=in_color_matrix={matrix},format=gbrpf32le"),
    };
    let to_yuv = format!("scale=out_color_matrix={matrix}:out_range=tv,format={out_fmt}");
    (to_rgb, to_yuv)
}

/// correction_chain(args, out_fmt, matrix, rgb_in): the always-present stages, then colorlevels
/// and curves when asked for. `own`: [`working_matrix`].
pub(super) fn correction_chain(
    fv: &dyn Fn(&str) -> f64,
    iv: &dyn Fn(&str) -> i128,
    curves: Option<String>,
    out_fmt: &str,
    own: Option<&str>,
) -> String {
    let matrix = own.unwrap_or("bt601");
    let mut vals = std::collections::HashMap::new();
    for (k, _, lo, hi, unit) in CORRECTION {
        let x = fv(k);
        if !(lo <= x && x <= hi) {
            die(format!(
                "--{k} {} is outside {}..{} {unit} (the safe range this tool guarantees)",
                g(x),
                g(lo),
                g(hi)
            ));
        }
        vals.insert(k, x);
    }
    let mut lv = std::collections::HashMap::new();
    for (k, _) in LEVELS {
        let x = iv(k);
        if !(0..=255).contains(&x) {
            die(format!(
                "--{} {x} is outside 0..255 (8-bit units, scaled to colorlevels' own 0..1 range)",
                k.replace('_', "-")
            ));
        }
        lv.insert(k, x);
    }
    let (ib, iw, ob, ow) = (
        lv["levels_in_black"],
        lv["levels_in_white"],
        lv["levels_out_black"],
        lv["levels_out_white"],
    );
    if ib >= iw {
        die(format!(
            "--levels-in-black {ib} must be less than --levels-in-white {iw}"
        ));
    }
    if ob >= ow {
        die(format!(
            "--levels-out-black {ob} must be less than --levels-out-white {ow}"
        ));
    }
    let tint = vals["tint"];
    let (gm, rm, bm) = (-tint, tint / 2.0, tint / 2.0);
    let num = |v: f64| crate::decision::no_negative_zero(g(v), "0");
    let (l, gn) = (num(vals["lift"]), num(vals["gain"]));
    let mut rgb = vec![format!("exposure=exposure={}", num(vals["exposure"]))];
    if vals["temperature"] != 6500.0 {
        rgb.push(format!(
            "colortemperature=temperature={}",
            g(vals["temperature"])
        ));
    }
    rgb.push(format!(
        "colorbalance=rs={l}:gs={l}:bs={l}:rm={}:gm={}:bm={}:rh={gn}:gh={gn}:bh={gn}",
        num(rm),
        num(gm),
        num(bm)
    ));
    let mut terms = vec![
        rgb_stage(&rgb, out_fmt, matrix, own.is_some()),
        format!(
            "eq=contrast={}:saturation={}:gamma={}",
            g(vals["contrast"]),
            g(vals["saturation"]),
            g(vals["gamma"])
        ),
    ];
    let mut rgb2: Vec<String> = vec![];
    if (ib, iw, ob, ow) != (0, 255, 0, 255) {
        let (rimin, rimax) = (g(ib as f64 / 255.0), g(iw as f64 / 255.0));
        let (romin, romax) = (g(ob as f64 / 255.0), g(ow as f64 / 255.0));
        rgb2.push(format!(
            "colorlevels=rimin={rimin}:gimin={rimin}:bimin={rimin}:rimax={rimax}:gimax={rimax}:bimax={rimax}:romin={romin}:gomin={romin}:bomin={romin}:romax={romax}:gomax={romax}:bomax={romax}"
        ));
    }
    if let Some(c) = curves {
        rgb2.push(format!("curves=preset={c}"));
    }
    if !rgb2.is_empty() {
        terms.push(rgb_stage(&rgb2, out_fmt, matrix, false));
    }
    terms.join(",")
}

/// The LUT converts RGB between spaces. The two YUV matrices need not match.
pub(super) fn transform_legs(meta: &Value, fmt: &str, target: &str) -> (String, String) {
    let input = if is_rgb(meta) {
        "format=gbrpf32le".into()
    } else {
        let matrix = match meta["video"]["color_space"].as_str() {
            Some("smpte170m" | "bt470bg") => "bt601",
            Some("bt2020nc") => "bt2020",
            Some("smpte240m") => "smpte240m",
            Some("fcc") => "fcc",
            Some("bt709" | "unknown") | None => "bt709",
            Some(other) => die(format!("unsupported LUT input matrix {other}")),
        };
        format!("scale=in_color_matrix={matrix},format=gbrpf32le")
    };
    let output = match target {
        "bt2020-pq" | "bt2020-hlg" => "bt2020",
        other => other,
    };
    (
        input,
        format!("scale=out_color_matrix={output}:out_range=tv,format={fmt}"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grade_converts_back_with_the_same_matrix_and_keeps_stage_order() {
        let fv = |key: &str| CORRECTION.iter().find(|row| row.0 == key).unwrap().1;
        let iv = |key: &str| {
            if key == "levels_in_black" {
                16
            } else {
                LEVELS.iter().find(|row| row.0 == key).unwrap().1
            }
        };
        let filters = correction_chain(&fv, &iv, Some("vintage".into()), "yuv420p", Some("bt709"));
        assert!(filters.starts_with("format=gbrpf32le,exposure="));
        assert_eq!(filters.matches("out_color_matrix=bt709").count(), 2);
        assert_eq!(filters.matches("in_color_matrix=bt709").count(), 1);
        let (_, after_eq) = filters.split_once("eq=contrast=").unwrap();
        let (_, after_levels) = after_eq.split_once("colorlevels=").unwrap();
        assert!(after_levels.contains("curves=preset=vintage"));
        assert!(!filters.contains("colortemperature"));
    }
}
