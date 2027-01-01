//! The cut a pacing profile makes (`silence --profile`): whole frames, their samples beside them, a
//! lossless master or an MP4, and the gate that measures the file against its source before it is
//! delivered and again on request (`verify --profile --source`).

use crate::analysis::{guard_sidecar, run_analysis};
use crate::args::Parsed;
use crate::decision::{bt709_matrix_args, hdr_rgb_matrix_args};
use crate::decision::{cpu_encoder_args, truthy};
use crate::os::path_join;
use crate::pacing::{Pcm, Profile, Seam, envelope, extract, number, pauses, plain, read_profile};
use crate::probe::{Role, probe};
use crate::runner::{ext_of, make_temp_dir, pin_aac_coder, remove_temp_dir, require_tool};
use crate::sha256::Sha256;
use crate::state::{DieOpts, die, die_hint, die_with, st};
use serde_json::{Map, Value, json};
use std::io::Write;

/// The digest of a plan that is carried out, for the run that does it.
pub const PLAN_ENV: &str = "FFMPEG_SKILL_PACING_PLAN_SHA256";

fn ffprobe(args: &[&str], path: &str) -> Value {
    let mut cmd = vec![require_tool("ffprobe"), "-v".into(), "error".into()];
    cmd.extend(args.iter().map(|a| a.to_string()));
    cmd.extend(["-of".into(), "json".into(), path.into()]);
    serde_json::from_str(&run_analysis(cmd, true, false).stdout).unwrap_or_default()
}

/// A number ffprobe writes as text.
fn read(v: &Value) -> Option<f64> {
    v.as_str().and_then(|s| s.parse().ok())
}

// ---- what is there ----------------------------------------------------------------------------

/// When each frame of the picture is shown, from its first, and when the last one ends: milliseconds.
fn frames(path: &str) -> Vec<f64> {
    let doc = ffprobe(
        &[
            "-select_streams",
            "v:0",
            "-show_frames",
            "-show_entries",
            "frame=best_effort_timestamp_time,duration_time,pkt_duration_time:stream=duration:stream_tags=DURATION",
        ],
        path,
    );
    let shown = doc["frames"].as_array().cloned().unwrap_or_default();
    let Some(last) = shown.last() else {
        die("pacing edits require a video stream")
    };
    let mut pts: Vec<f64> = vec![];
    for f in &shown {
        let Some(t) = read(&f["best_effort_timestamp_time"]) else {
            die("a video frame has no presentation timestamp")
        };
        if pts.last().is_some_and(|p| *p >= t * 1000.0) {
            die("expected increasing video presentation timestamps");
        }
        pts.push(t * 1000.0);
    }
    let (origin, end) = (pts[0], pts[pts.len() - 1]);
    let length = [&last["duration_time"], &last["pkt_duration_time"]];
    let length = length.into_iter().find_map(read).filter(|l| *l > 0.0);
    let stream = &doc["streams"][0];
    // of a last frame with no length: where the stream says it ends
    let tagged = || {
        let tag = stream["tags"]["DURATION"].as_str()?;
        let parts: Vec<f64> = tag.split(':').map_while(|p| p.parse().ok()).collect();
        let [h, m, s] = parts[..] else { return None };
        Some((h * 3600.0 + m * 60.0 + s) * 1000.0)
    };
    let stated = || read(&stream["duration"]).map(|d| (d + origin / 1000.0) * 1000.0);
    pts.push(match length {
        Some(l) => end + l * 1000.0,
        None => {
            let Some(at) = tagged().or_else(stated) else {
                die("final frame duration unavailable")
            };
            if at <= end {
                die("final video frame has no positive duration");
            }
            at
        }
    });
    pts.iter().map(|t| t - origin).collect()
}

/// The sound of a master, sample for sample on the picture's clock.
struct Sound {
    rate: f64,
    channels: usize,
    pcm: Pcm,
    /// The filter that puts it on that clock.
    alignment: String,
}

impl Sound {
    /// Sample frames there are.
    fn len(&self) -> i64 {
        (self.pcm.samples / self.channels) as i64
    }

    fn at(&self, ms: f64) -> i64 {
        (ms * self.rate / 1000.0).round_ties_even() as i64
    }

    /// The samples of the frames from `first` up to `end`.
    fn read(&self, first: i64, end: i64) -> Vec<i32> {
        let n = |k: i64| k.max(0) as usize * self.channels;
        self.pcm.read(n(first), n(end))
    }
}

