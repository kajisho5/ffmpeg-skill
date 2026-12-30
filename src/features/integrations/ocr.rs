//! Tesseract 5 TSV in source pixel coordinates. Do not let Tesseract interpret
//! a text file as an input list: pass it a decoded PNG only.
use super::*;

fn media(name: &str, args: &[String]) -> Outcome {
    super::super::media::tool_with_kind(name, args).map_err(|(kind, msg)| match kind.as_str() {
        "input" | "usage" => msg.into(),
        "dependency" => Problem::dependency(msg),
        "verification" => Problem::verification(msg),
        _ => Problem::execution(msg),
    })
}

use std::collections::BTreeMap;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    input: String,
    lang: String,
    at: Option<Vec<f64>>,
    psm: Option<u8>,
    level: Option<String>,
    min_score: Option<f64>,
    vertical: Option<bool>,
    analysis_width: Option<u32>,
}
fn cjk(c: char) -> bool {
    matches!(c,'　'..='ヿ'|'㐀'..='䶿'|'一'..='鿿'|'＀'..='￯')
}
#[derive(Default)]
struct Group {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
    conf: f64,
    label: String,
    count: u32,
}
fn parse(tsv: &str, lang: &str, level: &str, min: f64) -> Answer {
    let mut groups = BTreeMap::new();
    let mut size = None;
    for (i, row) in tsv.lines().skip(1).enumerate() {
        let f: Vec<_> = row.splitn(12, '\t').collect();
        if f.len() != 12 {
            return Err("incomplete OCR row".into());
        }
        let num = |j: usize| f[j].parse::<u32>().map_err(|_| "bad OCR coordinate");
        if f[0] == "1" {
            let dims = (num(8)?, num(9)?);
            if dims.0 == 0 || dims.1 == 0 || size.replace(dims).is_some() {
                return Err("expected one page".into());
            }
        }
        if f[0] != "5" || f[11].trim().is_empty() {
            continue;
        }
        let conf = f[10].parse::<f64>().map_err(|_| "bad confidence")?;
        let (x, y, w, h) = (num(6)?, num(7)?, num(8)?, num(9)?);
        let (width, height) = size.ok_or("missing page")?;
        if !(0.0..=100.).contains(&conf)
            || w == 0
            || h == 0
            || x >= width
            || y >= height
            || w > width - x
            || h > height - y
        {
            return Err("invalid OCR word".into());
        }
        let key = if level == "word" {
            (0, 0, 0, i)
        } else {
            (num(2)?, num(3)?, num(4)?, 0)
        };
        let g = groups.entry(key).or_insert_with(|| Group {
            left: x,
            top: y,
            ..Default::default()
        });
        g.left = g.left.min(x);
        g.top = g.top.min(y);
        g.right = g.right.max(x + w);
        g.bottom = g.bottom.max(y + h);
        g.conf += conf;
        g.count += 1;
        let word = f[11].trim();
        if !g.label.is_empty()
            && !(g.label.chars().last().is_some_and(cjk) && word.chars().next().is_some_and(cjk))
        {
            g.label.push(' ')
        }
        g.label.push_str(word);
    }
    let (width, height) = size.ok_or("missing OCR page")?;
    let mut detections = Vec::new();
    for g in groups.into_values() {
        let score = format!("{:.4}", g.conf / f64::from(g.count) / 100.)
            .parse::<f64>()
            .unwrap();
        if score >= min {
            detections.push(json!({"label":g.label,"box":[g.left,g.top,g.right-g.left,g.bottom-g.top],"score":score,"words":g.count,"lang":lang}))
        }
    }
    Ok(json!({"width":width,"height":height,"detections":detections}))
}
pub(super) fn run(v: &Value) -> Outcome {
    let j: Job = decode(v)?;
    let level = j.level.as_deref().unwrap_or("line");
    let min = j.min_score.unwrap_or(0.);
    let vertical = j.vertical.unwrap_or(false);
    let psm = j.psm.unwrap_or(if vertical { 5 } else { 6 });
    let times = j.at.unwrap_or_else(|| vec![0.]);
    if times.is_empty()
        || times.len() > 512
        || !matches!(level, "word" | "line")
        || !(0.0..=1.).contains(&min)
        || !(3..=13).contains(&psm)
    {
        return Err("expected 1..512 timestamps, word or line, score 0..1 and psm 3..13".into());
    }
    let path = os::abspath(&j.input);
    regular(&path)?;
    if j.lang
        .split('+')
        .any(|l| l.is_empty() || !l.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
    {
        return Err("invalid tesseract language".into());
    }
    let bin = required("tesseract")?;
    let avail = runner::capture_plain(&[bin.clone(), "--list-langs".into()], Some(10.), false)
        .ok_or_else(|| Problem::execution("tesseract timeout"))?;
    if avail.code != 0 {
        return Err(Problem::execution(avail.stderr));
    }
    let mut langs = vec![];
    if vertical && !j.lang.split('+').any(|l| matches!(l, "jpn" | "jpn_vert")) {
        langs.push("jpn_vert")
    }
    for l in j.lang.split('+') {
        let l = if vertical && l == "jpn" {
            "jpn_vert"
        } else {
            l
        };
        if !langs.contains(&l) {
            langs.push(l)
        }
    }
    for l in &langs {
        if !avail.stdout.lines().any(|s| s.trim() == *l) {
            return Err(Problem::dependency(format!(
                "missing tesseract traineddata: {l}"
            )));
        }
    }
    let lang = langs.join("+");
    required("ffprobe")?;
    required("ffmpeg")?;
    let meta = media("probe", std::slice::from_ref(&path))?;
    let width = meta["video"]["display_width"]
        .as_u64()
        .ok_or("missing video width")?;
    let height = meta["video"]["display_height"]
        .as_u64()
        .ok_or("missing video height")?;
    let sample_width = j.analysis_width.map_or(width, u64::from);
    if !(16..=16384).contains(&sample_width)
        || width == 0
        || height == 0
        || sample_width * height > 16384 * width
    {
        return Err("invalid OCR analysis dimensions".into());
    }
    let stage = Stage::new(&os::path_join(&os::temp_root(), "ocr"))?;
    let mut frames = vec![];
    for (i, t) in times.into_iter().enumerate() {
        if !(0.0..86400.).contains(&t)
            || t > 0. && !meta["duration"].as_f64().is_some_and(|d| t < d)
        {
            return Err(format!("timestamp outside input: {t}").into());
        }
        let data = media(
            "look",
            &[
                path.clone(),
                format!("--at={t}"),
                format!("--width={sample_width}"),
                "--no-timecode".into(),
                "-o".into(),
                stage.file(&format!("frame{i}")),
            ],
        )?;
        let frame = data["outputs"][0]
            .as_str()
            .or_else(|| data["output"].as_str())
            .ok_or_else(|| Problem::verification("missing frame"))?;
        let cmd = [
            &bin[..],
            frame,
            "stdout",
            "-l",
            &lang,
            "--psm",
            &psm.to_string(),
            "--oem",
            "1",
            "-c",
            "tessedit_create_tsv=1",
            "-c",
            "tessedit_create_txt=0",
        ]
        .map(String::from);
        let out = runner::capture_env(&cmd, Some(120.), false, &[("OMP_THREAD_LIMIT", "1".into())])
            .ok_or_else(|| Problem::execution("tesseract timeout"))?;
        if out.code != 0 {
            return Err(Problem::execution(out.stderr));
        }
        let mut fr = parse(&out.stdout, &lang, level, min).map_err(Problem::verification)?;
        if j.analysis_width.is_some() {
            let (sw, sh) = (
                fr["width"].as_f64().unwrap(),
                fr["height"].as_f64().unwrap(),
            );
            for det in fr["detections"].as_array_mut().unwrap() {
                let b = det["box"].as_array_mut().unwrap();
                for (i, x) in b.iter_mut().enumerate() {
                    *x = json!(
                        x.as_f64().unwrap()
                            * if i % 2 == 0 {
                                width as f64 / sw
                            } else {
                                height as f64 / sh
                            }
                    );
                }
            }
            fr["analysis_dimensions"] = json!([sw, sh]);
            fr["width"] = json!(width);
            fr["height"] = json!(height);
        }
        fr["index"] = json!(i);
        fr["t"] = json!(t);
        frames.push(fr);
    }
    Ok(json!({"frames":frames,"runtime":{"engine":"tesseract","psm":psm,"oem":1,"level":level}}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cjk_line_and_confidence() {
        let tsv = "header\n1\t1\t0\t0\t0\t0\t0\t0\t32\t16\t-1\t\n5\t1\t1\t1\t1\t1\t0\t2\t8\t10\t90\t日\n5\t1\t1\t1\t1\t2\t10\t1\t8\t10\t78\t本";
        let line = parse(tsv, "jpn", "line", 0.).unwrap();
        assert_eq!(
            line["detections"][0],
            json!({"box":[0,1,18,11],"label":"日本","words":2,"score":0.84,"lang":"jpn"})
        );
        let words = parse(tsv, "jpn", "word", 0.8).unwrap();
        assert_eq!(words["detections"].as_array().unwrap().len(), 1);
        assert!(parse("header", "jpn", "word", 0.).is_err());
    }
}
