use super::*;
mod timing;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Job {
    project: String,
    output: String,
    width: u32,
    height: u32,
    fps: f64,
    frames: u64,
    alpha: bool,
    audio: bool,
    workers: Option<u8>,
    codec: Option<String>,
    crf: Option<u8>,
    fast: Option<bool>,
    frame_range: Option<[u64; 2]>,
    composition: Option<String>,
    timeline: Option<Value>,
    options: Option<Value>,
    overlay: Option<bool>,
    font: Option<Value>,
    frame: Option<Value>,
}
pub(super) fn run(name: &str, v: &Value) -> Outcome {
    let job: Job = decode(v)?;
    let workers = job.workers.unwrap_or(1);
    if !(1..=32).contains(&workers)
        || !(0.1..=240.).contains(&job.fps)
        || job.frames == 0
        || job.width == 0
        || job.height == 0
    {
        return Err("expected positive dimensions and frames, fps 0.1..240, workers 1..32".into());
    }
    let project = os::abspath(&job.project);
    if job.project.is_empty() || !fs::metadata(&project).is_ok_and(|m| m.is_dir()) {
        return Err(format!("missing project {project}").into());
    }
    let codec = job
        .codec
        .as_deref()
        .unwrap_or(if job.alpha { "prores" } else { "h264" });
    if !matches!(codec, "prores" | "h264")
        || job.alpha && codec != "prores"
        || job.crf.is_some_and(|n| n > 51 || codec != "h264")
    {
        return Err("expected h264 CRF 0..51 or prores, alpha requires prores".into());
    }
    let ext = if codec == "prores" { ".mov" } else { ".mp4" };
    let dst = destination(&job.output, ext)?;
    let stage = Stage::new(&dst)?;
    let tmp = stage.file(&format!("render{ext}"));
    let mut cmd = Vec::new();
    if name == "remotion-ffmpeg/render" {
        let id = job
            .composition
            .as_deref()
            .filter(|s| {
                !s.is_empty()
                    && !s.starts_with('-')
                    && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            })
            .ok_or("invalid Remotion composition")?;
        if !job.timeline.as_ref().is_some_and(Value::is_object)
            || job.options.as_ref().is_some_and(|v| !v.is_object())
        {
            return Err("timeline and options must be objects".into());
        }
        timing::verify(&job, id)?;
        if job.overlay == Some(true) && !job.alpha {
            return Err("overlay requires alpha output".into());
        }
        let props = stage.file("props.json");
        files::own(&props,json!({"timeline":job.timeline,"options":job.options.as_ref().cloned().unwrap_or(json!({})),"overlay":job.overlay.unwrap_or(false),"frame":job.frame,"font":job.font}).to_string()).map_err(|e|e.to_string())?;
        let cli = os::path_join(&project, "node_modules/@remotion/cli/remotion-cli.js");
        regular(&os::path_join(&project, "src/index.ts"))?;
        cmd.push(required("node")?);
        regular(&cli).map_err(|e| Problem::dependency(format!("{name} CLI: {e}")))?;
        cmd.extend([
            cli,
            "render".into(),
            "src/index.ts".into(),
            id.into(),
            tmp.clone(),
            format!("--props={props}"),
            "--log=warn".into(),
            format!("--concurrency={workers}"),
        ]);
        if job.alpha {
            cmd.extend(
                [
                    "--codec=prores",
                    "--prores-profile=4444",
                    "--pixel-format=yuva444p10le",
                    "--image-format=png",
                ]
                .map(String::from),
            );
        } else if codec == "prores" {
            cmd.extend(["--codec=prores".into(), "--prores-profile=hq".into()])
        } else {
            cmd.push("--codec=h264".into());
            if let Some(n) = job.crf.or_else(|| (job.fast == Some(true)).then_some(28)) {
                cmd.push(format!("--crf={n}"))
            }
        }
        if job.fast == Some(true) {
            cmd.push("--scale=0.5".into())
        }
        if let Some([a, b]) = job.frame_range {
            cmd.push(format!("--frames={a}-{b}"))
        }
    } else {
        if [
            "fast",
            "crf",
            "frame_range",
            "timeline",
            "composition",
            "options",
            "overlay",
            "font",
            "frame",
        ]
        .iter()
        .any(|k| v.get(k).is_some())
        {
            return Err("unexpected Remotion settings for HyperFrames".into());
        }
        if codec == "prores" && !job.alpha {
            return Err("HyperFrames MOV requires alpha".into());
        }
        let cli = env::var("FFMPEG_SKILL_HYPERFRAMES_CLI").unwrap_or_else(|_| {
            os::path_join(&project, "node_modules/hyperframes/bin/hyperframes.mjs")
        });
        if !os::isabs(&cli) {
            return Err("expected absolute HyperFrames CLI path".into());
        }
        regular(&os::path_join(&project, "index.html"))?;
        cmd.push(required("node")?);
        regular(&cli).map_err(|e| Problem::dependency(format!("{name} CLI: {e}")))?;
        cmd.extend([
            cli,
            "render".into(),
            project.clone(),
            "-o".into(),
            tmp.clone(),
            "--fps".into(),
            job.fps.to_string(),
            "--format".into(),
            ext[1..].into(),
            "--workers".into(),
            workers.to_string(),
        ]);
        cmd.extend(["--no-browser-gpu", "--no-best-effort", "--sdr", "--quiet"].map(String::from));
    }
    required("ffprobe")?;
    required("ffmpeg")?;
    if name == "hyperframes/render"
        && let Ok(path) = env::var("HYPERFRAMES_BROWSER_PATH")
        && !path.is_empty()
        && !fs::metadata(os::path_join(&project, &path)).is_ok_and(|m| m.is_file())
    {
        return Err(Problem::dependency(format!(
            "missing browser at HYPERFRAMES_BROWSER_PATH={path}"
        )));
    }
    let output = runner::capture_in(&cmd, &project, 1800.)
        .ok_or_else(|| Problem::execution("render timed out"))?;
    if output.code != 0 {
        return Err(Problem::execution(format!(
            "{name} failed ({}): {}",
            output.code,
            output
                .stderr
                .lines()
                .rev()
                .take(5)
                .collect::<Vec<_>>()
                .join(" ")
        )));
    }
    let measured = inspect(&job, codec, &tmp).map_err(Problem::verification)?;
    files::put_new(&tmp, &dst).map_err(|e| Problem::execution(e.to_string()))?;
    Ok(json!({"output":dst,"verified":true,"measured":measured}))
}

