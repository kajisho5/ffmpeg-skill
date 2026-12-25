//! crop: a port of ffmpeg-skill's crop.py, an alias of fit.py --rect: one exact pixel rectangle
//! of the displayed frame (a non-square-pixel source squared first), --width/--height even and the
//! box inside the frame (refused, never rounded), an odd --x/--y taken as given (crop's exact=1),
//! centred when --x/--y are left out; a VFR source (or --fps) conformed, subtitle and data streams
//! kept where the container takes them. tests/compare.py runs both on the same inputs.

use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse};
use crate::decision::X264_PRESETS;
use crate::fitting::{RectCall, crop_rect, rect_numbers};
use crate::py::repr;
use crate::state::die;

const TOOL: &str = "crop";

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(&["--rect"], "rect", Ty::Str, "", Val::None),
        opt(
            &["--x"],
            "x",
            Ty::Int,
            "left edge of the crop rectangle, in source pixels (with --y; both left out: centred)",
            Val::None,
        ),
        opt(
            &["--y"],
            "y",
            Ty::Int,
            "top edge of the crop rectangle, in source pixels",
            Val::None,
        ),
        opt(
            &["--width"],
            "width",
            Ty::Int,
            "crop width in px (must be even); a size WxH is --width W --height H",
            Val::None,
        ),
        opt(
            &["--height"],
            "height",
            Ty::Int,
            "crop height in px (must be even)",
            Val::None,
        ),
        opt(&["--center"], "center", Ty::Flag, "", Val::Bool(false)),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
        opt(
            &["--fps"],
            "fps",
            Ty::Fps,
            "force a constant output frame rate (recommended for VFR sources)",
            Val::None,
        ),
    ];
    o.extend(common(18));
    o
}

pub fn main() {
    let opts = options();
    let mut a = parse(TOOL, &opts);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let fps = a.rate("fps");
    let num = |d: &str| a.int(d).map(|v| (v, v.to_string()));
    let (mut x, mut y, mut w, mut h) = (num("x"), num("y"), num("width"), num("height"));
    if let Some(rect) = a.str("rect") {
        let nums = rect_numbers(&rect);
        if nums.is_none() || x.is_some() || y.is_some() || w.is_some() || h.is_some() {
            die(format!(
                "give the box as --rect W:H:X:Y or W:H (centred), or as --width --height [--x --y], got {}",
                repr(&rect)
            ));
        }
        let mut it = nums.unwrap().into_iter();
        w = it.next();
        h = it.next();
        x = it.next();
        y = it.next();
    }
    let center = a.flag("center");
    if w.is_none() || h.is_none() || x.is_none() != y.is_none() || (center && x.is_some()) {
        die(
            "give the box as --width W --height H, with --x X --y Y for its corner or neither (centred), or as --rect W:H:X:Y",
        );
    }
    crop_rect(
        &RectCall {
            input: &a.input,
            output: a.str("output"),
            suffix: "crop",
            crf,
            preset: &preset,
            fps,
        },
        w.unwrap(),
        h.unwrap(),
        x,
        y,
    );
}
