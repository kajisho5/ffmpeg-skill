//! Use a single output clock. Keep audio uncompressed until the last pass:
//! concatenating independently primed AAC segments would shift each next cut.
use super::*;
mod grade;
pub(super) struct Options {
    pub quality: String,
    pub normalize: bool,
    pub note: String,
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
            b = b.max(w.end + pad)
        }
    }
    a = a.max(lo);
    b = b.min(hi);
    let frames = ((b - a) * hz).round().max(1.) as u64;
    let length = frames as f64 / hz;
    if length < 0.06 || length > hi - lo + 0.001 {
        return Err(format!(
            "{}: need a longer gap for a frame-safe cut and 30ms fades",
            r.source
        ));
    }
    let start = a.min(hi - length).max(lo);
    let end = start + length;
    if t.words.iter().filter(|w| w.kind == "word").any(|w| {
        w.start < r.end && w.end > r.start && (w.start < start - 1e-7 || w.end > end + 1e-7)
    }) {
        return Err(format!(
            "{}: cut would split a word, widen the range",
            r.source
        ));
    }
    Ok((start, frames))
}
fn plan<'a>(edl: &'a Edl, takes: &'a BTreeMap<String, Take>) -> Result<Plan<'a>, String> {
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
        if edl.subtitles.as_deref() == Some("auto") && t.meta.audio && t.words.is_empty() {
            return Err(format!("missing word transcript for {}", r.source));
        }
        let (start, count) = edges(r, t, pad, hz)?;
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
            let mut w = w.clone();
            w.start = offset + (w.start - start).max(0.);
            w.end = offset + (w.end - start).min(duration);
            words.push(w)
        }
        cues.extend(edl.captions.cues(&words[before..]));
        ranges.push(json!({"source":r.source,"start":start,"end":start+duration,"output_start":offset,"frames":count,"grade":grade,"note":r.note,"beat":r.beat,"word_timing_available":!t.words.is_empty()}));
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
    for ov in &edl.overlays {
        if ov.start_in_output < 0.
            || ov.duration <= 0.
            || ov.start_in_output + ov.duration > duration + 0.001
        {
            return Err("overlay outside output".into());
        }
    }
    let report = json!({"ranges":ranges,"duration":duration,"frames":frames,"fps":rate_text,"words":words,"cue_count":cues.len()});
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
    fn extract(
        &self,
        dir: &str,
        name: &str,
        rate: &str,
        size: &str,
        preset: &str,
        crf: &str,
    ) -> Result<(), String> {
        let t = self.take;
        let color = if self.grade == "auto" {
            grade::auto(dir, &t.path, self.start, self.duration)?
        } else {
            grade::preset(self.grade)?.into()
        };
        let tone = if t.meta.hdr {
            "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p,"
        } else {
            ""
        };
        // A seek between source frames may leave a positive first video PTS.
        // Start the frame grid at zero before stream-copy concatenation.
        let vf = format!(
            "{tone}scale={size}:force_original_aspect_ratio=decrease:force_divisible_by=2,pad={size}:(ow-iw)/2:(oh-ih)/2,setsar=1,{color},tpad=stop_mode=clone:stop_duration=1,fps={rate}:start_time=0,trim=end_frame={},format=yuv420p",
            self.frames
        );
        let af = format!(
            "aresample=48000:async=1:first_pts=0,apad,atrim=end_sample={},afade=t=in:d=0.03,afade=t=out:st={:.9}:d=0.03",
            (self.duration * 48000.).round() as u64,
            self.duration - 0.03
        );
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
    base: &str,
    captions: bool,
    preset: &str,
    crf: &str,
    output: &str,
) -> Result<(), String> {
    let inputs: Vec<_> = edl.overlays.iter().map(|o| source(base, &o.file)).collect();
    let mut args = vec!["-i", "base.mov"];
    let mut chain = String::new();
    let mut last = "0:v:0".to_string();
    for (i, (ov, path)) in edl.overlays.iter().zip(&inputs).enumerate() {
        args.extend(["-i", path]);
        let a = ov.start_in_output;
        let b = a + ov.duration;
        chain.push_str(&format!("[{}:v]setpts=PTS-STARTPTS+{a:.9}/TB[o{i}];[{last}][o{i}]overlay=eof_action=pass:repeatlast=0:enable='gte(t,{a:.9})*lt(t,{b:.9})'[v{i}];",i+1));
        last = format!("v{i}");
    }
    if captions {
        chain.push_str(&format!("[{last}]{}[sub];", edl.captions.filter()?));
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
    if output.ends_with(".mov") {
        args.extend(["-c:a", "copy"])
    } else {
        args.extend(["-c:a", "aac", "-b:a", "192k"])
    }
    args.extend(["-movflags", "+faststart", output]);
    ff(dir, &args)?;
    Ok(())
}
pub(super) fn process(file: &str, opts: Option<Options>) -> Answer {
    let edl: Edl = decode(&read(file)?)?;
    let base = os::dirname(&os::abspath(file));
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
                &base,
                id,
                path,
                &edl.transcripts,
                &edl.fingerprints,
                edl.audio_track,
            )?,
        );
    }
    let p = plan(&edl, &takes)?;
    let first = &p.shots[0].take.meta;
    for ov in &edl.overlays {
        let path = source(&base, &ov.file);
        regular(&path)?;
    }
    let srt = match edl.subtitles.as_deref() {
        None | Some("none") => None,
        Some("auto") if p.cues.is_empty() => return Err("no words for automatic subtitles".into()),
        Some("auto") => Some(captions::srt_text(&p.cues)),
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
    let scale = f64::from(long) / f64::from(first.width.max(first.height));
    let even = |n: u32| ((f64::from(n) * scale / 2.).round() as u32).max(1) * 2;
    let size = format!("{}:{}", even(first.width), even(first.height));
    work(&base, "render-", |dir| {
        let mut list = String::new();
        if let Some(text) = &srt {
            write(dir, "master.srt", text)?
        }
        for (i, shot) in p.shots.iter().enumerate() {
            let name = format!("segment{i}.mov");
            shot.extract(dir, &name, &p.rate, &size, preset, crf)?;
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
        composite(
            dir,
            &edl,
            &base,
            srt.is_some(),
            preset,
            crf,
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
        if m.frames != Some(p.frames)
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
        let mut log = format!(
            "# {}\n\n{}\n\n{} frames at {} fps. {} joins to inspect.\n",
            opts.quality,
            opts.note,
            p.frames,
            p.rate,
            reviews.len()
        );
        for r in p.report["ranges"].as_array().unwrap() {
            log.push_str(&format!(
                "\n- {} {}–{} s at {} s",
                r["source"], r["start"], r["end"], r["output_start"]
            ))
        }
        write(dir, "project.md", &log)?;
        for name in ["base.mov", "list.txt", "mix.mov"] {
            let _ = fs::remove_file(join(dir, name));
        }
        for i in 0..p.shots.len() {
            let _ = fs::remove_file(join(dir, &format!("segment{i}.mov")));
        }
        Ok(
            json!({"output":output,"duration":m.duration,"audio_duration":m.audio_duration,"frames":m.frames,"cuts":reviews,"review":"needs_review","project":join(dir,"project.md"),"timeline":join(dir,"timeline.json")}),
        )
    })
}