fn sound(path: &str) -> Sound {
    let doc = ffprobe(&["-show_streams"], path);
    let streams = doc["streams"].as_array().cloned().unwrap_or_default();
    let of = |kind: &str| streams.iter().find(|s| s["codec_type"] == kind);
    let (Some(audio), Some(video), 2) = (of("audio"), of("video"), streams.len()) else {
        die("master requires one aligned audio stream and one video stream")
    };
    let doc = ffprobe(
        &[
            "-select_streams",
            "a:0",
            "-show_frames",
            "-show_entries",
            "frame=best_effort_timestamp_time,nb_samples",
        ],
        path,
    );
    let blocks = doc["frames"].as_array().cloned().unwrap_or_default();
    let start = |b: &Value| read(&b["best_effort_timestamp_time"]);
    let rate = read(&audio["sample_rate"]).filter(|r| *r > 0.0);
    let (Some(rate), Some(origin)) = (rate, blocks.first().and_then(start)) else {
        die("the sound's own clock could not be read")
    };
    let video = read(&video["start_time"]).unwrap_or(0.0);
    let delta = ((origin - video) * rate).round_ties_even() as i64;
    let alignment = match delta {
        ..0 => format!("atrim=start_sample={}", -delta),
        0 => String::new(),
        _ => format!("adelay={delta}S:all=1"),
    };
    let mut position = 0;
    for b in &blocks {
        let off = start(b).map_or(1.0, |t| t - origin - position as f64 / rate);
        if off.abs() > 0.00101 {
            die("audio timestamps differ from the decoded sample clock");
        }
        position += b["nb_samples"].as_i64().unwrap_or(0);
    }
    let pcm = Pcm::decode(path, &alignment, true);
    Sound {
        rate,
        channels: audio["channels"].as_u64().unwrap_or(1).max(1) as usize,
        pcm,
        alignment,
    }
}

/// `--protect-ranges`: what of the source no cut may touch, each with its reason.
fn protected(path: Option<&str>, end: f64) -> Vec<(f64, f64, Value)> {
    let Some(path) = path else { return vec![] };
    let said = crate::pyjson::read_json_said(path);
    let said = said.unwrap_or_else(|why| die(format!("--protect-ranges {path} {why}")));
    let Value::Array(rows) = said else {
        die("protect-ranges must be a list")
    };
    let mut out = vec![];
    for row in rows {
        if row["reason"].as_str().is_none_or(|r| r.trim().is_empty()) {
            die("protected interval requires a reason");
        }
        let (a, b) = (number(&row["start_ms"]), number(&row["end_ms"]));
        match (a, b) {
            (Some(a), Some(b)) if 0.0 <= a && a < b && b <= end => out.push((a, b, row)),
            _ => die("invalid protected interval in source milliseconds"),
        }
    }
    out.sort_by(|x, y| x.0.total_cmp(&y.0));
    out
}

/// What is left of a to b with these taken out; they come in order.
fn subtract<T: Copy + PartialOrd>(a: T, b: T, taken: &[(T, T)]) -> Vec<(T, T)> {
    let (mut at, mut left) = (a, vec![]);
    for (from, to) in taken.iter().copied() {
        if from >= b {
            break;
        }
        if at < from {
            left.push((at, if from < b { from } else { b }));
        }
        if to > at {
            at = to;
        }
    }
    if at < b {
        left.push((at, b));
    }
    left
}

// ---- the plan ---------------------------------------------------------------------------------

/// A stretch that stays: its frames, and the samples that go with them.
#[derive(Clone)]
struct Keep {
    first: usize,
    end: usize,
    start_ms: f64,
    end_ms: f64,
    last_ms: f64,
    first_sample: i64,
    end_sample: i64,
}

struct Plan {
    keep: Vec<Keep>,
    protected: Vec<(f64, f64, Value)>,
    long: Vec<(f64, f64)>,
    removed: Vec<(usize, usize)>,
    pts: Vec<f64>,
    sound: Sound,
}

impl Plan {
    fn json(&self) -> Value {
        let keep: Vec<Value> = self
            .keep
            .iter()
            .map(|k| {
                json!({"first_frame": k.first, "end_frame": k.end, "start_ms": k.start_ms, "end_ms": k.end_ms,
                    "last_frame_ms": k.last_ms, "first_sample": k.first_sample, "end_sample": k.end_sample})
            })
            .collect();
        let long = |(a, b): &(f64, f64)| json!({"start_ms": a, "end_ms": b});
        let kept: f64 = self.keep.iter().map(|k| k.end_ms - k.start_ms).sum();
        let whole = self.pts[self.pts.len() - 1];
        plain(json!({
            "contract": "pacing-cut-plan@1", "keep": keep,
            "protected": self.protected.iter().map(|p| p.2.clone()).collect::<Vec<_>>(),
            "long_pause_candidates": self.long.iter().map(long).collect::<Vec<_>>(),
            "cut_count": self.removed.len(), "input_ms": whole, "output_ms": kept, "removed_ms": whole - kept,
        }))
    }
}

/// How far a join is best moved, so that the sound runs on: the smallest step, the most crossings of
/// zero, the quietest place, the least move.
fn join_shift(sound: &Sound, end: i64, start: i64, radius: i64) -> i64 {
    let ch = sound.channels;
    let before = sound.read(end - 1 - radius, end + radius);
    let after = sound.read(start - radius, start + radius + 1);
    let score = |shift: &i64| {
        let k = (shift + radius) as usize * ch;
        let pairs = || before[k..k + ch].iter().zip(&after[k..k + ch]);
        let wide = |(a, b): (&i32, &i32)| (i64::from(*a), i64::from(*b));
        let step = pairs().map(wide).map(|(a, b)| (a - b).abs()).max();
        let loud = pairs().map(wide).map(|(a, b)| a.abs().max(b.abs())).max();
        let crossings = pairs().map(wide).filter(|(a, b)| a * b <= 0).count();
        (step, -(crossings as i64), loud, shift.abs())
    };
    (-radius..=radius).min_by_key(score).unwrap_or(0)
}

