//! The two-file engines.worker protocol. Workers may also be standalone
//! executables. The caller never supplies the executable or command line.
use super::*;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    engine_id: String,
    request: Value,
    consent: Option<bool>,
    disclosure: Option<String>,
    acknowledge_ezaudio_training_data: Option<bool>,
}
fn command(domain: &str) -> Result<Vec<String>, String> {
    if let Ok(root) = env::var("FFMPEG_SKILL_WORKERS") {
        if !os::isabs(&root) {
            return Err("FFMPEG_SKILL_WORKERS must be absolute".into());
        }
        let path = os::path_join(&root, &format!("{domain}{}", std::env::consts::EXE_SUFFIX));
        regular(&path)?;
        return Ok(vec![path]);
    }
    let python=env::var("FFMPEG_SKILL_MODEL_PYTHON").ok().filter(|p|os::isabs(p)&&fs::metadata(p).is_ok_and(|m|m.is_file())).ok_or_else(||format!("missing {domain} worker: configure FFMPEG_SKILL_WORKERS or absolute FFMPEG_SKILL_MODEL_PYTHON"))?;
    let module = domain.replace('-', "_");
    Ok(vec![
        python,
        "-I".into(),
        "-B".into(),
        "-m".into(),
        format!("{module}_skill.engines.worker"),
    ])
}
fn list(v: &Value) -> Result<&[Value], String> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "missing engine result list".into())
}
fn interval(a: &Value, b: &Value) -> Result<(), String> {
    if a.as_f64()
        .zip(b.as_f64())
        .is_some_and(|(x, y)| x >= 0. && x <= y)
    {
        Ok(())
    } else {
        Err("invalid time interval".into())
    }
}
// Shot detectors return one list of boundaries for the entire clip.
fn verify_shots(request: &Value, result: &Value) -> Result<(), String> {
    let mut indices = list(&request["frames"])?
        .iter()
        .map(|fr| fr["index"].as_u64().ok_or("missing frame index"))
        .collect::<Result<Vec<_>, _>>()?;
    indices.sort_unstable();
    let n = indices.len() as u64;
    let data = &result["data"];
    if n == 0
        || indices.into_iter().ne(0..n)
        || data["frames"].as_u64() != Some(n)
        || !list(&result["frames"])?.is_empty()
    {
        return Err("incomplete shot analysis or nonconsecutive input frames".into());
    }
    let mut previous = None;
    for item in list(&data["boundaries"])? {
        let at = item["frame"].as_u64().ok_or("missing boundary frame")?;
        if at >= n
            || previous.is_some_and(|p| at <= p)
            || !item["score"]
                .as_f64()
                .is_some_and(|x| (0.0..=1.).contains(&x))
        {
            return Err("invalid shot frame, order or score".into());
        }
        match item["kind"].as_str() {
            Some("cut") => (),
            Some("gradual")
                if item["start_frame"].as_u64().is_some_and(|v| v <= at)
                    && item["end_frame"].as_u64().is_some_and(|v| at <= v && v < n) => {}
            _ => return Err("invalid shot boundary".into()),
        }
        previous = Some(at)
    }
    Ok(())
}
/// Validate both timelines. Prefer the one that preserves simultaneous voices.
pub(crate) fn diarization_turns(result: &Value) -> Result<(&'static str, &[Value]), String> {
    for key in ["exclusive", "regular"] {
        if key == "regular" && result[key].is_null() {
            continue;
        }
        let mut end = 0.;
        for turn in list(&result[key])? {
            interval(&turn[0], &turn[1])?;
            if turn[2].as_str().is_none_or(|s| s.trim().is_empty())
                || turn[0].as_f64() == turn[1].as_f64()
                || key == "exclusive" && turn[0].as_f64().unwrap() < end
            {
                return Err("invalid or overlapping speaker turn".into());
            }
            end = turn[1].as_f64().unwrap()
        }
    }
    let key = if result["regular"].is_null() {
        "exclusive"
    } else {
        "regular"
    };
    Ok((key, list(&result[key])?))
}

