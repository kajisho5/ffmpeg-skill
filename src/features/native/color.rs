//! Fit target camera RGB to reference RGB, with an offset for each channel.
use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Patches {
    reference: Vec<[f64; 3]>,
    target: Vec<[f64; 3]>,
}

pub(super) fn matrix(doc: &Value) -> Answer {
    let Patches { reference, target } = parse(doc)?;
    check(
        reference.len() >= 4 && reference.len() == target.len(),
        "need at least four paired RGB patches",
    )?;
    let mut a = [[0.; 7]; 4];
    for ([r, g, b], to) in target.into_iter().zip(reference) {
        let row = [r, g, b, 1., to[0], to[1], to[2]];
        check(
            row.iter().all(|v| (0.0..=1.0).contains(v)),
            "normalize RGB to [0,1]",
        )?;
        for i in 0..4 {
            for (c, x) in row.iter().enumerate() {
                a[i][c] += row[i] * x
            }
        }
    }
    // Eliminate the three right hand sides with the same partial pivots.
    for i in 0..4 {
        let mut p = i;
        for j in i + 1..4 {
            if a[j][i].abs() > a[p][i].abs() {
                p = j
            }
        }
        check(
            a[p][i].abs() >= 1e-12,
            "matrix_singular: need more distinct colors",
        )?;
        a.swap(p, i);
        let pivot = a[i];
        for (j, row) in a.iter_mut().enumerate() {
            if j == i {
                continue;
            }
            let factor = row[i] / pivot[i];
            for (v, y) in row.iter_mut().zip(pivot) {
                *v -= factor * y
            }
        }
    }
    let matrix: [[f64; 4]; 3] = std::array::from_fn(|c| {
        std::array::from_fn(|i| (a[i][4 + c] / a[i][i] * 1e6).round_ties_even() / 1e6)
    });
    Ok(json!({"model":"matrix","matrix":matrix}))
}

/// color-grading-skill legalize.bake. Red varies fastest in a Resolve cube.
pub(crate) fn bake(profile: &str, knee: f64, size: usize) -> Result<(String, String), String> {
    use std::fmt::Write;
    let (lo, hi) = match profile {
        "bt709" => (0., 1.),
        "ebu-r103" => (-0.01, 1.03),
        _ => return Err("unknown legal range".into()),
    };
    check(
        (0.8..=0.99).contains(&knee) && matches!(size, 17 | 33 | 65 | 129),
        "expected knee 0.8..0.99 and LUT size 17/33/65/129",
    )?;
    let pivot = lo + knee * (hi - lo);
    let headroom = hi - pivot;
    let steps: Vec<_> = (0..size)
        .map(|i| {
            let x = i as f64 / (size - 1) as f64 * 1.25;
            let v = if x > pivot {
                pivot + headroom * ((x - pivot) / headroom).tanh()
            } else {
                x.max(lo)
            };
            format!("{v:.6}")
        })
        .collect();
    let mut cube = format!(
        "TITLE \"color-grading LEGALIZE\"\nLUT_3D_SIZE {size}\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1.25 1.25 1.25\n"
    );
    for b in &steps {
        for g in &steps {
            for r in &steps {
                writeln!(cube, "{r} {g} {b}").unwrap();
            }
        }
    }
    let mut sha = ffskill::sha256::Sha256::default();
    sha.update(cube.as_bytes());
    Ok((cube, sha.hex()))
}
pub(super) fn legal_lut(doc: &Value) -> Answer {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        profile: String,
        knee: f64,
        lut_size: usize,
    }
    let Request {
        profile,
        knee,
        lut_size,
    } = parse(doc)?;
    let (cube, sha) = bake(&profile, knee, lut_size)?;
    Ok(json!({"text":cube,"sha256":sha}))
}