/// The first frame at or after `ms`, and the first after it.
fn at_or_after(pts: &[f64], ms: f64) -> usize {
    pts.partition_point(|t| *t < ms)
}

fn after(pts: &[f64], ms: f64) -> usize {
    pts.partition_point(|t| *t <= ms)
}

/// Where a pause is cut: an end down to what may stay there, one between two words down to the length
/// aimed at; None where it may stay as it is.
fn cut_of(p: &Profile, pts: &[f64], (a, b): (f64, f64), end: f64) -> Option<(f64, f64)> {
    let last = pts.len() - 1;
    if a == 0.0 {
        let edge = pts[at_or_after(pts, b - p.trim_leading).min(last)];
        return Some((0.0, b.min(edge)));
    }
    if b == end {
        let edge = pts[after(pts, a + p.trim_trailing).max(1) - 1];
        return Some((a.max(edge), pts[last]));
    }
    if b - a <= p.max_keep {
        return None;
    }
    let pads = p.pad_before + p.pad_after;
    let behind = match pads == 0.0 {
        true => p.target_keep / 2.0,
        false => p.target_keep * p.pad_after / pads,
    };
    let (start, stop) = (a + behind, b - (p.target_keep - behind));
    // whole frames may leave more than is allowed: then one more on either side
    let (i, j) = (at_or_after(pts, start), after(pts, stop));
    if i <= last && j >= 1 && b - a - (pts[j - 1] - pts[i]) > p.max_keep {
        let start = pts[i.max(1) - 1].max(a);
        return Some((start, b.min(pts[j.min(last)])));
    }
    Some((start, stop))
}

fn make_plan(path: &str, p: &Profile, protect: Option<&str>) -> Plan {
    let pts = frames(path);
    let sound = sound(path);
    let whole = sound.pcm.samples as f64 / sound.channels as f64;
    let (last, end_ms) = (pts.len() - 1, pts[pts.len() - 1]);
    let wanted = sound.at(end_ms);
    let short = (sound.rate * 0.001).round_ties_even() as i64;
    if sound.len() < wanted - short || (whole - wanted as f64).abs() > sound.rate * 0.05 {
        die_hint(
            format!(
                "source audio and picture durations differ: {:.3} s of sound and {:.3} s of picture",
                whole / sound.rate,
                end_ms / 1000.0
            ),
            "ffmpeg-skill cut IN --start 0 --accurate -o OUT writes both equally long",
        );
    }
    let (levels, duration) = envelope(path, &p.detection, &sound.alignment);
    let protected = protected(protect, end_ms);
    let margin = p.fade_ms.max(p.search_ms) + 1.0;
    let of = |(a, b, _): &(f64, f64, Value)| (a - margin, b + margin);
    let reserved: Vec<(f64, f64)> = protected.iter().map(of).collect();
    let (mut removed, mut long) = (Vec::<(usize, usize)>::new(), vec![]);
    for (a, b) in pauses(&levels, duration, &p.detection) {
        if b - a > p.flag_above {
            long.push((a, b));
        }
        if a == 0.0 && b == duration {
            die("no detected speech; refusing a whole-program silence edit");
        }
        let Some((start, end)) = cut_of(p, &pts, (a, b), duration) else {
            continue;
        };
        for (start, end) in subtract(start, end, &reserved) {
            let i = at_or_after(&pts, start);
            let Some(j) = after(&pts, end).checked_sub(1).filter(|j| *j >= i) else {
                continue;
            };
            let before = removed.last().map_or(0, |r| r.1);
            // too little would stay between this cut and the one before
            let thin = ((i - before.min(i)) as i64) < p.min_clip_frames
                || (!removed.is_empty() && pts[i] - pts[before] < p.merge_below);
            if i > before && thin {
                continue;
            }
            let ends_well = j == last || (last - j) as i64 >= p.min_clip_frames;
            if (j - i) as i64 >= p.min_removed_frames && ends_well {
                removed.push((i, j));
            }
        }
    }
    let spans = subtract(0, last, &removed);
    if spans.is_empty() {
        die("empty edit");
    }
    let mut keep: Vec<Keep> = spans
        .into_iter()
        .map(|(i, j)| Keep {
            first: i,
            end: j,
            start_ms: pts[i],
            end_ms: pts[j],
            last_ms: pts[j] - pts[j - 1],
            first_sample: sound.at(pts[i]),
            end_sample: sound.at(pts[j]).min(sound.len()),
        })
        .collect();
    if p.seam == Seam::Shift {
        for k in 1..keep.len() {
            let (end, start) = (keep[k - 1].end_sample, keep[k].first_sample);
            let left = (end - keep[k - 1].first_sample - 1).div_euclid(2);
            let right = (keep[k].end_sample - start - 1).div_euclid(2);
            let radius = sound.at(p.search_ms).min(left).min(right);
            let shift = join_shift(&sound, end, start, radius);
            keep[k - 1].end_sample += shift;
            keep[k].first_sample += shift;
        }
    }
    Plan {
        keep,
        protected,
        long,
        removed,
        pts,
        sound,
    }
}

