//! BT.709 display RGB (gamma 2.4) to Lab D65, CIEDE2000 with unit weights.
use super::Rgb;
use serde_json::{Value, json};
fn lab(rgb: Rgb) -> Rgb {
    let lin = rgb.map(|n| n.powf(2.4));
    let [x, y, z] = [
        [0.4123908, 0.3575843, 0.1804808],
        [0.2126390, 0.7151687, 0.0721923],
        [0.0193308, 0.1191948, 0.9505322],
    ]
    .map(|row| {
        let n = row.iter().zip(lin).map(|(x, y)| x * y).sum::<f64>() / row.iter().sum::<f64>();
        if n > (6.0_f64 / 29.).powi(3) {
            n.cbrt()
        } else {
            n / (3. * (6.0_f64 / 29.).powi(2)) + 4. / 29.
        }
    });
    [116. * y - 16., 500. * (x - y), 200. * (y - z)]
}
fn distance([l, a, b]: Rgb, [k, u, v]: Rgb) -> f64 {
    let weight = |c: f64| (c.powi(7) / (c.powi(7) + 25.0_f64.powi(7))).sqrt();
    let scale = 1. + 0.5 * (1. - weight((a.hypot(b) + u.hypot(v)) / 2.));
    let hue = |x: f64, y: f64| y.atan2(x).to_degrees().rem_euclid(360.);
    let (c, d, h, j) = (
        (a * scale).hypot(b),
        (u * scale).hypot(v),
        hue(a * scale, b),
        hue(u * scale, v),
    );
    let (dh, hm) = if c * d == 0. {
        (0., h + j)
    } else if (j - h).abs() <= 180. {
        (j - h, (h + j) / 2.)
    } else {
        (
            j - h - 360. * (j - h).signum(),
            ((h + j) / 2. + 180.) % 360.,
        )
    };
    let cos = |x: f64| x.to_radians().cos();
    let t = 1. - 0.17 * cos(hm - 30.) + 0.24 * cos(2. * hm) + 0.32 * cos(3. * hm + 6.)
        - 0.20 * cos(4. * hm - 63.);
    let cm = (c + d) / 2.;
    let ll = ((l + k) / 2. - 50.).powi(2);
    let dl = (k - l) / (1. + 0.015 * ll / (20. + ll).sqrt());
    let dc = (d - c) / (1. + 0.045 * cm);
    let hh = 2. * (c * d).sqrt() * (dh / 2.).to_radians().sin() / (1. + 0.015 * cm * t);
    let rt = -2.
        * weight(cm)
        * (60. * (-((hm - 275.) / 25.).powi(2)).exp())
            .to_radians()
            .sin();
    (dl * dl + dc * dc + hh * hh + rt * dc * hh).sqrt()
}
pub(super) fn residual(a: &[Rgb], b: &[Rgb]) -> Value {
    let mut d: Vec<_> = a
        .iter()
        .zip(b)
        .map(|(&r, &s)| distance(lab(r), lab(s)))
        .collect();
    d.sort_by(f64::total_cmp);
    let n = d.len();
    let r = |x: f64| (x * 1e4).round_ties_even() / 1e4;
    json!({"metric":"CIEDE2000","samples":n,"mean":r(d.iter().sum::<f64>()/n as f64),"p95":r(d[n*95/100]),"max":r(d[n-1])})
}
#[test]
fn sharma_pair() {
    assert!((distance([50., 2.6772, -79.7751], [50., 0., -82.7485]) - 2.0425).abs() < 0.00005)
}
