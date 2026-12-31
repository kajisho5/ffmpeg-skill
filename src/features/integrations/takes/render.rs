//! Use a single output clock. Keep audio uncompressed until the last pass:
//! concatenating independently primed AAC segments would shift each next cut.
use super::*;
mod grade;
mod timing;
pub(super) use timing::export;

pub(super) fn grades(input: Option<String>, start: Option<f64>, end: Option<f64>) -> Answer {
    let mut presets = json!({});
    for name in ["none", "subtle", "neutral_punch", "warm_cinematic"] {
        presets[name] = json!(grade::preset(name)?);
    }
    let mut report = json!({"presets":presets});
    if let Some(path) = input {
        let path = os::abspath(&path);
        let m = probe(&path, false)?;
        let a = start.unwrap_or(0.);
        let b = end.unwrap_or(m.duration);
        if a < 0. || b <= a || b > m.duration + 0.001 {
            return Err("grade range outside input".into());
        }
        let (filter, stats) = grade::auto(".", &path, a, b - a, &m.colour)?;
        report["analysis"] =
            json!({"start":a,"end":b,"hdr_to_sdr":m.hdr,"filter":filter,"stats":stats});
    } else if start.is_some() || end.is_some() {
        return Err("grade inspection needs input".into());
    }
    Ok(report)
}

