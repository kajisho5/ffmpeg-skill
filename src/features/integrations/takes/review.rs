//! Measure the decoded delivery file. A human still has to review the edit.
use super::*;

pub(super) fn rms(dir: &str, path: &str, track: u32, start: f64, end: f64) -> Result<f64, String> {
    let data = ff(
        dir,
        &[
            "-ss",
            &start.to_string(),
            "-t",
            &(end - start).to_string(),
            "-i",
            path,
            "-map",
            &format!("0:a:{track}"),
            "-vn",
            "-af",
            "astats=metadata=1:reset=0,ametadata=print:key=lavfi.astats.Overall.RMS_level:file=-",
            "-f",
            "null",
            "-",
        ],
    )?;
    String::from_utf8_lossy(&data)
        .lines()
        .rev()
        .find_map(|s| s.strip_prefix("lavfi.astats.Overall.RMS_level="))
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|v| v.is_finite() || *v == f64::NEG_INFINITY)
        .ok_or_else(|| format!("missing RMS at {start}"))
}
pub(super) fn inspect(dir: &str, path: &str, m: &Meta, words: &[Word], ranges: &[Value]) -> Answer {
    let mut samples = vec![];
    let span = m.duration.min(2.);
    let n = if m.duration <= 2. { 1 } else { 5 };
    for i in 0..n {
        let start = (m.duration - span) * f64::from(i) / 4.;
        let image = timeline::picture(
            dir,
            path,
            m,
            start,
            start + span,
            words,
            None,
            &format!("sample-{i}"),
            8,
        )?;
        samples.push(json!({"start":start,"end":start+span,"image":image}));
    }
    let mut sections = vec![];
    let mut loudest = f64::NEG_INFINITY;
    for (i, r) in ranges.iter().enumerate() {
        let start = r["output_start"].as_f64().unwrap();
        let end = ranges
            .get(i + 1)
            .map_or(m.duration, |r| r["output_start"].as_f64().unwrap());
        let db = rms(dir, path, 0, start, end)?;
        loudest = loudest.max(db);
        sections.push(json!({"start":start,"end":end,"rms_dbfs":db,"silent":db==f64::NEG_INFINITY,"beat":r["beat"]}));
    }
    for s in &mut sections {
        s["check_level"] = json!(s["rms_dbfs"].as_f64().is_none_or(|v| loudest - v >= 15.));
    }
    let (lufs, peak) =
        ffskill::analysis::measure_loudness(path).ok_or("missing output loudness measurement")?;
    let status = |n: f64, pass: bool| {
        if !n.is_finite() {
            "not_measured"
        } else if pass {
            "pass"
        } else {
            "fail"
        }
    };
    let checks = json!([
        {"id":"loudness","status":status(lufs,(lufs+14.).abs()<=1.),"measured":lufs,"target":"-14 ±1 LUFS"},
        {"id":"true_peak","status":status(peak,peak<= -1.),"measured":peak,"target":"<= -1 dBTP"}
    ]);
    Ok(
        json!({"checks":checks,"samples":samples,"sections":sections,"integrated_lufs":lufs,"true_peak_dbtp":peak,"check_loudness":!lufs.is_finite()||!peak.is_finite()||(lufs+14.).abs()>1.||peak > -1.}),
    )
}

pub(super) fn placements(
    dir: &str,
    path: &str,
    m: &Meta,
    words: &[Word],
    overlays: &[Overlay],
) -> Answer {
    let mut rows = vec![];
    for (i, ov) in overlays.iter().enumerate() {
        let start = ov.start(words)?;
        let end = start + ov.duration;
        let mut windows = vec![];
        let points = if ov.duration <= 2. {
            vec![(start, end)]
        } else {
            vec![(start, start + 1.), (end - 1., end)]
        };
        for (j, (a, b)) in points.into_iter().enumerate() {
            let left = (a - 0.25).max(0.);
            let right = (b + 0.25).min(m.duration);
            let image = timeline::picture(
                dir,
                path,
                m,
                left,
                right,
                words,
                None,
                &format!("overlay-{i}-{j}"),
                8,
            )?;
            windows.push(json!({"start":left,"end":right,"image":image}));
        }
        rows.push(
            json!({"index":i,"start":start,"end":end,"samples":windows,"status":"needs_review"}),
        );
    }
    Ok(json!(rows))
}
