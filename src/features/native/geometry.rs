//! Rectangles are [left, top, width, height] in displayed pixels.
use super::*;
type Size = [u32; 2];
type Rect = [u32; 4];

fn dimensions([w, h]: Size) -> Result<(), String> {
    check(
        w > 0 && h > 0 && w <= 1_000_000 && h <= 1_000_000,
        "invalid image dimensions",
    )
}
fn inside([x, y, w, h]: Rect, [width, height]: Size) -> bool {
    w > 0 && h > 0 && x < width && y < height && w <= width - x && h <= height - y
}
pub(super) fn place(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        canvas: Size,
        size: Size,
        margin: u32,
        reserved: Vec<Rect>,
    }
    let Input {
        canvas,
        size,
        margin: m,
        reserved,
    } = parse(doc)?;
    dimensions(canvas)?;
    dimensions(size)?;
    check(
        reserved.iter().all(|r| inside(*r, canvas)),
        "reserved rectangle outside canvas",
    )?;
    let [w, h] = size;
    check(
        m <= canvas[0].min(canvas[1]) / 2 && w <= canvas[0] - 2 * m && h <= canvas[1] - 2 * m,
        "no room within margins",
    )?;
    let right = canvas[0] - w - m;
    let bottom = canvas[1] - h - m;
    for y in [bottom, m, (bottom + m) / 2] {
        for x in [m, right, (right + m) / 2] {
            if reserved
                .iter()
                .all(|&[l, t, a, b]| x + w <= l || l + a <= x || y + h <= t || t + b <= y)
            {
                return Ok(json!({"rect":[x,y,w,h]}));
            }
        }
    }
    Err("all nine anchors overlap reserved areas".into())
}

pub(super) fn crop(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        source: Size,
        output: Size,
        focus: Rect,
    }
    let Input {
        source,
        output,
        focus,
    } = parse(doc)?;
    dimensions(source)?;
    dimensions(output)?;
    check(inside(focus, source), "invalid focus")?;
    let [mut a, mut b] = output;
    while b != 0 {
        (a, b) = (b, a % b)
    }
    let [w, h] = output.map(|v| v / a);
    let k = (source[0] / w).min(source[1] / h);
    let [w, h] = [k * w, k * h];
    let [x, y, fw, fh] = focus;
    check(
        fw <= w && fh <= h,
        "focus does not fit an exact aspect crop",
    )?;
    let left = x.saturating_sub((w - fw) / 2).min(source[0] - w);
    let top = y.saturating_sub((h - fh) / 2).min(source[1] - h);
    Ok(json!({"crop":[left,top,w,h],"scale":output}))
}

pub(super) fn map(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        source: Size,
        model: Size,
        boxes: Vec<[f64; 4]>,
    }
    let Input {
        source,
        model,
        boxes,
    } = parse(doc)?;
    dimensions(source)?;
    dimensions(model)?;
    let [w, h] = source.map(f64::from);
    let [mw, mh] = model.map(f64::from);
    let s = (mw / w).min(mh / h);
    let dx = (mw - w * s) / 2.;
    let dy = (mh - h * s) / 2.;
    let mut out = vec![];
    for [x, y, bw, bh] in boxes {
        check(
            x >= 0. && y >= 0. && bw > 0. && bh > 0. && x + bw <= mw && y + bh <= mh,
            "box outside model input",
        )?;
        let [l, r] = [x, x + bw].map(|a| ((a - dx) / s).clamp(0., w));
        let [t, b] = [y, y + bh].map(|a| ((a - dy) / s).clamp(0., h));
        out.push((r > l && b > t).then_some([l, t, r - l, b - t]));
    }
    Ok(json!({"boxes":out}))
}
