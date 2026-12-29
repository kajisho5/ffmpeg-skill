//! OpenColorIO is an optional native processor. Only the colour table is
//! handed to FFmpeg. Never evaluate a config supplied by a restricted host.
use super::*;
mod accuracy;
use ffskill::runner;
use std::fmt::Write;
fn name<'a>(p: &'a Value, k: &str) -> Result<&'a str, String> {
    let v = text(p, k)?;
    if v.starts_with('-') || v.len() > 512 {
        return Err(format!("invalid {k}"));
    }
    Ok(v)
}
fn cube(raw: &str, n: usize, clamp_after: bool) -> Result<(String, usize), String> {
    let mut out = format!("TITLE \"color-grading OCIO_TRANSFORM\"\nLUT_3D_SIZE {n}\n");
    let mut it = raw
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'));
    if it.next() != Some(format!("LUT_3D_SIZE {n}").as_str()) {
        return Err("unexpected OpenColorIO lattice".into());
    }
    let mut clipped = 0;
    let mut count = 0;
    for line in it {
        let vals = line
            .split_whitespace()
            .map(str::parse::<f64>)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "malformed OCIO sample")?;
        if vals.len() != 3 || !vals.iter().all(|c| c.is_finite()) {
            return Err("expected three finite channels".into());
        }
        for (i, x) in vals.into_iter().enumerate() {
            if !(0.0..=1.).contains(&x) {
                clipped += 1
            }
            let y = if clamp_after {
                x
            } else if x <= 0. {
                0.
            } else {
                x.min(1.)
            };
            write!(out, "{y:.6}{}", if i == 2 { '\n' } else { ' ' }).unwrap()
        }
        count += 1;
    }
    if count != n * n * n {
        return Err("incomplete or oversized OCIO lattice".into());
    }
    Ok((out, clipped))
}
pub(super) fn run(src: &str, dst: &str, p: &Value) -> Answer {
    fields(
        p,
        "config source_space destination_space display view look lut_size output_tags audio_stream clamp_after_interpolation require_one_code",
    )?;
    let flag = |k: &str| {
        p.get(k).map_or(Ok(false), |v| {
            v.as_bool().ok_or_else(|| format!("{k} must be boolean"))
        })
    };
    let strict = flag("require_one_code")?;
    let clamp_after = flag("clamp_after_interpolation")?;
    let n = match p.get("lut_size") {
        None => 65,
        Some(v) => v
            .as_u64()
            .filter(|v| matches!(v, 17 | 33 | 65 | 129 | 161))
            .ok_or("invalid lut_size")? as usize,
    };
    if p.get("audio_stream").is_some_and(|v| v != 0) {
        return Err("OCIO requires first audio stream".into());
    }
    let config = if p.get("config").is_none() {
        "ocio://studio-config-latest"
    } else {
        name(p, "config")?
    };
    let config = if let Some(key) = config.strip_prefix("ocio://") {
        if !key.starts_with("studio-config-") && !key.starts_with("cg-config-")
            || !key
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c))
        {
            return Err("invalid built-in config".into());
        }
        config.to_owned()
    } else {
        if !config.ends_with(".ocio")
            || [
                bounds::ROOTS_ENV,
                bounds::WRITE_ROOTS_ENV,
                bounds::OWNED_ENV,
            ]
            .iter()
            .any(|k| std::env::var_os(k).is_some())
        {
            return Err("file configs require a trusted unrestricted CLI and a .ocio path".into());
        }
        let path = checked(config, false)?;
        let meta = std::fs::metadata(&path).map_err(|e| e.to_string())?;
        if !meta.is_file() || !(1..=16777216).contains(&meta.len()) {
            return Err("invalid config size".into());
        }
        path
    };
    let mut args = vec![
        os::which("ociobakelut").ok_or("missing OpenColorIO tool ociobakelut on PATH")?,
        "--iconfig".into(),
        config.clone(),
        "--inputspace".into(),
        name(p, "source_space")?.into(),
    ];
    let dest = match (
        p["destination_space"].is_null(),
        p["display"].is_null(),
        p["view"].is_null(),
    ) {
        (false, true, true) => {
            let s = name(p, "destination_space")?;
            args.extend(["--outputspace".into(), s.into()]);
            s
        }
        (true, false, false) => {
            let d = name(p, "display")?;
            args.extend(["--displayview".into(), d.into(), name(p, "view")?.into()]);
            d
        }
        _ => return Err("choose a destination space or display and view".into()),
    };
    if !p["look"].is_null() {
        let look = name(p, "look")?;
        if look.contains([',', '|', ':']) {
            return Err("one named look required".into());
        }
        args.extend(["--looks".into(), look.into()])
    }
    let known = match dest {
        "Rec.1886 Rec.709 - Display" | "Gamma 2.4 Encoded Rec.709" | "Camera Rec.709" => {
            Some("bt709")
        }
        "Rec.2100-PQ - Display" => Some("bt2020-pq"),
        "Rec.2100-HLG - Display" => Some("bt2020-hlg"),
        _ => None,
    };
    let tags = if p["output_tags"].is_null() {
        known.ok_or("explicit output_tags required")?
    } else {
        name(p, "output_tags")?
    };
    if known.is_some_and(|v| v != tags) {
        return Err("destination contradicts output_tags".into());
    }
    let expected = match tags {
        "bt709" => ["bt709"; 3],
        "bt601" => ["smpte170m"; 3],
        "bt2020-pq" => ["bt2020nc", "bt2020", "smpte2084"],
        "bt2020-hlg" => ["bt2020nc", "bt2020", "arib-std-b67"],
        _ => return Err("invalid output_tags".into()),
    };
    args.extend([
        "--cubesize".into(),
        n.to_string(),
        "--format".into(),
        "iridas_cube".into(),
        "--stdout".into(),
    ]);
    // OCIO 2.x OPTIMIZATION_DEFAULT, matching getDefaultCPUProcessor().
    // The baker otherwise uses different log/power approximations.
    let data = runner::capture_env(
        &args,
        Some(120.),
        false,
        &[("OCIO_OPTIMIZATION_FLAGS", "263995331".into())],
    )
    .ok_or("OCIO timed out")?;
    if data.code != 0 {
        return Err(format!(
            "ociobakelut failed: {}",
            data.stderr.chars().take(480).collect::<String>()
        ));
    }
    let (lut, outside) = cube(&data.stdout, n, clamp_after)?;
    drop(data);
    let clamped = if clamp_after { 0 } else { outside };
    let dir = media::Stage::new(dst)?;
    let accuracy = accuracy::measure(&dir, p, &config, dest, &lut, n)
        .unwrap_or_else(|reason| json!({"measured":false,"reason":reason}));
    if strict && (accuracy["measured"] != true || accuracy["within_1_1023"] != true) {
        return Err(format!(
            "OCIO chart does not establish one-code accuracy: {accuracy}"
        ));
    }
    let intermediate = dir.file(&format!("graded{}", os::ext_of(dst)));
    let mut res = apply_cube(
        src,
        if tags == "bt709" { dst } else { &intermediate },
        &dir,
        &lut,
    )?;
    if tags != "bt709" {
        res = one_step(
            "color-grading",
            "retag",
            &intermediate,
            dst,
            json!({"target":tags}),
        )?
    }
    for (key, value) in ["color_space", "color_primaries", "color_transfer"]
        .into_iter()
        .zip(expected)
    {
        if res["probe"]["video"][key] != value {
            return Err(format!("unverified OCIO destination {key}"));
        }
    }
    res["measurements"] = json!({"processor":"ociobakelut","config":config,"transform":p,"output_tags":tags,"lut_size":n,"lut_sha256":sha(lut.as_bytes()),"clamped_values":clamped,"out_of_range_nodes_channels":outside,"accuracy":accuracy});
    Ok(res)
}