// ---- the edit ---------------------------------------------------------------------------------

/// The sound that stays, a piece at a time, faded beside each join where the profile says so.
fn kept_sound(plan: &Plan, p: &Profile, mut take: impl FnMut(&[u8])) {
    let fade = match p.seam {
        Seam::Fade => (plan.sound.rate * p.fade_ms / 1000.0).round_ties_even() as i64,
        _ => 0,
    };
    let ch = plan.sound.channels;
    for (k, row) in plan.keep.iter().enumerate() {
        let (first, end) = (row.first_sample, row.end_sample);
        let n = fade.min((end - first).div_euclid(2));
        let most = (n - 1).max(1) as f64;
        for from in (first..end).step_by(65536) {
            let to = end.min(from + 65536);
            let mut samples = plan.sound.read(from, to);
            let mut scale = |at: i64, gain: f64| {
                let i = (at - from) as usize * ch;
                for s in &mut samples[i..i + ch] {
                    *s = (f64::from(*s) * gain).round_ties_even() as i32;
                }
            };
            if k > 0 {
                (from..to.min(first + n)).for_each(|at| scale(at, (at - first) as f64 / most));
            }
            if k + 1 < plan.keep.len() {
                (from.max(end - n)..to).for_each(|at| scale(at, (end - 1 - at) as f64 / most));
            }
            let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
            take(&bytes);
        }
    }
}

/// A command whose output is the run's own, or one that only measures.
fn carry_out(cmd: Vec<String>, measuring: bool) {
    match measuring {
        true => drop(run_analysis(cmd, true, false)),
        false => drop(crate::runner::run_ffmpeg_unechoed(cmd)),
    }
}

/// The lossless master: the frames that stay, each on its own time, and their samples.
fn render(path: &str, dest: &str, plan: &Plan, p: &Profile, tmp: &str, measuring: bool) {
    let raw = path_join(tmp, "audio.raw");
    let mut file = crate::files::own_file(&raw).unwrap_or_else(|e| crate::runner::no_room(&e));
    kept_sound(plan, p, |bytes| {
        file.write_all(bytes)
            .unwrap_or_else(|e| crate::runner::no_room(&e));
    });
    drop(file);
    let keep = &plan.keep;
    let of = |k: &Keep| format!("between(n,{},{})", k.first, k.end - 1);
    let select: Vec<String> = keep.iter().map(of).collect();
    let (mut offset, mut count) = ("PTS-STARTPTS".to_string(), 0);
    for w in keep.windows(2) {
        count += w[0].end - w[0].first;
        let gone = (1000.0 * (w[1].start_ms - w[0].end_ms)).round_ties_even() as i64;
        offset += &format!("-gte(N,{count})*{gone}");
    }
    let last = keep.iter().map(|k| k.end - k.first).sum::<usize>() - 1;
    let last_us = (keep[keep.len() - 1].last_ms * 1000.0).round_ties_even() as i64;
    let mut cmd = vec![require_tool("ffmpeg")];
    let channels = plan.sound.channels.to_string();
    let rate = plan.sound.rate.to_string();
    cmd.extend(
        [
            "-nostdin",
            "-v",
            "error",
            "-i",
            path,
            "-f",
            "s32le",
            "-ar",
            &rate,
            "-ac",
            &channels,
            "-i",
            &raw,
            "-map",
            "0:v:0",
            "-map",
            "1:a:0",
            "-vf",
            &format!(
                "settb=expr=1/1000000,select='{}',setpts='{offset}'",
                select.join("+")
            ),
            "-fps_mode",
            "passthrough",
            "-enc_time_base",
            "1:1000000",
            "-c:v",
            "ffv1",
            "-bsf:v",
            &format!("setts=duration='if(eq(N,{last}),{last_us},NEXT_PTS-PTS)'"),
            "-c:a",
            "pcm_s32le",
            "-map_chapters",
            "-1",
            "-f",
            "matroska",
            dest,
        ]
        .map(String::from),
    );
    carry_out(cmd, measuring);
}

fn frame_hashes(path: &str) -> Vec<String> {
    let mut cmd = vec![require_tool("ffmpeg")];
    let more = [
        "-nostdin",
        "-v",
        "error",
        "-i",
        path,
        "-map",
        "0:v:0",
        "-fps_mode",
        "passthrough",
        "-f",
        "framemd5",
        "-",
    ];
    cmd.extend(more.map(String::from));
    let told = run_analysis(cmd, true, false).stdout;
    let lines = told
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'));
    lines
        .filter_map(|l| Some(l.rsplit_once(',')?.1.trim().to_string()))
        .collect()
}