fn inspect(job: &Job, codec: &str, tmp: &str) -> Answer {
    regular(tmp)?;
    let info = tool("probe", &[tmp.to_owned()])?;
    let video = &info["video"];
    let pix = video["pix_fmt"].as_str().ok_or("unmeasured pixel format")?;

    let mut measured = json!({"width":video["width"],"height":video["height"],"frames":video["nb_frames"],"fps":video["fps"],"codec":video["codec"],"alpha":pix.starts_with("yuva"),"audio_streams":info["stream_counts"]["audio"],"pix_fmt":pix});
    if measured["width"] != job.width
        || measured["height"] != job.height
        || measured["frames"] != job.frames
        || measured["codec"] != codec
        || measured["alpha"] != job.alpha
        || measured["audio_streams"] != u32::from(job.audio)
        || !measured["fps"]
            .as_f64()
            .is_some_and(|f| (f - job.fps).abs() < 0.001)
    {
        return Err(format!(
            "render mismatch or incomplete measurement: {measured}"
        ));
    }
    let decoder = os::which("ffprobe").ok_or("missing ffprobe")?;
    let args = [
        decoder.as_str(),
        "-v",
        "error",
        "-count_frames",
        "-show_entries",
        "stream=codec_type,nb_read_frames",
        "-of",
        "json",
        tmp,
    ]
    .map(String::from);
    let stream = runner::capture_plain(&args, Some(1800.), false).ok_or("frame count timed out")?;
    let decoded: Value = serde_json::from_str(&stream.stdout).map_err(|e| e.to_string())?;
    let count = |ty: &str| {
        decoded["streams"]
            .as_array()?
            .iter()
            .find(|s| s["codec_type"] == ty)?["nb_read_frames"]
            .as_str()?
            .parse::<u64>()
            .ok()
    };
    if stream.code != 0
        || !stream.stderr.is_empty()
        || count("video") != Some(job.frames)
        || job.audio && count("audio").unwrap_or(0) == 0
    {
        return Err("decode errors or incomplete video/audio".into());
    }
    measured["decoded_frames"] = json!(count("video"));
    if job.alpha {
        let ffmpeg = os::which("ffmpeg").ok_or("missing ffmpeg")?;
        // Measure every decoded frame. Some overlays are deliberately absent
        // at the midpoint. A fully invisible render is never a usable layer.
        let vf = "alphaextract,format=gray,scale=in_range=full:out_range=full,format=yuv444p,signalstats,metadata=mode=print:file=-";
        let cmd = [
            ffmpeg.as_str(),
            "-v",
            "error",
            "-xerror",
            "-i",
            tmp,
            "-an",
            "-vf",
            vf,
            "-f",
            "null",
            "-",
        ]
        .map(String::from);
        let raw = runner::capture_plain(&cmd, Some(1800.), false).ok_or("alpha timeout")?;
        if raw.code != 0 || !raw.stderr.is_empty() {
            return Err("alpha decode failed".into());
        }
        let stats = alpha_stats(&raw.stdout, job.frames)?;
        measured["midpoint_alpha_range"] = stats["midpoint"].clone();
        measured["alpha_measurements"] = stats;
    }
    Ok(measured)
}

