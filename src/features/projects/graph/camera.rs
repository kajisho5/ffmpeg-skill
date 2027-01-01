//! Sample the exact look frames used in the old workflow. Estimate a transform,
//! apply its cube through color, then measure the actual encoded frame again.
use super::*;
use serde::Deserialize;
use std::fmt::Write;
mod delta;
type Rgb = [f64; 3];
type Rect = [f64; 4];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    reference_path: String,
    #[serde(default)]
    reference_at: f64,
    #[serde(default)]
    at: f64,
    patches: Option<String>,
    model: Option<String>,
    lut_size: Option<usize>,
    #[serde(default)]
    audio_stream: u32,
}
fn patches(s: &str) -> Result<Vec<[Rect; 2]>, String> {
    fn rect(s: &str) -> Result<Rect, String> {
        let v: Rect = s
            .split(',')
            .map(|c| c.trim().parse::<f64>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "invalid rectangle")?
            .try_into()
            .map_err(|_| "expected x,y,w,h")?;
        let [x, y, w, h] = v;
        if x >= 0. && y >= 0. && w > 0. && h > 0. && x + w <= 1. && y + h <= 1. {
            Ok(v)
        } else {
            Err("patch outside image".into())
        }
    }
    if s.split(';').count() > 64 {
        return Err("at most 64 patches".into());
    }
    s.split(';')
        .map(|p| {
            let (a, b) = p.split_once('/').unwrap_or((p, p));
            Ok([rect(a)?, rect(b)?])
        })
        .collect()
}
fn sample(
    path: &str,
    at: f64,
    out: &str,
    rects: &[[Rect; 2]],
    index: usize,
) -> Result<(Vec<Rgb>, usize, Value), String> {
    let meta = media::tool("probe", &[path.into()])?;
    if meta["video"]["hdr"] != false
        || !(0.0..=86400.).contains(&at)
        || !meta["duration"].as_f64().is_some_and(|x| at < x)
    {
        return Err("MATCH_CAMERA needs an in-range SDR frame".into());
    }
    let data = media::tool(
        "look",
        &[
            path.into(),
            format!("--at={at:.3}"),
            "--width=320".into(),
            "--no-timecode".into(),
            "-o".into(),
            out.into(),
        ],
    )?;
    let f = data["outputs"][0]
        .as_str()
        .or_else(|| data["output"].as_str())
        .ok_or("missing extracted frame")?;
    let raw = std::fs::read(f).map_err(|e| e.to_string())?;
    let img = tiny_skia::Pixmap::decode_png(&raw).map_err(|e| e.to_string())?;
    let (w, h) = (img.width() as usize, img.height() as usize);
    if w != 320 || h < 1 {
        return Err(format!(
            "MATCH_CAMERA compares pictures at least 320 wide, and {path} is {w}x{h}: enlarge it first (ffmpeg-skill edit --size)"
        ));
    }
    let mut samples = vec![];
    let mut add = |x0, y0, x1, y1| {
        let mut sum = [0.; 3];
        for y in y0..y1 {
            for x in x0..x1 {
                let i: usize = (y * w + x) * 4;
                for (k, v) in sum.iter_mut().enumerate() {
                    *v += img.data()[i + k] as f64 / 255.;
                }
            }
        }
        samples.push(sum.map(|n| n / ((x1 - x0) * (y1 - y0)) as f64))
    };
    if rects.is_empty() {
        for y in 0..h / 8 {
            for x in 0..w / 8 {
                add(x * 8, y * 8, x * 8 + 8, y * 8 + 8)
            }
        }
    } else {
        for r in rects {
            let [x, y, a, b] = r[index];
            let px = |v: f64, n: usize| (v * n as f64).round_ties_even() as usize;
            let (x0, y0) = (px(x, w), px(y, h));
            if x0 >= w || y0 >= h {
                return Err("empty patch after rounding".into());
            }
            add(x0, y0, px(x + a, w).max(x0 + 1), px(y + b, h).max(y0 + 1))
        }
    }
    Ok((samples, h, json!({"at":at,"sha256":super::sha(&raw)})))
}
#[derive(serde::Serialize)]
struct Curve {
    knots: Vec<[f64; 2]>,
    line: [f64; 2],
}
impl Curve {
    fn fit(input: &[Rgb], reference: &[Rgb], k: usize) -> Self {
        let mut pairs: Vec<_> = input
            .iter()
            .zip(reference)
            .map(|(a, b)| (a[k], b[k]))
            .collect();
        pairs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let n = pairs.len() as f64;
        let (mx, my) = (
            pairs.iter().map(|x| x.0).sum::<f64>() / n,
            pairs.iter().map(|x| x.1).sum::<f64>() / n,
        );
        let sxx = pairs.iter().map(|(x, _)| (x - mx).powi(2)).sum::<f64>();
        let slope = if sxx <= 1e-12 {
            1.
        } else {
            pairs.iter().map(|(x, y)| (x - mx) * (y - my)).sum::<f64>() / sxx
        };
        let lo = pairs[0].0;
        let width = (pairs.last().unwrap().0 - lo) / 64.;
        let mut bins = [[0.; 3]; 64];
        for (x, y) in pairs {
            let i = if width == 0. {
                0
            } else {
                (((x - lo) / width) as usize).min(63)
            };
            bins[i][0] += x;
            bins[i][1] += y;
            bins[i][2] += 1.;
        }
        let mut knots = vec![];
        let mut blocks: Vec<(f64, f64, usize)> = vec![];
        for [x, y, w] in bins.into_iter().filter(|v| v[2] > 0.) {
            knots.push([round6(x / w), 0.]);
            blocks.push((y / w, w, 1));
            while blocks.len() > 1 && blocks[blocks.len() - 2].0 > blocks.last().unwrap().0 {
                let (b, v, d) = blocks.pop().unwrap();
                let (a, u, c) = blocks.pop().unwrap();
                blocks.push(((a * u + b * v) / (u + v), u + v, c + d))
            }
        }
        let mut pos = 0;
        for (y, _, count) in blocks {
            for knot in &mut knots[pos..pos + count] {
                knot[1] = round6(y)
            }
            pos += count;
        }
        Self {
            knots,
            line: [round6(slope), round6(my - slope * mx)],
        }
    }
    fn eval(&self, v: f64) -> f64 {
        let [m, b] = self.line;
        if self.knots.len() == 1 {
            return m * v + b;
        }
        let i = self.knots.partition_point(|p| p[0] <= v);
        if i == 0 || i == self.knots.len() {
            let [x, y] = self.knots[i.saturating_sub(1)];
            return y + m * (v - x);
        }
        let [x, y] = self.knots[i - 1];
        let [a, b] = self.knots[i];
        y + (b - y) * (v - x) / (a - x)
    }
}
fn round6(x: f64) -> f64 {
    format!("{x:.6}").parse().unwrap()
}
enum Fit {
    Curves([Curve; 3]),
    Matrix([[f64; 4]; 3]),
}
impl Fit {
    fn apply(&self, c: Rgb) -> Rgb {
        std::array::from_fn(|i| {
            match self {
                Self::Curves(f) => f[i].eval(c[i]),
                Self::Matrix(m) => {
                    let [x, y, z, d] = m[i];
                    x * c[0] + y * c[1] + z * c[2] + d
                }
            }
            .clamp(0., 1.)
        })
    }
}
pub(super) fn run(src: &str, dst: &str, p: &Value) -> Answer {
    let req = Request::deserialize(p).map_err(|e| e.to_string())?;
    let n = req.lut_size.unwrap_or(33);
    if !matches!(n, 17 | 33 | 65) || req.audio_stream != 0 {
        return Err("expected LUT size 17/33/65 and first audio stream".into());
    }
    let dir = media::Stage::new(dst)?;
    let path = checked(&req.reference_path, false)?;
    let rects = req
        .patches
        .as_deref()
        .map(patches)
        .transpose()?
        .unwrap_or_default();
    let (a, h, fa) = sample(&path, req.reference_at, &dir.file("reference"), &rects, 0)?;
    let (b, h2, fb) = sample(src, req.at, &dir.file("input"), &rects, 1)?;
    if (h != h2 && rects.is_empty()) || a.len() < 2 {
        return Err("need two or more aligned samples, use patches for different framing".into());
    }
    let (f, model) = match req.model.as_deref().unwrap_or("curves") {
        "matrix" => {
            let model = native::lookup("color-grading/matrix").unwrap().1(
                &json!({"reference":a,"target":b}),
            )?;
            (
                Fit::Matrix(Deserialize::deserialize(&model["matrix"]).map_err(|e| e.to_string())?),
                model,
            )
        }
        "curves" => {
            let c = std::array::from_fn(|i| Curve::fit(&b, &a, i));
            let model = json!({"model":"curves","curves":c});
            (Fit::Curves(c), model)
        }
        _ => return Err("expected curves or matrix".into()),
    };
    let mut cube = format!("TITLE \"color-grading MATCH_CAMERA\"\nLUT_3D_SIZE {n}\n");
    for blue in 0..n {
        for green in 0..n {
            for red in 0..n {
                let [r, g, b] = f.apply([red, green, blue].map(|v| v as f64 / (n - 1) as f64));
                writeln!(cube, "{r:.6} {g:.6} {b:.6}").unwrap()
            }
        }
    }
    let mut res = super::apply_cube(src, dst, &dir, &cube, None)?;
    let (actual, ho, fo) = sample(dst, req.at, &dir.file("output"), &rects, 1)?;
    if ho != h2 || actual.len() != a.len() {
        return Err("output frame geometry changed".into());
    }
    let pred: Vec<_> = b.iter().map(|x| f.apply(*x)).collect();
    res["measurements"] = json!({"analysis_width":320,"fit":model,"frames":{"reference":fa,"input":fb,"output":fo},"lut_sha256":sha(cube.as_bytes()),"delta_e2000":{"before":delta::residual(&a,&b),"fit":delta::residual(&a,&pred),"after":delta::residual(&a,&actual)}});
    Ok(res)
}