fn verify(domain: &str, req: &Value, result: &mut Value) -> Result<(), String> {
    match domain {
        "transcription" => {
            let mut previous = 0.;
            for segment in list(&result["segments"])? {
                interval(&segment["start"], &segment["end"])?;
                let start = segment["start"].as_f64().unwrap();
                if start < previous {
                    return Err("unordered transcript segments".into());
                }
                previous = start;
                if req["word_timestamps"] == true
                    && segment["text"]
                        .as_str()
                        .is_some_and(|s| !s.trim().is_empty())
                    && segment["words"].as_array().is_none_or(Vec::is_empty)
                {
                    return Err("missing requested word timestamps".into());
                }
                if !segment["text"].is_string() {
                    return Err("missing segment text".into());
                }
                if !segment["words"].is_null() {
                    let mut last = 0.;
                    for word in list(&segment["words"])? {
                        interval(&word["start"], &word["end"])?;
                        let at = word["start"].as_f64().unwrap();
                        if at < last || !word["text"].is_string() && !word["word"].is_string() {
                            return Err("missing text or unordered word".into());
                        }
                        last = at;
                    }
                }
            }
        }
        "diarization" => {
            diarization_turns(result)?;
        }
        "detection" => {
            let input = list(&req["frames"])?;
            let frames = result["frames"]
                .as_array_mut()
                .ok_or("missing detections")?;
            if frames.len() != input.len() || frames.is_empty() {
                return Err("incomplete detection result".into());
            }
            let inputs = input
                .iter()
                .map(|f| {
                    f["index"]
                        .as_u64()
                        .map(|idx| (idx, f))
                        .ok_or("missing input frame index")
                })
                .collect::<Result<std::collections::BTreeMap<_, _>, _>>()?;
            if inputs.len() != input.len() {
                return Err("duplicate input frame".into());
            }
            let mut seen = std::collections::BTreeSet::new();
            for fr in frames {
                if !seen.insert(fr["index"].as_u64().ok_or("missing index")?) {
                    return Err("duplicate frame".into());
                }
                let src = inputs
                    .get(&fr["index"].as_u64().unwrap())
                    .ok_or("unknown frame")?;
                interval(&json!(0.), &src["t"])?;
                fr["t"] = src["t"].clone();
                for dim in ["width", "height"] {
                    if fr[dim].as_u64().unwrap_or(0) == 0 {
                        return Err("invalid detection size".into());
                    }
                }
                for d in list(&fr["detections"])? {
                    let b = list(&d["box"])?;
                    if b.len() != 4
                        || !b.iter().all(Value::is_number)
                        || b[0].as_f64().unwrap() >= fr["width"].as_f64().unwrap()
                        || b[1].as_f64().unwrap() >= fr["height"].as_f64().unwrap()
                        || b[0].as_f64().unwrap() + b[2].as_f64().unwrap() <= 0.
                        || b[1].as_f64().unwrap() + b[3].as_f64().unwrap() <= 0.
                        || b[2].as_f64().unwrap() <= 0.
                        || b[3].as_f64().unwrap() <= 0.
                        || !d["score"].as_f64().is_some_and(|s| (0.0..=1.).contains(&s))
                    {
                        return Err("invalid detection".into());
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}
fn outputs(domain: &str, req: &Value) -> Result<Vec<String>, String> {
    if !matches!(domain, "voice-enhance" | "dubbing" | "sound-design") {
        if req.get("output_path").is_some() || req.get("output_paths").is_some() {
            return Err("unexpected output".into());
        }
        return Ok(vec![]);
    }
    let first = req["output_path"].as_str().ok_or("expected output_path")?;
    let mut paths = vec![destination(first, ".wav")?];
    if let Some(v) = req.get("output_paths") {
        let all = list(v)?;
        if !all.is_empty() {
            if domain != "voice-enhance"
                || !(2..=8).contains(&all.len())
                || all[0] != first
                || list(&req["input_paths"])?.len() != all.len()
            {
                return Err("expected 2..8 paired tracks, output_path first".into());
            }
            for p in &all[1..] {
                let path = destination(p.as_str().ok_or("invalid output")?, ".wav")?;
                if paths.contains(&path) || os::dirname(&paths[0]) != os::dirname(&path) {
                    return Err("use distinct outputs in one directory".into());
                }
                paths.push(path)
            }
        }
    }
    Ok(paths)
}
pub(super) fn run(domain: &str, v: &Value) -> Outcome {
    let Job {
        engine_id,
        mut request,
        consent,
        disclosure,
        acknowledge_ezaudio_training_data,
    } = decode(v)?;
    if !request.is_object()
        || engine_id.is_empty()
        || !engine_id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
    {
        return Err("expected engine_id and request object".into());
    }
    if domain == "dubbing" {
        if consent != Some(true) || disclosure.as_deref().is_none_or(|s| s.trim().is_empty()) {
            return Err("dubbing requires explicit consent and disclosure".into());
        }
        if !request["reference_audio"].is_null() {
            regular(
                request["params"]["consent_path"]
                    .as_str()
                    .ok_or("missing voice consent record")?,
            )?;
        }
    }
    if domain == "sound-design"
        && engine_id == "ezaudio"
        && acknowledge_ezaudio_training_data != Some(true)
    {
        return Err("EzAudio requires explicit acknowledge_ezaudio_training_data after reviewing the training data notice".into());
    }
    if domain == "transcription" {
        request["offline"] = json!(true)
    }
    if request.get("tesseract").is_some_and(|p| !p.is_null()) {
        return Err("use tesseract on PATH".into());
    }
    let targets = outputs(domain, &request)?;
    let mut cmd =
        command(domain).map_err(|e| Problem::dependency(format!("{domain} worker: {e}")))?;
    if !targets.is_empty() {
        required("ffmpeg")?;
        required("ffprobe")?;
    }
    let stage = Stage::new(
        &targets
            .first()
            .cloned()
            .unwrap_or_else(|| os::path_join(&os::temp_root(), "infer")),
    )?;
    let paths: Vec<_> = (0..targets.len())
        .map(|i| stage.file(&format!("track{i}.wav")))
        .collect();
    if let Some(first) = paths.first() {
        request["output_path"] = json!(first)
    }
    if paths.len() > 1 {
        request["output_paths"] = json!(paths)
    }
    let input = stage.file("request.json");
    let output = stage.file("result.json");
    files::own(
        &input,
        json!({"engine_id":engine_id,"request":request}).to_string(),
    )
    .map_err(|e| e.to_string())?;
    let python = (cmd.len() == 5).then(|| (cmd[0].clone(), cmd[4].clone()));
    cmd.extend([input, output.clone()]);
    let out = runner::capture_env(
        &cmd,
        Some(1800.),
        false,
        &[
            ("HF_HUB_OFFLINE", "1".into()),
            ("TRANSFORMERS_OFFLINE", "1".into()),
            ("HF_DATASETS_OFFLINE", "1".into()),
        ],
    )
    .ok_or_else(|| Problem::execution("worker timed out"))?;
    if !fs::symlink_metadata(&output).is_ok_and(|m| m.is_file() && m.len() <= 64 * 1024 * 1024) {
        // Only diagnose the explicitly configured interpreter after a failed
        // launch. Never import optional engines when inspecting the contract.
        if out.code != 0
            && let Some((python, module)) = python
        {
            let package = module.split('.').next().unwrap_or_default();
            let check = [python.as_str(),"-I","-B","-c",
                "import importlib.util,sys; sys.exit(0 if importlib.util.find_spec(sys.argv[1]) else 42)",
                package].map(String::from);
            if runner::capture_plain(&check, Some(15.), false).is_some_and(|r| r.code == 42) {
                return Err(Problem::dependency(format!(
                    "missing {package} in FFMPEG_SKILL_MODEL_PYTHON"
                )));
            }
        }
        if out.code == 0 {
            return Err(Problem::verification(format!(
                "{domain}/{engine_id} missing or oversized worker response"
            )));
        }
        return Err(Problem::execution(format!(
            "{domain}/{engine_id} missing or oversized worker response: {}",
            out.stderr.chars().take(512).collect::<String>()
        )));
    }
    // A failed process may leave a partial response. Prefer an engine's
    // structured diagnostic if it managed to write one before failing.
    let parsed = fs::read_to_string(output)
        .map_err(|e| e.to_string())
        .and_then(|s| ffskill::pyjson::parse_json(&s));
    if out.code != 0 {
        let message = parsed
            .as_ref()
            .ok()
            .and_then(|v| v.get("error"))
            .map(Value::to_string)
            .unwrap_or_else(|| out.stderr.chars().take(512).collect());
        return Err(Problem::execution(format!(
            "{domain}/{engine_id} exited {}: {message}",
            out.code
        )));
    }
    let mut doc = parsed.map_err(Problem::verification)?;
    if doc["ok"] == false {
        return Err(Problem::execution(format!(
            "{domain}/{engine_id}: {}",
            doc["error"]
        )));
    }
    if doc["ok"] != true || !doc["result"].is_object() {
        return Err(Problem::verification(format!(
            "{domain}/{engine_id}: invalid worker result"
        )));
    }
    let mut result = doc["result"].take();
    if domain == "detection" && matches!(engine_id.as_str(), "pyscenedetect" | "transnetv2") {
        verify_shots(&request, &result).map_err(Problem::verification)?;
    } else {
        verify(domain, &request, &mut result).map_err(Problem::verification)?;
    }
    if !paths.is_empty() {
        if result["output_path"] != paths[0]
            || paths.len() > 1 && result["output_paths"] != json!(paths)
        {
            return Err(Problem::verification("worker output paths differ"));
        }
        let mut probes = vec![];
        for path in &paths {
            let probe = probe_result(path)?;
            if probe["format"] != "wav"
                || probe["stream_counts"]["audio"] != 1
                || !probe["duration"].as_f64().is_some_and(|t| t > 0.)
            {
                return Err(Problem::verification("missing or invalid audio"));
            }
            let ff = required("ffmpeg")?;
            let args = [
                ff.as_str(),
                "-v",
                "error",
                "-xerror",
                "-i",
                path,
                "-map",
                "0:a:0",
                "-f",
                "null",
                "-",
            ]
            .map(String::from);
            let decoded = runner::capture_plain(&args, Some(600.), false)
                .ok_or_else(|| Problem::verification("worker audio decode timeout"))?;
            if decoded.code != 0 || !decoded.stderr.is_empty() {
                return Err(Problem::verification("worker returned corrupt audio"));
            }
            probes.push(json!({"duration":probe["duration"],"audio":probe["audio"]}));
        }
        for (i, (path, dst)) in paths.iter().zip(&targets).enumerate() {
            if let Err(e) = files::put_new(path, dst) {
                for j in 0..i {
                    if os::same_file(&paths[j], &targets[j]) {
                        let _ = fs::remove_file(&targets[j]);
                    }
                }
                return Err(Problem::execution(format!("{dst}: {e}")));
            }
        }
        result["output_path"] = json!(targets[0]);
        if targets.len() > 1 {
            result["output_paths"] = json!(targets)
        }
        result["measurements"] = json!(probes);
        if domain == "dubbing" {
            result["disclosure"] = json!(disclosure)
        }
    }
    if domain == "sound-design" && engine_id == "ezaudio" {
        result["acknowledge_ezaudio_training_data"] = json!(true)
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shot_boundaries_require_full_clip() {
        let req = json!({"frames":[{"index":0},{"index":1},{"index":2}]});
        let mut res = json!({"frames":[],"data":{"frames":3,"boundaries":[{"kind":"gradual","frame":1,"score":0.7,"start_frame":0,"end_frame":2}]}});
        assert!(verify_shots(&req, &res).is_ok());
        res["data"]["boundaries"][0]["end_frame"] = json!(3);
        assert!(verify_shots(&req, &res).is_err());
        res["data"]["boundaries"] = json!([]);
        assert!(verify_shots(&req, &res).is_ok());
        res["data"]["frames"] = json!(2);
        assert!(verify_shots(&req, &res).is_err());
    }
    #[test]
    fn reject_invalid_engine_timings() {
        let mut transcript =
            json!({"segments":[{"start":0,"end":1,"text":"a","words":[{"start":1,"end":0}]}]});
        assert!(verify("transcription", &Value::Null, &mut transcript).is_err());
        let mut turns = json!({"exclusive":[[0,2,"a"],[1,3,"b"]]});
        assert!(verify("diarization", &Value::Null, &mut turns).is_err());
        turns["regular"] = turns["exclusive"].take();
        turns["exclusive"] = json!([[0, 1, "a"], [1, 3, "b"]]);
        assert!(verify("diarization", &Value::Null, &mut turns).is_ok())
    }
    #[test]
    fn one_measurement_per_frame() {
        let input = json!({"frames":[{"index":0,"t":1},{"index":1,"t":2}]});
        let frame = json!({"index":0,"width":12,"height":20,"detections":[]});
        let mut result = json!({"frames":[frame,frame]});
        assert!(verify("detection", &input, &mut result).is_err());
        result["frames"][1]["index"] = json!(1);
        assert!(verify("detection", &input, &mut result).is_ok());
        assert_eq!(result["frames"][1]["t"], 2)
    }
}