fn alpha_stats(data: &str, total: u64) -> Answer {
    let (mut count, mut clear, mut opaque, mut mixed) = (0_u64, 0_u64, 0_u64, 0_u64);
    let mut low = None;
    let mut midpoint = Value::Null;
    for line in data.lines() {
        let number = |s: &str| s.trim().parse::<u8>().map_err(|_| "invalid alpha level");
        if let Some(s) = line.strip_prefix("lavfi.signalstats.YMIN=") {
            if low.replace(number(s)?).is_some() {
                return Err("missing alpha maximum".into());
            }
        } else if let Some(s) = line.strip_prefix("lavfi.signalstats.YMAX=") {
            let min = low.take().ok_or("missing alpha minimum")?;
            let max = number(s)?;
            if max < min {
                return Err("inverted alpha bounds".into());
            }
            if count == total / 2 {
                midpoint = json!([min, max]);
            }
            if max == 0 {
                clear += 1
            } else if min == 255 {
                opaque += 1
            } else {
                mixed += 1
            }
            count += 1;
        }
    }
    if count != total || low.is_some() || clear == total || opaque == total {
        return Err("incomplete, entirely transparent or entirely opaque alpha".into());
    }
    Ok(json!({"frames":count,"clear":clear,"opaque":opaque,"partial":mixed,"midpoint":midpoint}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn check_entire_overlay() {
        let clear = "lavfi.signalstats.YMIN=0\nlavfi.signalstats.YMAX=0\n";
        let layer = "lavfi.signalstats.YMIN=0\nlavfi.signalstats.YMAX=255\n";
        let opaque = "lavfi.signalstats.YMIN=255\nlavfi.signalstats.YMAX=255\n";
        assert!(alpha_stats(clear, 1).is_err());
        assert!(alpha_stats(opaque, 1).is_err());
        assert!(alpha_stats(layer, 2).is_err());
        let result = alpha_stats(&format!("{layer}{clear}{clear}"), 3).unwrap();
        assert_eq!(result["partial"], 1);
        assert_eq!(result["midpoint"], json!([0, 0]));
    }
}