pub(super) struct Options {
    pub quality: String,
    pub workers: usize,
    pub subtitles: Option<String>,
    pub normalize: bool,
    pub note: String,
    pub inspect: bool,
    pub previous: Option<String>,
}
struct Shot<'a> {
    take: &'a Take,
    start: f64,
    frames: u64,
    duration: f64,
    grade: &'a str,
}
struct Plan<'a> {
    shots: Vec<Shot<'a>>,
    words: Vec<Word>,
    cues: Vec<captions::Cue>,
    report: Value,
    rate: String,
    hz: f64,
    frames: u64,
}
fn edges(r: &Range, t: &Take, pad: f64, hz: f64) -> Result<(f64, u64), String> {
    let (mut a, mut b) = (r.start, r.end);
    let mut wanted: Option<(f64, f64)> = None;
    if a < 0. || b <= a || b > t.meta.duration + 0.001 {
        return Err(format!("range outside {}", r.source));
    }
    // Include touched words in full, without pulling in a neighbouring word.
    let mut lo: f64 = 0.;
    let mut hi = t.meta.duration;
    for w in t.words.iter().filter(|w| w.kind == "word") {
        if w.end <= r.start {
            lo = lo.max(w.end)
        } else if w.start >= r.end {
            hi = hi.min(w.start)
        } else {
            a = a.min(w.start - pad);
            b = b.max(w.end + pad);
            let (from, to) = wanted.unwrap_or((w.start, w.end));
            wanted = Some((from.min(w.start), to.max(w.end)));
        }
    }
    a = a.max(lo);
    b = b.min(hi);
    let mut frames = ((b - a) * hz).round().max(1.) as u64;
    let mut length = frames as f64 / hz;
    let mut start = a.min(hi - length).max(lo);
    let splits = |start: f64, end: f64| {
        wanted.is_some_and(|(from, to)| start > from + 1e-7 || end < to - 1e-7)
    };
    if length > hi - lo + 0.001 || splits(start, start + length) {
        let (from, to) = wanted.unwrap_or((r.start, r.end));
        // The whole frames that fit, when they hold what is wanted.
        frames = ((b - a) * hz + 1e-6).floor() as u64;
        length = frames as f64 / hz;
        start = a.max(to - length);
        if length < to - from - 1e-7 {
            // Neighbours that leave no room for them: the wanted words stay in full, and the cut lands
            // inside the neighbour, no further than the fade hides.
            const FADE: f64 = 0.03;
            frames = ((to - from) * hz - 1e-6).ceil().max(1.) as u64;
            length = frames as f64 / hz;
            start = (from - (length - (to - from)) / 2.)
                .min((hi + FADE).min(t.meta.duration) - length)
                .max((lo - FADE).max(0.));
            if start + length > hi + FADE + 1e-6 {
                length = 0.;
            }
        }
    }
    if length < 0.06 || splits(start, start + length) {
        return Err(format!(
            "{}: need a longer range for whole frames and 30ms fades",
            r.source
        ));
    }
    Ok((start, frames))
}
fn plan<'a>(edl: &'a Edl, takes: &'a BTreeMap<String, Take>) -> Result<Plan<'a>, String> {
    if edl.version.is_some_and(|v| v != 1) {
        return Err("expected EDL version 1".into());
    }
    if edl.max_duration_s.is_some_and(|v| v <= 0.) {
        return Err("expected positive max_duration_s".into());
    }
    if edl.total_duration_s.is_some_and(|v| v <= 0.) {
        return Err("expected positive total_duration_s".into());
    }
    if edl
        .canvas
        .is_some_and(|dims| dims.iter().any(|v| !(16..=4096).contains(v) || v % 2 != 0))
    {
        return Err("canvas needs even dimensions from 16 to 4096".into());
    }
    let first = edl.ranges.first().ok_or("empty ranges")?;
    let default = &takes
        .get(&first.source)
        .ok_or("unknown first take")?
        .meta
        .fps;
    let rate_text = match &edl.fps {
        None => default.clone(),
        Some(Value::String(s)) => s.clone(),
        Some(n) => n.to_string(),
    };
    let hz = rate(&rate_text)?;
    let pad = edl.padding.unwrap_or(0.08);
    if !(0.03..=0.2).contains(&pad) {
        return Err("padding must be 0.03–0.2 seconds".into());
    }
    edl.captions.filter()?;
    let mut shots = vec![];
    let mut frames = 0;
    let mut words = vec![];
    let mut cues = vec![];
    let mut ranges = vec![];
    for r in &edl.ranges {
        let t = takes
            .get(&r.source)
            .ok_or_else(|| format!("unknown take {}", r.source))?;
        let (start, count) = edges(r, t, pad, hz)?;
        if edl.subtitles.as_deref() == Some("auto")
            && t.meta.audio
            && t.words.is_empty()
            && review::rms(".", &t.path, t.track, start, start + count as f64 / hz)?
                != f64::NEG_INFINITY
        {
            return Err(format!("missing word transcript for {}", r.source));
        }
        let offset = frames as f64 / hz;
        let duration = count as f64 / hz;
        let grade = r
            .grade
            .as_deref()
            .or(edl.grade.as_deref())
            .unwrap_or("none");
        grade::preset(grade)?;
        let before = words.len();
        for w in &t.words {
            if w.end <= start + 1e-7 || w.start >= start + duration - 1e-7 {
                continue;
            }
            // whole frames reach a little into a word that was left out: under the fade, and not said
            if w.kind == "word" && (w.end <= r.start || w.start >= r.end) {
                continue;
            }
            let mut w = w.clone();
            w.start = offset + (w.start - start).max(0.);
            w.end = offset + (w.end - start).min(duration);
            words.push(w)
        }
        cues.extend(edl.captions.cues(&words[before..]));
        ranges.push(json!({"source":r.source,"start":start,"end":start+duration,"output_start":offset,"frames":count,"grade":grade,"note":r.note,"beat":r.beat,"quote":r.quote,"reason":r.reason,"word_timing_available":!t.words.is_empty()}));
        frames += count;
        shots.push(Shot {
            take: t,
            start,
            frames: count,
            duration,
            grade,
        });
    }
    let duration = frames as f64 / hz;
    let mut overlays = vec![];
    for ov in &edl.overlays {
        let start = ov.start(&words)?;
        if start < 0. || ov.duration <= 0. || start + ov.duration > duration + 0.001 {
            return Err("overlay outside output".into());
        }
        let first = frame_at(start, hz);
        let end = frame_at(start + ov.duration, hz).min(frames);
        if end <= first {
            return Err("overlay has no visible frame".into());
        }
        if let Some(i) = ov.land_on_word
            && frame_at(moment(&words, None, Some(i))?, hz) >= end
        {
            return Err("overlay ends before the word's first frame".into());
        }
        overlays.push(json!({"first_frame":first,"end_frame":end,"file":ov.file,"graphic":ov.graphic,"still":ov.still,"hold_last":ov.hold_last,"require_alpha":ov.require_alpha,"start_in_output":start,"duration":ov.duration}));
    }
    let matches = edl
        .total_duration_s
        .map(|d| (d - duration).abs() <= 1. / hz + 1e-7);
    let over = edl.max_duration_s.map(|s| (duration - s).max(0.));
    let report = json!({"max_duration_s":edl.max_duration_s,"over_budget_s":over,"overlays":overlays,"canvas":edl.canvas,"total_duration_s":edl.total_duration_s,"duration_matches":matches,"ranges":ranges,"duration":duration,"frames":frames,"fps":rate_text,"words":words,"cue_count":cues.len()});
    Ok(Plan {
        shots,
        words,
        cues,
        report,
        rate: rate_text,
        hz,
        frames,
    })
}
impl Shot<'_> {
    fn audio_filter(&self) -> String {
        format!(
            "aresample=48000:async=1:first_pts=0,apad,atrim=end_sample={},afade=t=in:d=0.03,afade=t=out:st={:.9}:d=0.03",
            (self.duration * 48000.).round() as u64,
            self.duration - 0.03
        )
    }
    fn extract(
        &self,
        dir: &str,
        name: &str,
        rate: &str,
        size: (u32, u32),
        preset: &str,
        crf: &str,
    ) -> Result<(), String> {
        let t = self.take;
        let tone = &t.meta.colour;
        let color = if self.grade == "auto" {
            grade::auto(dir, &t.path, self.start, self.duration, tone)?.0
        } else {
            grade::preset(self.grade)?.into()
        };
        let (w, h) = t.meta.fit(size.0, size.1);
        let canvas = format!("{}:{}", size.0, size.1);
        // A seek between source frames may leave a positive first video PTS.
        // Start the frame grid at zero before stream-copy concatenation.
        let vf = format!(
            "{tone}scale={w}:{h},setsar=1,pad={canvas}:(ow-iw)/2:(oh-ih)/2,{color},tpad=stop_mode=clone:stop_duration=1,fps={rate}:start_time=0,trim=end_frame={},format=yuv420p",
            self.frames
        );
        let af = self.audio_filter();
        let start = self.start.to_string();
        let dur = self.duration.to_string();
        let mut args = vec!["-ss", &start, "-t", &dur, "-i", &t.path];
        let track = format!("0:a:{}", t.track);
        let sound = if t.meta.audio {
            track.as_str()
        } else {
            args.extend(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"]);
            "1:a:0"
        };
        args.extend([
            "-map",
            "0:V:0",
            "-map",
            sound,
            "-vf",
            &vf,
            "-af",
            &af,
            "-ac",
            "2",
            "-c:a",
            "pcm_s16le",
            "-c:v",
            "libx264",
            "-bf",
            "0",
            "-crf",
            crf,
            "-preset",
            preset,
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-map_metadata",
            "-1",
            name,
        ]);
        ff(dir, &args)?;
        Ok(())
    }
}
fn composite(
    dir: &str,
    edl: &Edl,
    sound: &sound::Output,
    plan: &Plan,
    (preset, crf): (&str, &str),
    inputs: &[String],
    output: &str,
) -> Result<(), String> {
    let mut args = vec!["-i", sound.input];
    let mut chain = String::new();
    let mut last = "0:v:0".to_string();
    for (i, (ov, path)) in edl.overlays.iter().zip(inputs).enumerate() {
        if ffskill::alpha::in_vp9(path) {
            args.extend(["-c:v", "libvpx-vp9"])
        }
        args.extend(["-i", path]);
        let a = ov.start(&plan.words)?;
        let b = a + ov.duration;
        let hold = if ov.hold_last {
            format!(
                "tpad=stop_mode=clone:stop_duration={:.9},",
                ov.duration + 1.
            )
        } else if ov.still {
            format!(
                "trim=end_frame=1,tpad=stop_mode=clone:stop_duration={:.9},",
                ov.duration + 1.
            )
        } else {
            String::new()
        };
        let first = frame_at(a, plan.hz);
        let frames = frame_at(b, plan.hz) - first;
        let colour = layer_to_bt709(path)?;
        // One picture for each frame of the film in the slot, and none after it: a layer with a clock
        // of its own left the last frame of its slot uncovered.
        let clock = if ov.graphic.is_some() {
            String::new()
        } else {
            format!("setpts=PTS-STARTPTS,fps={}:start_time=0,", plan.rate)
        };
        chain.push_str(&format!(
            "[{}:v:0]{hold}{colour}{clock}trim=end_frame={frames},settb=1/({}),setpts=N+{first}[o{i}];\
             [{last}][o{i}]overlay=eof_action=pass:repeatlast=0[v{i}];",
            i + 1,
            plan.rate
        ));
        last = format!("v{i}");
    }
    if !matches!(edl.subtitles.as_deref(), None | Some("none")) {
        let film = json!({"video":{"pix_fmt":"yuv420p","color_space":"bt709","color_primaries":"bt709","color_transfer":"bt709","color_range":"tv"}});
        let colour = edl.captions.color.as_deref().unwrap_or("FFFFFF");
        let drawn = ffskill::color::drawn_chain(&edl.captions.filter()?, &film, &[colour], "null");
        chain.push_str(&format!("[{last}]{drawn}[sub];"));
        last = "sub".into()
    }
    let map = format!("[{last}]");
    if chain.is_empty() {
        args.extend(["-map", "0:v:0", "-c:v", "copy"])
    } else {
        chain.pop();
        args.extend([
            "-filter_complex",
            &chain,
            "-map",
            &map,
            "-c:v",
            "libx264",
            "-preset",
            preset,
            "-crf",
            crf,
            "-pix_fmt",
            "yuv420p",
        ]);
    }
    args.extend(["-map", "0:a:0"]);
    let trim = format!("volume=-{:.9}dB", sound.attenuation_db);
    if sound.attenuation_db > 0. {
        args.extend(["-af", &trim, "-c:a", "pcm_f32le"]);
    } else if output.ends_with(".mov") {
        args.extend(["-c:a", "copy"])
    } else {
        args.extend(["-c:a", "aac", "-b:a", "192k"])
    }
    args.extend(["-movflags", "+faststart", output]);
    ff(dir, &args)?;
    Ok(())
}
pub(super) fn process(file: &str, opts: Option<Options>) -> Answer {
    let mut original = read(file)?;
    let mut edl: Edl = decode(&original)?;
    let base = os::dirname(&os::abspath(file));
    if let Some(value) = opts.as_ref().and_then(|o| o.subtitles.as_deref()) {
        if !matches!(value, "none" | "auto") {
            return Err("render subtitles override expects auto or none".into());
        }
        edl.subtitles = Some(value.into());
        original["subtitles"] = json!(value);
    }
    let takes = load_all(&base, &edl)?;
    let mut p = plan(&edl, &takes)?;
    let layout = edl.mix.layout(&base, &p.words, p.frames as f64 / p.hz)?;
    p.report["mix"] = layout.report();
    let first = &p.shots[0].take.meta;
    for ov in &edl.overlays {
        ov.validate(&base)?;
    }
    let srt = match edl.subtitles.as_deref() {
        None | Some("none") => None,
        Some("auto") if p.cues.is_empty() => return Err("no words for automatic subtitles".into()),
        // Burned in, a brace opens markup whatever follows, unless a backslash stands before it.
        Some("auto") => Some(captions::srt_text(&p.cues).replace('{', "\\{")),
        Some(path) => {
            let f = source(&base, path);
            regular(&f)?;
            if !os::ext_of(&f).eq_ignore_ascii_case(".srt") {
                return Err("expected output-timed SRT".into());
            }
            Some(fs::read_to_string(f).map_err(|e| e.to_string())?)
        }
    };
    let Some(opts) = opts else {
        return Ok(p.report);
    };
    let (long, preset, crf) = match opts.quality.as_str() {
        "draft" => (1280, "ultrafast", "28"),
        "preview" => (1920, "medium", "22"),
        "final" => (1920, "fast", "20"),
        _ => return Err("expected draft, preview or final".into()),
    };
    if p.report["over_budget_s"].as_f64().is_some_and(|v| v > 1e-9) {
        return Err("plan exceeds max_duration_s".into());
    }
    if p.report["duration_matches"] == false {
        return Err("total_duration_s differs from plan by more than one frame".into());
    }
    let previous = if let Some(path) = &opts.previous {
        regular(path)?;
        if !os::ext_of(path).eq_ignore_ascii_case(".md") {
            return Err("previous needs a Markdown file".into());
        }
        fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?
    } else {
        String::new()
    };
    let size = edl
        .canvas
        .map_or_else(|| first.fit(long, long), |[w, h]| (w, h));
    work(&base, "render-", |dir| {
        let inputs = library::ordered(edl.overlays.len(), opts.workers, |i| {
            let o = &edl.overlays[i];
            let path = o.plate(dir, &base, i, size, &p.rate, o.start(&p.words)?)?;
            if o.require_alpha {
                graphics::verify_alpha(dir, &path, o.duration, o.still)?
            }
            Ok(path)
        })?;
        let mut list = String::new();
        if let Some(text) = &srt {
            write(dir, "master.srt", text)?
        }
        // Only one lossy picture encode. When a later pass draws layers,
        // preserve the conformed pixels losslessly up to that pass.
        let (shot_preset, shot_crf) = if srt.is_some() || !edl.overlays.is_empty() {
            ("ultrafast", "0")
        } else {
            (preset, crf)
        };
        for (i, shot) in p.shots.iter().enumerate() {
            let name = format!("segment{i}.mov");
            shot.extract(dir, &name, &p.rate, size, shot_preset, shot_crf)?;
            list.push_str(&format!("file '{name}'\nduration {:.9}\n", shot.duration));
        }
        write(dir, "list.txt", &list)?;
        ff(
            dir,
            &[
                "-f", "concat", "-safe", "1", "-i", "list.txt", "-c", "copy", "base.mov",
            ],
        )?;
        let filename = format!("{}.mp4", opts.quality);
        let output = join(dir, &filename);
        let sound = layout.render(dir, opts.normalize)?;
        composite(
            dir,
            &edl,
            &sound,
            &p,
            (preset, crf),
            &inputs,
            if opts.normalize { "mix.mov" } else { &filename },
        )?;
        if opts.normalize {
            tool(
                "loudness",
                &[
                    join(dir, "mix.mov"),
                    "-o".into(),
                    output.clone(),
                    "-I".into(),
                    "-14".into(),
                    "--tp".into(),
                    "-1".into(),
                    "--lra".into(),
                    "11".into(),
                ],
            )?;
        }
        let m = probe(&output, true)?;
        if (m.width, m.height) != size
            || m.tracks != 1
            || m.frames != Some(p.frames)
            || m.audio_duration
                .is_none_or(|d| (d - m.duration).abs() > 0.024)
            || (m.duration - p.frames as f64 / p.hz).abs() > 0.5 / p.hz
        {
            return Err(format!(
                "render timing or audio mismatch: expected {} frames, got {:?} / {:.6}s, audio {:?}s",
                p.frames, m.frames, m.duration, m.audio_duration
            ));
        }
        let mut reviews = vec![];
        for (i, r) in p.report["ranges"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .skip(1)
        {
            let at = r["output_start"].as_f64().unwrap();
            let image = timeline::picture(
                dir,
                &output,
                &m,
                (at - 1.5).max(0.),
                (at + 1.5).min(m.duration),
                &p.words,
                Some(at),
                &format!("cut-{i}"),
                8,
            )?;
            let samples = ff(
                dir,
                &[
                    "-ss",
                    &(at - 0.01).to_string(),
                    "-t",
                    "0.020",
                    "-i",
                    &output,
                    "-vn",
                    "-ar",
                    "48000",
                    "-ac",
                    "2",
                    "-f",
                    "s16le",
                    "-",
                ],
            )?;
            let stereo: Vec<_> = samples
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| {
                    [
                        i16::from_le_bytes([b[0], b[1]]),
                        i16::from_le_bytes([b[2], b[3]]),
                    ]
                })
                .collect();
            if stereo.len() < 900 {
                return Err(format!("missing audio near {at}"));
            }
            let peak = |frames: &[[i16; 2]]| {
                frames
                    .iter()
                    .flatten()
                    .map(|s| s.unsigned_abs())
                    .max()
                    .unwrap_or(0)
            };
            let center = peak(&stereo[432..528]);
            let outer = peak(&stereo);
            reviews.push(json!({"at":at,"image":image,"status":"needs_review","peak_1ms":center,"peak_10ms":outer,"check_audio":center>512 && f64::from(center)>0.5*f64::from(outer)}));
        }
        write(
            dir,
            "timeline.json",
            &serde_json::to_string_pretty(&p.report).unwrap(),
        )?;
        write(
            dir,
            "edl.snapshot.json",
            &serde_json::to_string_pretty(&original).unwrap(),
        )?;
        let mut evidence = json!({"status":"needs_review","cuts":reviews,"pre_master_attenuation_db":sound.attenuation_db,"width":m.width,"height":m.height,"frames":m.frames,"audio_tracks":m.tracks,"duration":m.duration,"audio_duration":m.audio_duration,"inspection":null});
        let ranges = p.report["ranges"].as_array().unwrap();
        if opts.inspect {
            evidence["inspection"] = review::inspect(dir, &output, &m, &p.words, ranges)?;
            evidence["inspection"]["overlays"] =
                review::placements(dir, &output, &m, &p.words, &edl.overlays)?;
        }
        write(
            dir,
            "review.json",
            &serde_json::to_string_pretty(&evidence).unwrap(),
        )?;
        let date = ffskill::stagecache::utc_text(std::time::SystemTime::now());
        let revision = os::basename(dir);
        let mut log = format!(
            "{previous}\n# {} / {date} / {revision} / needs_review\n\n{}\n\n{} frames at {} fps. {} joins to inspect.\n",
            opts.quality,
            opts.note,
            p.frames,
            p.rate,
            reviews.len()
        );
        for r in ranges {
            log.push_str(&format!(
                "\n- {} {}–{} s at {} s",
                r["source"], r["start"], r["end"], r["output_start"]
            ));
            for field in ["beat", "quote", "reason", "note"] {
                if let Some(text) = r[field].as_str() {
                    log.push_str(&format!("\n  - {field} — {text}"))
                }
            }
        }
        log.push('\n');
        write(dir, "project.md", &log)?;
        for name in ["base.mov", "list.txt", "mix.mov", "mixed.mov"] {
            let _ = fs::remove_file(join(dir, name));
        }
        for i in 0..p.shots.len() {
            let _ = fs::remove_file(join(dir, &format!("segment{i}.mov")));
        }
        Ok(
            json!({"output":output,"snapshot":join(dir,"edl.snapshot.json"),"evidence":join(dir,"review.json"),"duration":m.duration,"audio_duration":m.audio_duration,"frames":m.frames,"cuts":reviews,"review":"needs_review","project":join(dir,"project.md"),"timeline":join(dir,"timeline.json")}),
        )
    })
}