// ---- the gate ---------------------------------------------------------------------------------

/// What was measured of a cut file: each check by its name.
struct Gate {
    checks: Vec<(&'static str, bool)>,
    drift: f64,
    steps: Vec<f64>,
    remaining: Vec<(f64, f64)>,
    plan: Value,
}

impl Gate {
    fn passed(&self) -> bool {
        self.checks.iter().all(|(_, ok)| *ok)
    }

    fn json(&self) -> Vec<(String, Value)> {
        let checks: Map<String, Value> = self
            .checks
            .iter()
            .map(|(k, ok)| (k.to_string(), json!(ok)))
            .collect();
        [
            ("checks", Value::Object(checks)),
            ("verified", json!(self.passed())),
            ("max_frame_pts_error_ms", json!(self.drift)),
            ("boundary_sample_deltas", json!(self.steps)),
            ("output_pauses_ms", json!(self.remaining)),
            ("cut_plan", self.plan.clone()),
        ]
        .map(|(k, v)| (k.to_string(), v))
        .to_vec()
    }
}

/// The largest step of the sound within 2 ms of a join, of full scale.
fn step_at(sound: &Sound, join: i64) -> f64 {
    let radius = ((sound.rate * 0.002).round_ties_even() as i64).max(1);
    let (from, to) = ((join - radius).max(1), sound.len().min(join + radius + 1));
    let near = sound.read(from - 1, to);
    let pairs = near.iter().zip(near.iter().skip(sound.channels));
    let step = pairs
        .map(|(a, b)| (i64::from(*a) - i64::from(*b)).abs())
        .max();
    step.map_or(2.0, |s| s as f64 / 2f64.powi(31))
}

/// The master `output` measured against the plan its source gives.
fn verify(source: &str, output: &str, p: &Profile, protect: Option<&str>) -> Gate {
    let plan = make_plan(source, p, protect);
    let (actual_pts, actual) = (frames(output), sound(output));
    let (own, ch, pts) = (&plan.sound, plan.sound.channels, &plan.pts);
    let (mut expected, mut safe, mut joins) = (vec![], vec![], vec![]);
    let (mut time, mut samples, mut unharmed) = (0.0, 0i64, true);
    for (k, row) in plan.keep.iter().enumerate() {
        let (from, to) = (pts[row.first], pts[row.end]);
        expected.extend(pts[row.first..row.end].iter().map(|t| time + t - from));
        for (a, b, _) in plan.protected.iter().filter(|r| from <= r.0 && r.1 <= to) {
            let (first, end) = (own.at(*a), own.at(*b));
            let at = samples + first - row.first_sample;
            unharmed &=
                actual.channels == ch && own.read(first, end) == actual.read(at, at + end - first);
            safe.push((time + a - from, time + b - from));
        }
        time += to - from;
        samples += row.end_sample - row.first_sample;
        if k + 1 < plan.keep.len() {
            joins.push(samples);
        }
    }
    let kept: Vec<(usize, usize)> = plan.keep.iter().map(|k| (k.first, k.end)).collect();
    let removed = subtract(0, pts.len() - 1, &kept);
    let (levels, duration) = envelope(output, &p.detection, "");
    let remaining = pauses(&levels, duration, &p.detection);
    let all_safe = safe.len() == plan.protected.len();
    safe.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    let open: Vec<(f64, f64)> = remaining
        .iter()
        .flat_map(|(a, b)| subtract(*a, *b, &safe))
        .collect();
    let (before, now) = (frame_hashes(source), frame_hashes(output));
    let mut wanted = kept
        .iter()
        .flat_map(|(i, j)| before.get(*i..*j).unwrap_or(&[]));
    let same_frames = now.iter().all(|h| wanted.next() == Some(h)) && wanted.next().is_none();
    let mut sum = Sha256::default();
    kept_sound(&plan, p, |bytes| sum.update(bytes));
    let same_sound = sum.hex() == actual.pcm.digest();
    let steps: Vec<f64> = joins.iter().map(|j| step_at(&actual, *j)).collect();
    let shown = &actual_pts[..actual_pts.len() - 1];
    let off = expected.iter().zip(shown).map(|(a, b)| (a - b).abs());
    let drift = off.fold(None, |most: Option<f64>, d| {
        Some(most.map_or(d, |m| m.max(d)))
    });
    let drift = drift.unwrap_or(f64::INFINITY);
    let length = actual.pcm.samples as f64 / actual.channels as f64 / actual.rate * 1000.0;
    let ends = (actual_pts[actual_pts.len() - 1] - time).abs() <= 1.01;
    let enough = |n: usize, least: i64| n as i64 >= least;
    let checks = vec![
        ("residual", open.iter().all(|(a, b)| b - a <= p.max_keep)),
        (
            "leading",
            open.iter().all(|(a, b)| *a != 0.0 || *b <= p.trim_leading),
        ),
        (
            "trailing",
            open.iter()
                .all(|(a, b)| *b != duration || duration - a <= p.trim_trailing),
        ),
        (
            "min_clip_frames",
            kept.iter().all(|(i, j)| enough(j - i, p.min_clip_frames)),
        ),
        (
            "min_removed_frames",
            removed
                .iter()
                .all(|(i, j)| enough(j - i, p.min_removed_frames)),
        ),
        ("protected", all_safe && unharmed),
        ("kept_content", same_sound && same_frames),
        (
            "sample_rate",
            actual.rate == own.rate && actual.channels == ch,
        ),
        ("clicks", steps.iter().all(|s| *s <= p.max_delta)),
        (
            "timestamps",
            shown.len() == expected.len() && drift <= 1.01 && ends,
        ),
        ("audio_duration", (length - time).abs() <= 1.01),
    ];
    Gate {
        checks,
        drift,
        steps,
        remaining,
        plan: plan.json(),
    }
}

/// The source of an MP4 delivery, whose size a 4:2:0 picture can have.
fn deliverable(source: &str) -> Value {
    let meta = probe(source, Role::Inspect);
    let odd = |k: &str| meta["video"][k].as_i64().unwrap_or(0) % 2 != 0;
    if odd("width") || odd("height") {
        die_hint(
            "the source has odd dimensions, which a 4:2:0 MP4 cannot hold",
            "make them even first (ffmpeg-skill fit --width/--height), or write the .mkv master",
        );
    }
    meta
}

/// The MP4 of a master; what it is asked to hold: the picture's codec and format, the sound's codec.
fn deliver(master: &str, dest: &str, source: &str, measuring: bool) -> [&'static str; 3] {
    let meta = deliverable(source);
    let hdr = truthy(&meta["video"]["bt2020_or_hdr"]);
    let codec = if hdr { "hevc" } else { "h264" };
    let mut cmd = vec![require_tool("ffmpeg")];
    let more = [
        "-v",
        "error",
        "-nostdin",
        "-i",
        master,
        "-map",
        "0:v:0",
        "-map",
        "0:a:0",
        "-fps_mode",
        "passthrough",
        "-enc_time_base",
        "1:1000000",
    ];
    cmd.extend(more.map(String::from));
    cmd.extend(cpu_encoder_args(codec, 23, "medium", &meta, true));
    let of_rgb = hdr_rgb_matrix_args(&meta);
    cmd.extend(match of_rgb.is_empty() && !hdr {
        true => bt709_matrix_args(&meta),
        false => of_rgb,
    });
    cmd.extend(["-c:a".into(), "aac".into(), dest.into()]);
    carry_out(pin_aac_coder(cmd), measuring);
    match hdr {
        true => ["hevc", "yuv420p10le", "aac"],
        false => ["h264", "yuv420p", "aac"],
    }
}

fn delivery_checks(master: &str, output: &str, asked: [&str; 3]) -> Vec<(&'static str, bool)> {
    let of = |path: &str| {
        let doc = ffprobe(&["-show_streams"], path);
        let streams = doc["streams"].as_array().cloned().unwrap_or_default();
        let last = |kind: &str| streams.iter().rfind(|s| s["codec_type"] == kind).cloned();
        (
            last("video").unwrap_or_default(),
            last("audio").unwrap_or_default(),
        )
    };
    let ((v0, a0), (v, a)) = (of(master), of(output));
    let (wanted, shown) = (frames(master), frames(output));
    let near = |a: f64, b: f64, most: f64| (a - b).abs() <= most;
    let format = v["pix_fmt"].as_str().unwrap_or("").replace("yuvj", "yuv");
    let starts = (read(&a["start_time"]), read(&v["start_time"]));
    let length = read(&a["duration"]).map(|d| d * 1000.0);
    let end = wanted[wanted.len() - 1];
    vec![
        (
            "delivery_codecs",
            v["codec_name"] == asked[0] && format == asked[1] && a["codec_name"] == asked[2],
        ),
        (
            "delivery_geometry",
            ["width", "height"].iter().all(|k| v[*k] == v0[*k]),
        ),
        (
            "delivery_frames",
            shown.len() == wanted.len()
                && shown.iter().zip(&wanted).all(|(a, b)| near(*a, *b, 1.01)),
        ),
        (
            "delivery_audio",
            ["sample_rate", "channels"].iter().all(|k| a[*k] == a0[*k]),
        ),
        (
            "delivery_sync",
            matches!(starts, (Some(a), Some(v)) if near(a, v, 0.00101))
                && length.is_some_and(|l| near(l, end, 1.1)),
        ),
    ]
}

/// A delivered MP4 against the one its source gives, made again here.
fn verify_delivery(source: &str, output: &str, p: &Profile, protect: Option<&str>) -> Gate {
    deliverable(source);
    let tmp = make_temp_dir("ffskill_pacing_");
    let (master, expected) = (
        path_join(&tmp, "expected.mkv"),
        path_join(&tmp, "expected.mp4"),
    );
    render(
        source,
        &master,
        &make_plan(source, p, protect),
        p,
        &tmp,
        true,
    );
    let mut gate = verify(source, &master, p, protect);
    let asked = deliver(&master, &expected, source, true);
    gate.checks.extend(delivery_checks(&master, output, asked));
    let same = frame_hashes(&expected) == frame_hashes(output);
    gate.checks.push(("delivery_picture_content", same));
    let digest = |path: &str| Pcm::decode(path, "", true).digest();
    let same = digest(&expected) == digest(output);
    gate.checks.push(("delivery_audio_content", same));
    remove_temp_dir(&tmp);
    gate
}

/// The digest of a plan, whole numbers and others written alike.
pub fn plan_digest(plan: &Value) -> String {
    fn alike(v: &Value) -> Value {
        match v {
            Value::Number(n) => json!(n.as_f64()),
            Value::Array(a) => a.iter().map(alike).collect(),
            Value::Object(o) => {
                let mut keys: Vec<&String> = o.keys().collect();
                keys.sort();
                keys.into_iter()
                    .map(|k| (k.clone(), alike(&o[k])))
                    .collect::<Map<_, _>>()
                    .into()
            }
            other => other.clone(),
        }
    }
    crate::py::sha256_hex(crate::compact(&alike(plan)).as_bytes())
}

// ---- the two commands -------------------------------------------------------------------------

fn failed(said: &str, extra: Vec<(String, Value)>) -> ! {
    let extra = [("output".to_string(), Value::Null)]
        .into_iter()
        .chain(extra)
        .collect();
    die_with(
        "verification",
        said,
        DieOpts {
            extra,
            ..Default::default()
        },
    )
}

/// The result, where it was asked for as JSON and where it was not.
fn say(output: Option<&str>, verified: bool, more: Vec<(String, Value)>) {
    let (dry, commands) = {
        let s = st();
        (s.dry_run, s.commands.clone())
    };
    let mut doc = Map::new();
    doc.insert("status".into(), json!("completed"));
    doc.insert("output".into(), json!(output));
    doc.insert("dry_run".into(), json!(dry));
    doc.insert("verified".into(), json!(verified));
    doc.insert("commands".into(), json!(commands));
    doc.extend(more);
    crate::state::merge_collector(&mut doc);
    println!("{}", crate::pretty(&Value::Object(doc)));
}

/// Only what this mode reads may be typed beside it.
fn only_these(allowed: &[&str]) {
    for word in crate::args::argv().iter().take_while(|w| *w != "--") {
        let flag = word.split('=').next().unwrap_or("");
        if word.starts_with('-') && !allowed.contains(&flag) {
            die(format!("unsupported option in pacing mode: {word}"));
        }
    }
}

fn there(paths: &[String]) {
    for path in paths {
        if !std::path::Path::new(path).is_file() {
            die(format!("missing local media: {path}"));
        }
        crate::bounds::refuse_input_outside(path);
    }
}

const SHARED: [&str; 7] = [
    "--profile",
    "--protect-ranges",
    "--json",
    "--json-brief",
    "--dry-run",
    "--timeout",
    "--source",
];

/// `verify OUTPUT --profile P --source FILE`
pub fn check(a: &Parsed) {
    let text = |k: &str| a.str(k).filter(|v| !v.is_empty());
    let (profile, source) = (text("profile"), text("source"));
    let (Some(profile), Some(source), [output]) = (&profile, source, &a.inputs[..]) else {
        die("verify requires one output, --profile and --source")
    };
    let profile = read_profile(profile);
    only_these(&SHARED);
    there(&[source.clone(), output.clone()]);
    let gate = match ext_of(output).eq_ignore_ascii_case(".mp4") {
        true => verify_delivery,
        false => verify,
    };
    let protect = text("protect_ranges");
    let gate = gate(&source, output, &profile, protect.as_deref());
    if !gate.passed() {
        failed("pacing verification failed", gate.json());
    }
    say(None, true, gate.json());
}

/// `silence INPUT --profile P [-o OUTPUT]`, and `silence --extract-profile`.
pub fn cut(a: &Parsed) {
    let text = |k: &str| a.str(k).filter(|v| !v.is_empty());
    let (profile, protect, dest) = (text("profile"), text("protect_ranges"), text("output"));
    let extracts = a.flag("extract_profile");
    let references = a.list("references");
    if extracts && (profile.is_some() || protect.is_some()) {
        die("profile extraction cannot apply an edit");
    }
    if !extracts && profile.is_none() {
        die("--references or --protect-ranges requires a pacing mode");
    }
    if !extracts && !references.is_empty() {
        die("--references requires --extract-profile");
    }
    let rules = profile.as_deref().map(read_profile);
    let mut allowed = SHARED[..6].to_vec();
    allowed.extend([
        "-o",
        "--output",
        "--overwrite",
        "--extract-profile",
        "--references",
        "--max-cuts",
    ]);
    if rules.is_some() {
        allowed.push("--plan");
    }
    only_these(&allowed);
    let inputs: Vec<String> = [a.input.clone()].into_iter().chain(references).collect();
    there(&inputs);
    let (dry, overwrite) = {
        let s = st();
        (s.dry_run, s.overwrite)
    };
    let planned = crate::planfile::asked();
    if planned && dest.is_none() {
        die("saving a replayable pacing plan requires -o OUTPUT.mkv");
    }
    if dest.is_none() && !extracts && !dry {
        die("supply -o OUTPUT.mkv for the lossless pacing master");
    }
    let ext = dest
        .as_ref()
        .map(|d| ext_of(d).to_lowercase())
        .unwrap_or_default();
    if let Some(d) = &dest {
        let fits = match extracts {
            true => ext == ".json",
            false => ext == ".mkv" || ext == ".mp4",
        };
        if !fits {
            die("expected a JSON profile or a .mkv/.mp4 media output");
        }
        let named = inputs.iter().chain(&profile).chain(&protect);
        let named: Vec<&str> = named.map(String::as_str).collect();
        guard_sidecar(d, &named, &[]);
        if ext == ".mp4" {
            deliverable(&a.input);
        }
    }
    let written = dest.as_deref().filter(|_| !dry);
    let Some(rules) = rules else {
        let profile = extract(&inputs);
        if let Some(d) = written {
            crate::analysis::write_sidecar(d, &(crate::pretty(&profile) + "\n"));
        }
        return say(written, false, vec![("profile".into(), profile)]);
    };
    let plan = make_plan(&a.input, &rules, protect.as_deref());
    if !dry && plan.removed.len() as i128 > a.int("max_cuts").unwrap_or(400) {
        die("pacing edit exceeds --max-cuts");
    }
    let doc = plan.json();
    let expected = std::env::var(PLAN_ENV).ok().filter(|v| !v.is_empty());
    if expected.is_some_and(|e| e != plan_digest(&doc)) {
        die("measured pacing plan differs from the reviewed frame/sample ranges");
    }
    let mut report = vec![("cut_plan".to_string(), doc)];
    if planned {
        let named = inputs.iter().chain(&protect).chain(&profile);
        named.for_each(|f| crate::planfile::reads(f));
        let path = crate::planfile::write(dest.as_deref(), &report);
        report.push(("plan".into(), json!(path)));
    }
    let Some(dest) = written else {
        return say(None, false, report);
    };
    let folder = crate::py::path_parent(&crate::runner::realpath(dest));
    let tmp = crate::runner::make_dir_in(&folder, "ffskill_pacing_");
    let tmp = tmp.unwrap_or_else(|e| crate::runner::no_room(&e));
    st().temp_dirs.push(tmp.clone());
    let master = path_join(&tmp, "master.mkv");
    render(&a.input, &master, &plan, &rules, &tmp, false);
    drop(plan);
    let mut gate = verify(&a.input, &master, &rules, protect.as_deref());
    if !gate.passed() {
        failed("pacing verification failed before publication", gate.json());
    }
    let mut staged = master.clone();
    if ext == ".mp4" {
        staged = path_join(&tmp, "delivery.mp4");
        let asked = deliver(&master, &staged, &a.input, false);
        let checks = delivery_checks(&master, &staged, asked);
        if !checks.iter().all(|(_, ok)| *ok) {
            let checks: Map<String, Value> = checks
                .iter()
                .map(|(k, ok)| (k.to_string(), json!(ok)))
                .collect();
            failed(
                "pacing delivery failed before publication",
                vec![("checks".into(), Value::Object(checks))],
            );
        }
        gate.checks.extend(checks);
    }
    let steps = gate
        .checks
        .iter()
        .map(|(k, ok)| json!({"step": k, "ok": ok}));
    report.push(("verification".into(), steps.collect()));
    // a file that came to be there while this one was made is not replaced unasked
    if !overwrite && std::path::Path::new(dest).exists() {
        die(format!(
            "{dest} is there now, and was not when this run began"
        ));
    }
    crate::runner::place_output_move(&staged, dest);
    remove_temp_dir(&tmp);
    say(Some(dest), true, report);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_left_of_a_stretch() {
        assert_eq!(
            subtract(0, 10, &[(2, 4), (3, 6), (9, 12)]),
            [(0, 2), (6, 9)]
        );
        assert_eq!(subtract(0, 10, &[(0, 10)]), []);
        assert_eq!(subtract(2.0, 5.0, &[(7.0, 8.0)]), [(2.0, 5.0)]);
    }

    #[test]
    fn a_plan_reads_the_same_whoever_wrote_its_numbers() {
        let a = json!({"keep": [{"start_ms": 0, "end_ms": 40.5}], "cut_count": 1});
        let b = json!({"cut_count": 1.0, "keep": [{"end_ms": 40.5, "start_ms": 0.0}]});
        assert_eq!(plan_digest(&a), plan_digest(&b));
        assert_ne!(plan_digest(&a), plan_digest(&json!({"keep": []})));
    }
}
