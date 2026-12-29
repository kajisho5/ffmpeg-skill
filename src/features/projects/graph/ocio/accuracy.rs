//! Compare tetrahedral interpolation of the actual six-decimal cube with a
//! separate float32 OCIO CPU transform, in 10-bit code values.
use super::*;
type Pixel = [f64; 3];
const PATCHES: [[u8; 3]; 24] = [
    [115, 82, 68],
    [194, 150, 130],
    [98, 122, 157],
    [87, 108, 67],
    [133, 128, 177],
    [103, 189, 170],
    [214, 126, 44],
    [80, 91, 166],
    [193, 90, 99],
    [94, 60, 108],
    [157, 188, 64],
    [224, 163, 46],
    [56, 61, 150],
    [70, 148, 73],
    [175, 54, 60],
    [231, 199, 31],
    [187, 86, 149],
    [8, 133, 161],
    [243, 243, 242],
    [200, 200, 200],
    [160, 160, 160],
    [122, 122, 121],
    [85, 85, 85],
    [52, 52, 52],
];
fn scene() -> Vec<Pixel> {
    let mut v = Vec::new();
    for patch in PATCHES {
        for exposure in [0.25, 0.5, 1., 2., 4.] {
            v.push(patch.map(|x| {
                let t = f64::from(x) / 255.;
                exposure
                    * if t <= 0.04045 {
                        t / 12.92
                    } else {
                        ((t + 0.055) / 1.055).powf(2.4)
                    }
            }))
        }
    }
    for q in -40..=32 {
        v.push([0.18 * 2_f64.powf(f64::from(q) / 4.); 3])
    }
    v
}
fn convert(
    dir: &media::Stage,
    config: &str,
    src: &str,
    dest: &str,
    view: Option<&str>,
    points: &[Pixel],
) -> Result<Vec<Pixel>, String> {
    let converter = os::which("ocioconvert").ok_or("missing ocioconvert")?;
    let ff = os::which("ffmpeg").ok_or("missing ffmpeg")?;
    let count = points.len();
    let id = os::temp_name();
    let pfm = dir.file(&format!("{id}.pfm"));
    let inp = dir.file(&format!("{id}.exr"));
    let out = dir.file(&format!("{id}-converted.exr"));
    let mut raw = format!("PF\n{count} 1\n-1.0\n").into_bytes();
    for c in points.iter().flatten() {
        raw.extend((*c as f32).to_le_bytes())
    }
    files::own(&pfm, raw).map_err(|e| e.to_string())?;
    let exec = |cmd: &[&str]| {
        let args: Vec<_> = cmd.iter().map(|s| s.to_string()).collect();
        let o = runner::capture_env(
            &args,
            Some(30.),
            false,
            &[("OCIO_OPTIMIZATION_FLAGS", "263995331".into())],
        )
        .ok_or("chart timeout")?;
        if o.code != 0 {
            return Err(format!(
                "chart failed: {}",
                o.stderr.chars().take(480).collect::<String>()
            ));
        }
        Ok(o.raw)
    };
    let exr = exec(&[
        &ff,
        "-v",
        "error",
        "-i",
        &pfm,
        "-c:v",
        "exr",
        "-format",
        "float",
        "-f",
        "image2pipe",
        "pipe:1",
    ])?;
    files::own(&inp, exr).map_err(|e| e.to_string())?;
    let mut cmd = vec![
        converter.as_str(),
        "--iconfig",
        config,
        "--bitdepth",
        "float",
    ];
    if view.is_some() {
        cmd.push("--view")
    }
    cmd.extend([inp.as_str(), src, out.as_str(), dest]);
    cmd.extend(view);
    exec(&cmd)?;
    let bytes = exec(&[
        &ff,
        "-v",
        "error",
        "-i",
        &out,
        "-pix_fmt",
        "gbrpf32le",
        "-f",
        "rawvideo",
        "pipe:1",
    ])?;
    if bytes.len() != count * 12 {
        return Err("incomplete chart".into());
    }
    let vals: Vec<_> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f64::from(f32::from_le_bytes(*b)))
        .collect();
    if !vals.iter().all(|c| c.is_finite()) {
        return Err("non-finite chart".into());
    }
    Ok((0..count)
        .map(|i| [vals[2 * count + i], vals[i], vals[count + i]])
        .collect())
}
fn interpolate(values: &[f64], n: usize, p: Pixel) -> Pixel {
    let steps = [1, n, n * n];
    let t = p.map(|c| c * (n - 1) as f64);
    let base = t.map(|x| (x as usize).min(n - 2));
    let mut order = [0, 1, 2];
    let frac = order.map(|i| t[i] - base[i] as f64);
    order.sort_by(|&a, &b| frac[b].total_cmp(&frac[a]));
    let [a, b, c] = order;
    let [x, y, z] = order.map(|i| frac[i]);
    let mut idx = base[0] + n * (base[1] + n * base[2]);
    let mut rgb = [0.; 3];
    for (w, inc) in [
        (1. - x, 0),
        (x - y, steps[a]),
        (y - z, steps[b]),
        (z, steps[c]),
    ] {
        idx += inc;
        for k in 0..3 {
            rgb[k] += w * values[idx * 3 + k]
        }
    }
    rgb
}
pub(super) fn measure(
    dir: &media::Stage,
    p: &Value,
    config: &str,
    dest: &str,
    lut: &str,
    n: usize,
) -> Answer {
    if !p["look"].is_null() {
        return Err("ocioconvert has no named look reference mode".into());
    }
    let src = name(p, "source_space")?;
    let mut points = Vec::new();
    let scene = scene();
    for linear in [
        "Linear Rec.709 (sRGB)",
        "lin_rec709_srgb",
        "lin_rec709",
        "Utility - Linear - sRGB",
    ] {
        if let Ok(data) = convert(dir, config, linear, src, None, &scene) {
            points = data
                .into_iter()
                .filter(|rgb| rgb.iter().all(|x| (0.0..=1.).contains(x)))
                .collect();
            if !points.is_empty() {
                break;
            }
        }
    }
    let chart = if points.is_empty() {
        points = (0..1024).map(|i| [f64::from(i) / 1023.; 3]).collect();
        "code-value grey ramp 0..1 in 1/1023 steps"
    } else {
        "colorchecker24 x 5 exposures + grey ramp (-10..+8 stops), scene-linear Rec.709 encoded into the source space"
    };
    let cpu = convert(dir, config, src, dest, p["view"].as_str(), &points)?;
    let values = lut
        .lines()
        .skip(2)
        .flat_map(str::split_whitespace)
        .map(str::parse::<f64>)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "invalid chart LUT")?;
    if values.len() != 3 * n * n * n {
        return Err("incomplete chart LUT".into());
    }
    let mut worst = 0;
    let mut max = 0.;
    let mut sum = 0.;
    for (i, &point) in points.iter().enumerate() {
        let error = interpolate(&values, n, point)
            .into_iter()
            .zip(cpu[i])
            .map(|(x, y)| (x.clamp(0., 1.) - y.clamp(0., 1.)).abs())
            .fold(0., f64::max);
        if error > max {
            max = error;
            worst = i
        }
        sum += error
    }
    let round = |v: f64| format!("{v:.4}").parse::<f64>().unwrap();
    Ok(
        json!({"measured":true,"chart":chart,"points":points.len(),"worst_point":points[worst].map(|v|format!("{v:.6}").parse::<f64>().unwrap()),"max_error_1023":round(max*1023.),"mean_error_1023":round(sum/points.len() as f64*1023.),"within_1_1023":max*1023.<=1.}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_cube_endpoints_and_tetrahedra() {
        let mut cube = Vec::new();
        for i in 0..8 {
            for mask in [1, 2, 4] {
                cube.push(f64::from(i & mask != 0))
            }
        }
        for a in [0., 0.2, 0.7, 1.] {
            for b in [0., 0.4, 0.9, 1.] {
                for c in [0., 0.3, 0.6, 1.] {
                    let p = [a, b, c];
                    for (x, y) in interpolate(&cube, 2, p).into_iter().zip(p) {
                        assert!((x - y).abs() < 1e-12)
                    }
                }
            }
        }
    }
}