fn load_all(base: &str, edl: &Edl) -> Result<BTreeMap<String, Take>, String> {
    let mut takes = BTreeMap::new();
    if edl
        .transcripts
        .keys()
        .chain(edl.fingerprints.keys())
        .any(|id| !edl.sources.contains_key(id))
    {
        return Err("unknown transcript or fingerprint key".into());
    }
    for (id, path) in &edl.sources {
        takes.insert(
            id.clone(),
            load(
                base,
                id,
                path,
                &edl.transcripts,
                &edl.fingerprints,
                edl.audio_track,
            )?,
        );
    }
    Ok(takes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(
        words: &[(f64, f64)],
        range: (f64, f64),
        long: f64,
        hz: f64,
    ) -> Result<(f64, f64), String> {
        let range = Range {
            source: "a".into(),
            start: range.0,
            end: range.1,
            grade: None,
            note: None,
            beat: None,
            reason: None,
            quote: None,
        };
        let words = words
            .iter()
            .map(|&(start, end)| Word {
                text: "x".into(),
                start,
                end,
                kind: "word".into(),
                speaker_id: None,
            })
            .collect();
        let take = Take {
            track: 0,
            path: String::new(),
            words,
            meta: Meta {
                duration: long,
                audio: true,
                tracks: 1,
                audio_duration: None,
                wave_track: 0,
                aspect: 1.,
                fps: "25".into(),
                width: 16,
                height: 16,
                hdr: false,
                colour: String::new(),
                frames: None,
            },
        };
        edges(&range, &take, 0.05, hz).map(|(start, n)| (start, start + n as f64 / hz))
    }

    #[test]
    fn a_range_keeps_its_length_and_its_words() {
        // 10.1 s are 252.5 frames: 252 of them, and not the last word alone
        let (a, b) = cut(&[(9.9, 10.1)], (0., 10.1), 10.1, 25.).unwrap();
        assert!(a < 0.04 && b > 10.1 - 1e-6 && b < 10.1 + 1e-6, "{a} {b}");
        // between two neighbours: the word whole, and at most a fade of what stands beside it
        let near = [(0.5, 1.), (1., 1.31), (1.31, 2.)];
        let (a, b) = cut(&near, (1., 1.31), 3., 25.).unwrap();
        assert!(a <= 1. && b >= 1.31 && a > 0.97 && b < 1.34, "{a} {b}");
        // one frame a second cannot part them
        let near = [(0.6, 1.), (1., 1.1), (1.1, 1.5)];
        assert!(cut(&near, (1., 1.1), 3., 1.).is_err());
    }
}
