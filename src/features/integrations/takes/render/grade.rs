// Presets and per-range signalstats thresholds adapted from browser-use/video-use (MIT).
use super::*;
pub(super) fn preset(s: &str) -> Result<&str, String> {
    match s {
        "auto" | "none" => Ok("null"),
        "subtle" => Ok("eq=contrast=1.03:saturation=0.98"),
        "neutral_punch" => Ok(
            "eq=contrast=1.06:brightness=0.0:saturation=1.0,curves=master='0/0 0.25/0.23 0.75/0.77 1/1'",
        ),
        "warm_cinematic" => Ok(
            "eq=contrast=1.12:brightness=-0.02:saturation=0.88,colorbalance=rs=0.02:gs=0.0:bs=-0.03:rm=0.04:gm=0.01:bm=-0.02:rh=0.08:gh=0.02:bh=-0.05,curves=master='0/0 0.25/0.22 0.75/0.78 1/1'",
        ),
        _ if s.strip_prefix("eq=").is_some_and(|eq| {
            eq.split(':').all(|x| {
                x.split_once('=').is_some_and(|(k, v)| {
                    matches!(k, "contrast" | "brightness" | "gamma" | "saturation")
                        && v.parse::<f64>().is_ok_and(f64::is_finite)
                })
            })
        }) =>
        {
            Ok(s)
        }
        _ => Err(format!("unsupported grade: {s}")),
    }
}
pub(super) fn tone(hdr: bool) -> &'static str {
    if hdr {
        "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p,"
    } else {
        ""
    }
}
pub(super) fn auto(
    dir: &str,
    path: &str,
    start: f64,
    duration: f64,
    tone: &str,
) -> Result<(String, Value), String> {
    let graph = format!(
        "fps={:.6}:round=up,{tone}format=yuv420p,signalstats,metadata=print:file=-",
        (10. / duration).clamp(0.5, 10.)
    );
    let raw = ff(
        dir,
        &[
            "-ss",
            &start.to_string(),
            "-t",
            &duration.to_string(),
            "-i",
            path,
            "-map",
            "0:V:0",
            "-an",
            "-vf",
            &graph,
            "-f",
            "null",
            "-",
        ],
    )?;
    let stats = String::from_utf8_lossy(&raw);
    let mean = |key: &str| -> Result<f64, String> {
        let values: Vec<_> = stats
            .lines()
            .filter_map(|l| {
                l.strip_prefix(&format!("lavfi.signalstats.{key}="))?
                    .parse::<f64>()
                    .ok()
                    .filter(|v| v.is_finite())
            })
            .collect();
        if values.is_empty() {
            return Err(format!("no measurement for {key}"));
        }
        Ok(values.iter().sum::<f64>() / values.len() as f64 / 255.)
    };
    let brightness = mean("YAVG")?;
    let range = mean("YMAX")? - mean("YMIN")?;
    let sat = mean("SATAVG")?;
    let contrast = 1.08 - 0.05 * ((range - 0.50) / 0.15).clamp(0., 1.);
    let gamma = if brightness < 0.42 {
        1.10 - 0.08 * ((brightness - 0.30) / 0.12).clamp(0., 1.)
    } else if brightness > 0.60 {
        0.97
    } else {
        1.
    };
    let saturation = if sat < 0.18 {
        1.04
    } else if sat > 0.38 {
        0.96
    } else {
        0.98
    };
    let filter = format!("eq=contrast={contrast:.3}:gamma={gamma:.3}:saturation={saturation:.3}");
    Ok((
        filter,
        json!({"brightness":brightness,"luma_range":range,"saturation":sat}),
    ))
}
