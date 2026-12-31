//! check --content, ported from ffmpeg-skill's check.py and `_common.probe`: how much of the running
//! time is black, frozen or silent, the sound's dropouts, a flat first frame, single-frame flashes,
//! and frames lost or doubled in the timestamps (one decode of both streams, then a sound-only pass
//! and two picture passes). Every template of render asks for these rows.

use crate::analysis::{run_analysis, sound_clock};
use crate::checkrows::Rows;
use crate::decision::truthy;
use crate::py::g;
use crate::round_to;
use crate::runner::{classify_ffmpeg_failure, incomplete_input, require_tool, run_quiet};
use crate::state::{DieOpts, die_with, warn};
use serde_json::{Value, json};

type Spans = Vec<(f64, f64)>;

const FLAT_STD: f64 = 4.0;
const SILENT_DBFS: f64 = -50.0;

fn words(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| s.to_string()).collect()
}

/// `name` then [0-9.]+ (after any white space): each value and where its match ends.
fn number_after(text: &str, name: &str) -> Option<(f64, usize)> {
    let rest = text.strip_prefix(name)?;
    let skipped = rest.len() - rest.trim_start().len();
    let digits = rest[skipped..]
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len() - skipped);
    let v = rest[skipped..skipped + digits].parse().ok()?;
    Some((v, name.len() + skipped + digits))
}

/// Each `NAME_start: N` / `NAME_end: N` pair of a detector's log; one still open ends at `end`.
fn spans(log: &str, name: &str, close: &dyn Fn(f64) -> f64, end: Option<f64>) -> Spans {
    let (opens, closes) = (format!("{name}_start:"), format!("{name}_end:"));
    let mut out = vec![];
    let mut start = None;
    for (i, _) in log.match_indices(&format!("{name}_")) {
        if let Some((v, _)) = number_after(&log[i..], &opens) {
            start = Some(v);
        } else if let Some((v, _)) = number_after(&log[i..], &closes)
            && let Some(s) = start.take()
        {
            out.push((s, close(v)));
        }
    }
    if let (Some(s), Some(e)) = (start, end) {
        out.push((s, e));
    }
    out
}

fn black_spans(log: &str, close: &dyn Fn(f64) -> f64) -> Spans {
    log.match_indices("black_start:")
        .filter_map(|(i, _)| {
            let (s, n) = number_after(&log[i..], "black_start:")?;
            let rest = &log[i + n..];
            let (e, _) = number_after(rest.trim_start(), "black_end:")?;
            rest.starts_with(char::is_whitespace)
                .then_some((s, close(e)))
        })
        .collect()
}

fn failed(what: &str, stderr: &str) -> ! {
    let tail: Vec<char> = stderr.trim().chars().collect();
    let tail: String = tail[tail.len().saturating_sub(800)..].iter().collect();
    let (reason, hint, details) = match classify_ffmpeg_failure(stderr) {
        Some((r, h, d)) => (Some(r), Some(h), Some(d)),
        None => (None, None, None),
    };
    die_with(
        "ffmpeg",
        format!("{what} detection failed:\n{tail}"),
        DieOpts {
            hint,
            reason,
            details,
            ..Default::default()
        },
    )
}

/// The presentation time of every frame of the first video stream, from its packets.
pub fn presentation_times(path: &str, start: f64) -> Vec<f64> {
    let mut cmd = vec![require_tool("ffprobe")];
    cmd.extend(words(&[
        "-v",
        "error",
        "-select_streams",
        "V:0",
        "-show_entries",
        "packet=pts_time",
        "-of",
        "csv=p=0",
        path,
    ]));
    let o = run_quiet(cmd);
    if !o.ok() {
        return vec![];
    }
    let mut times = vec![];
    for line in o.stdout.split_whitespace() {
        match crate::state::parse_py_float(line.split(',').next().unwrap_or("")) {
            Some(t) => times.push(t),
            None => return vec![],
        }
    }
    times.retain(|t| *t >= start - 1e-6);
    times.sort_by(f64::total_cmp);
    times
}

/// Frame `n` on look's timeline: exact from `pts`, else "~" its index over the average rate.
pub fn frame_time(n: usize, v: &Value, meta: &Value, pts: &[f64]) -> String {
    let origin = meta["start_time"].as_f64().unwrap_or(0.0);
    if let Some(t) = pts.get(n) {
        return format!("{:.2}s", (t - origin).max(0.0));
    }
    let fps = v["fps"].as_f64().unwrap_or(0.0);
    let lead = (v["start_time"].as_f64().unwrap_or(0.0) - origin).max(0.0);
    if fps != 0.0 {
        format!("~{:.2}s", lead + n as f64 / fps)
    } else {
        format!("frame {n}")
    }
}

fn dropouts(path: &str, meta: &Value, end: f64) -> Spans {
    let mut cmd = vec![require_tool("ffmpeg")];
    cmd.extend(words(&[
        "-hide_banner",
        "-nostdin",
        "-copyts",
        "-i",
        path,
        "-map",
        "0:a:0",
        "-af",
    ]));
    cmd.push(format!(
        "{},apad=pad_dur=2,silencedetect=noise=-80dB:d=0.02",
        sound_clock(meta, 0.0, true)
    ));
    cmd.extend(words(&["-f", "null", "-"]));
    let o = run_analysis(cmd, false, true);
    if !o.ok() {
        failed("dropout", &o.stderr);
    }
    spans(&o.stderr, "silence", &|v| v, None)
        .into_iter()
        .filter(|(s, e)| {
            *s > 0.05 && (end == 0.0 || *e < end - 0.05) && (0.02..=1.0).contains(&(e - s))
        })
        .collect()
}

/// (mean, standard deviation) of the first frame's luma at 64x36.
fn first_frame(path: &str) -> Option<(f64, f64)> {
    let mut cmd = vec![require_tool("ffmpeg")];
    cmd.extend(words(&[
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-i",
        path,
        "-map",
        "0:V:0",
        "-frames:v",
        "1",
        "-vf",
        "scale=64:36:flags=area,format=gray",
        "-f",
        "rawvideo",
        "-",
    ]));
    let o = run_analysis(cmd, false, true);
    let px = o.raw.get(..64 * 36).filter(|_| o.ok())?;
    let n = px.len() as f64;
    let sum: u64 = px.iter().map(|p| u64::from(*p)).sum();
    let squares: u64 = px.iter().map(|p| u64::from(*p).pow(2)).sum();
    let var = (n * squares as f64 - (sum as f64).powi(2)) / (n * n);
    Some((sum as f64 / n, var.sqrt()))
}

/// detect_flashes(): frames unlike both neighbours while those match; None when nothing decoded.
fn flashes(path: &str) -> Option<Vec<usize>> {
    let graph = "[0:V:0]scale=64:36:flags=area,format=gray16le,split=3[a][b][c];\
        [a]tblend=all_mode=difference,scale=1:1:flags=area[d];\
        [b]tmix=frames=3:weights='-1 0 1':scale=1,scale=1:1:flags=area[p];\
        [c]tmix=frames=3:weights='1 0 -1':scale=1,scale=1:1:flags=area[q];\
        [d][p][q]hstack=inputs=3";
    let mut cmd = vec![require_tool("ffmpeg")];
    cmd.extend(words(&[
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-i",
        path,
        "-filter_complex",
        graph,
        "-fps_mode",
        "passthrough",
        "-f",
        "rawvideo",
        "-",
    ]));
    let o = run_analysis(cmd, false, true);
    if !o.ok() {
        let last = o.stderr.trim().lines().last().map(str::to_string);
        let last = last.unwrap_or(format!("ffmpeg exited {}", o.code));
        warn(
            &format!(
                "flash detection failed: {}",
                last.chars().take(300).collect::<String>()
            ),
            "flash_pass_failed",
            vec![],
        );
        return None;
    }
    if o.raw.len() < 6 {
        return None;
    }
    // record r is frame r + 1: a zero record in front puts every value at its own frame's index
    let data = [vec![0u8; 6], o.raw].concat();
    let n = data.len() / 6;
    let record = |i: usize| {
        let at = |k: usize| {
            f64::from(u16::from_le_bytes([data[i * 6 + k], data[i * 6 + k + 1]])) / 256.0
        };
        (at(0), at(2) + at(4))
    };
    let mut found = vec![];
    let mut into = if n > 1 { record(1).0 } else { 0.0 };
    for i in 1..n.saturating_sub(1) {
        let (out, back) = record(i + 1);
        if into >= 12.0 && out >= 12.0 && back <= 0.25 * into.min(out) {
            found.push(i);
        }
        into = out;
    }
    Some(found)
}

fn total(s: &Spans) -> f64 {
    s.iter().fold(0.0, |t, (a, b)| t + (b - a).max(0.0))
}

/// The time a track does not fill, as spans like the ones measured in it.
fn with_ends(mut all: Spans, meta: &Value, track: &str, end: f64) -> Spans {
    const LEAST: f64 = 0.5;
    let t = &meta[track];
    let start = |v: &Value| v["start_time"].as_f64().unwrap_or(0.0);
    let from = start(t) - crate::decision::file_origin(meta);
    if t.is_null() || end <= 0.0 {
        return all;
    }
    if from > LEAST {
        all.push((0.0, from.min(end)));
    }
    if let Some(length) = crate::analysis::own_length(t)
        && end - (from + length) > LEAST
    {
        all.push(((from + length).max(0.0), end));
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Spans = vec![];
    for (a, b) in all {
        match out.last_mut() {
            Some(l) if a <= l.1 + 0.05 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// `: 0.00-1.50s, ...` on the file's clock, the first five.
fn at(s: &Spans) -> String {
    if s.is_empty() {
        return String::new();
    }
    let shown: Vec<String> = s
        .iter()
        .take(5)
        .map(|(a, b)| format!("{a:.2}-{b:.2}s"))
        .collect();
    format!(": {}{}", shown.join(", "), more(s.len()))
}

fn more(n: usize) -> &'static str {
    if n > 5 { " ..." } else { "" }
}

fn frame_timing(path: &str, v: &Value, origin: f64, row: &mut Rows) {
    let pts = presentation_times(path, v["start_time"].as_f64().unwrap_or(0.0));
    let want = "one frame every usual step (the median), no gap and no repeated time";
    if pts.len() == 1 {
        return row.add(
            "frame timing",
            "PASS",
            json!("1 frame: no step to compare"),
            want,
            "",
            "",
        );
    }
    let steps: Vec<(f64, f64)> = pts.windows(2).map(|w| (w[0], w[1] - w[0])).collect();
    let mut sizes: Vec<f64> = steps.iter().map(|s| s.1).collect();
    sizes.sort_by(f64::total_cmp);
    let usual = sizes.get(sizes.len() / 2).copied().unwrap_or(0.0);
    if usual <= 1e-6 {
        return row.add(
            "frame timing",
            "WARN",
            json!("could not measure"),
            want,
            "remux the file (ffmpeg-skill export --preset copy) and check it again",
            "the frame times could not be read, so a dropped or doubled frame would not be seen",
        );
    }
    let repeated = steps.iter().filter(|s| s.1 <= 1e-6).count();
    let gaps: Vec<i64> = steps
        .iter()
        .filter(|s| s.1 > 1.5 * usual)
        .map(|s| (s.1 / usual).round_ties_even() as i64 - 1)
        .collect();
    let mut odd: Vec<(f64, i64)> = steps
        .iter()
        .filter(|s| s.1 <= 1e-6 || s.1 > 1.5 * usual)
        .map(|s| {
            let missing = (s.1 / usual).round_ties_even() as i64 - 1;
            (s.0, if s.1 <= 1e-6 { 0 } else { missing })
        })
        .collect();
    odd.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let shown: Vec<String> = odd
        .iter()
        .take(5)
        .map(|(a, n)| {
            let what = if *n != 0 {
                format!("{n} missing")
            } else {
                "repeated".into()
            };
            format!("{:.2}s ({what})", a - origin)
        })
        .collect();
    let mut value = String::new();
    if repeated > 0 {
        value = format!("{repeated} repeated, ");
    }
    value.push_str(&format!(
        "{} missing in {} gap{}",
        gaps.iter().sum::<i64>(),
        gaps.len(),
        if gaps.len() != 1 { "s" } else { "" }
    ));
    if !shown.is_empty() {
        value.push_str(&format!(": {}{}", shown.join(", "), more(odd.len())));
    }
    value.push_str(&format!(
        " ({} frames, usual step {:.1} ms)",
        pts.len(),
        usual * 1000.0
    ));
    row.add(
        "frame timing",
        if repeated > 0 {
            "FAIL"
        } else if !gaps.is_empty() {
            "WARN"
        } else {
            "PASS"
        },
        json!(value),
        want,
        if odd.is_empty() {
            ""
        } else {
            "ffmpeg-skill look at those times: frames lost at capture or at a join (re-export with ffmpeg-skill export writes every frame on the grid); a phone lowers its rate in low light on purpose"
        },
        "two frames at one time play as one, and in a gap the player holds the last frame",
    );
    row.measured(odd.len(), json!({"max": 0}), "gaps");
}

/// A row for a file that is not whole, judged by what its decode said in `log`; none for one that is.
fn damage(path: &str, has_v: bool, dur: f64, log: &str, row: &mut Rows) {
    const LOST: [&str; 5] = [
        "Invalid data found when processing input",
        "no frame!",
        "error while decoding",
        "corrupt decoded frame",
        "concealing",
    ];
    let said: Vec<&str> = log.split(['\r', '\n']).collect();
    // what a decoder says begins with its name; a title or a file's name does not
    let decoder = || {
        said.iter()
            .filter(|l| l.starts_with('[') || l.starts_with("Error "))
    };
    let last = |name: &str| {
        let line = said
            .iter()
            .rfind(|l| l.contains("time=") && l.contains(name))?;
        line.split(name).nth(1)?.split_whitespace().next()
    };
    let (want, name) = ("every picture and all of the sound decodes", "whole file");
    let why =
        "a player stops, jumps or shows a broken picture there, whatever length the file states";
    if decoder().any(|l| incomplete_input(l).is_some()) {
        let to = last("time=").unwrap_or("?");
        return row.add(
            name,
            "FAIL",
            json!(format!("cut short: {dur:.2}s stated, there is something up to {to}")),
            want,
            "copy or download it again from its source; ffmpeg-skill export --preset copy --repair writes the part that is there",
            why,
        );
    }
    let bad = decoder()
        .filter(|l| LOST.iter().any(|b| l.contains(b)))
        .count();
    if bad == 0 {
        return;
    }
    let shown = last("frame=").and_then(|n| n.parse::<usize>().ok());
    let all = if has_v {
        presentation_times(path, 0.0).len()
    } else {
        0
    };
    let lost = shown.map_or(0, |n| all.saturating_sub(n));
    row.add(
        name,
        if lost * 100 > all { "FAIL" } else { "WARN" },
        json!(match lost {
            0 => format!("damaged: {bad} errors while decoding"),
            _ => format!("damaged: {lost} of {all} frames do not decode"),
        }),
        want,
        "copy or download it again from its source; a recording that was joined in the middle loses only its first moment: ffmpeg-skill cut it away",
        why,
    );
}

/// The --content rows of `path`, `dur` its length (0 when it states none).
pub fn rows(path: &str, meta: &Value, dur: f64, row: &mut Rows) {
    let v = &meta["video"];
    let (has_v, has_a) = (truthy(v), truthy(&meta["audio"]));
    if !has_v && !has_a {
        return;
    }
    let mut cmd = vec![require_tool("ffmpeg")];
    cmd.extend(words(&["-hide_banner", "-nostdin", "-i", path]));
    if has_v {
        cmd.extend(words(&[
            "-map",
            "0:V:0",
            "-vf",
            "blackdetect=d=0.1:pix_th=0.1,freezedetect=n=-60dB:d=0.5",
        ]));
    }
    if has_a {
        cmd.extend(words(&[
            "-map",
            "0:a:0",
            "-af",
            "silencedetect=noise=-50dB:d=0.5",
        ]));
    }
    cmd.extend(words(&["-f", "null", "-"]));
    let o = run_analysis(cmd, false, true);
    if !o.ok() {
        failed("content", &o.stderr);
    }
    let end = dur.max(0.0);
    damage(path, has_v, end, &o.stderr, row);
    let close = |x: f64| if end != 0.0 { x.min(end) } else { x };
    let black = black_spans(&o.stderr, &close);
    let frozen = spans(&o.stderr, "lavfi.freezedetect.freeze", &|x| x, Some(end));
    let silence = spans(&o.stderr, "silence", &close, Some(end));
    // what lies before a track begins and after it ends is heard and seen too
    let frozen = with_ends(frozen, meta, "video", end);
    let silence = with_ends(silence, meta, "audio", end);
    let gaps = if has_a {
        dropouts(path, meta, end)
    } else {
        vec![]
    };
    if end == 0.0 {
        for (name, there) in [("black", has_v), ("frozen", has_v), ("silence", has_a)] {
            if there {
                row.add(
                    name,
                    "WARN",
                    json!("could not measure"),
                    "a share of the running time",
                    "remux the file (ffmpeg-skill export --preset copy) so the container states its length, then check again",
                    "the file does not state its length, so this share of it could not be worked out",
                );
            }
        }
    }
    let origin = meta["start_time"].as_f64().unwrap_or(0.0);
    let grade = |x: f64, warn: f64, fail: f64| {
        if x >= fail {
            "FAIL"
        } else if x > warn {
            "WARN"
        } else {
            "PASS"
        }
    };
    if has_v && end != 0.0 {
        let share = total(&black) / end;
        row.add(
            "black",
            grade(share, 0.10, 0.95),
            json!(format!("{:.0}% black{}", share * 100.0, at(&black))),
            "<= 10% black",
            "ffmpeg-skill look --at a time in the black spans listed; trim them with ffmpeg-skill cut or re-export from the master",
            "an all-black or mostly black picture is usually a failed render or a missing clip",
        );
        row.measured(round_to(share, 4), json!({"max": 0.10}), "share");
        let longest = frozen
            .iter()
            .map(|(s, e)| e - s)
            .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x))))
            .unwrap_or(0.0);
        let limit = (0.30 * end).max(3.0);
        row.add(
            "frozen",
            grade(longest, limit, 0.95 * end),
            json!(format!("longest {longest:.1}s{}", at(&frozen))),
            &format!("<= {limit:.1}s frozen"),
            "ffmpeg-skill look --at a time in the frozen spans listed: a still title card is fine, a stuck decode is not",
            "a picture that never changes is usually a stuck frame, not the edit",
        );
        row.measured(
            round_to(longest, 3),
            json!({"max": round_to(limit, 3)}),
            "s",
        );
    }
    if has_v {
        let want = format!("spread >= {} (not one flat colour)", g(FLAT_STD));
        match first_frame(path) {
            None => row.add(
                "first frame",
                "WARN",
                json!("could not measure"),
                &want,
                "ffmpeg-skill look the first frame",
                "the first frame did not decode, so whether it is flat is unknown",
            ),
            Some((mean, spread)) => {
                let flat = spread < FLAT_STD;
                row.add(
                    "first frame",
                    if flat { "WARN" } else { "PASS" },
                    json!(format!("luma {mean:.0}, spread {spread:.1}")),
                    &want,
                    if flat {
                        "a fade from black is a choice; where autoplay or the preview shows the first frame, start on a picture (ffmpeg-skill cut --start a few frames in, or move a title card to frame 0)"
                    } else {
                        ""
                    },
                    "a feed shows the first frame before anything plays, and a flat one reads as a broken upload",
                );
                row.measured(round_to(spread, 2), json!({"min": FLAT_STD}), "levels");
            }
        }
        let want = "no single frame unlike both its neighbours";
        match flashes(path) {
            None => row.add(
                "flashes",
                "WARN",
                json!("could not measure"),
                want,
                "ffmpeg-skill look the video: no frame decoded, so nothing was compared",
                "the video did not decode, so whether it has flashes is unknown",
            ),
            Some(f) => {
                let mut value = f.len().to_string();
                if !f.is_empty() {
                    let pts = presentation_times(path, v["start_time"].as_f64().unwrap_or(0.0));
                    let shown: Vec<String> = f
                        .iter()
                        .take(5)
                        .map(|n| frame_time(*n, v, meta, &pts))
                        .collect();
                    value.push_str(&format!(": {}{}", shown.join(", "), more(f.len())));
                }
                row.add(
                    "flashes",
                    if f.is_empty() { "PASS" } else { "WARN" },
                    json!(value),
                    want,
                    if f.is_empty() {
                        ""
                    } else {
                        "ffmpeg-skill look at those times: a stray frame at a cut or join is an edit error (re-cut with ffmpeg-skill cut --accurate, or ffmpeg-skill join again); a camera flash or a strobe in the footage is fine"
                    },
                    "one frame that matches neither neighbour is usually a frame left over at a cut, or a decode glitch",
                );
                row.measured(f.len(), json!({"max": 0}), "frames");
            }
        }
        frame_timing(path, v, origin, row);
    }
    if has_a && end != 0.0 {
        let share = total(&silence) / end;
        row.add(
            "silence",
            grade(share, 0.50, 0.95),
            json!(format!(
                "{:.0}% silent{}",
                share * 100.0,
                at(&silence)
            )),
            &format!("<= 50% below {} dBFS", g(SILENT_DBFS)),
            "ffmpeg-skill silence to cut the gaps, or ffmpeg-skill audio --replace when the track is empty",
            "most of the running time has no audible sound",
        );
        row.measured(round_to(share, 4), json!({"max": 0.50}), "share");
    }
    if has_a {
        let mut value = gaps.len().to_string();
        if !gaps.is_empty() {
            let shown: Vec<String> = gaps
                .iter()
                .take(5)
                .map(|(s, e)| format!("{s:.2}s ({:.0} ms)", (e - s) * 1000.0))
                .collect();
            value.push_str(&format!(": {}{}", shown.join(", "), more(gaps.len())));
        }
        row.add(
            "dropouts",
            if gaps.is_empty() { "PASS" } else { "WARN" },
            json!(value),
            "no digital-silence gap under 1 s with sound on both sides",
            if gaps.is_empty() {
                ""
            } else {
                "listen at those times: a gap at a cut or join is lost audio (re-cut with ffmpeg-skill cut --accurate, or ffmpeg-skill join again); a noise gate makes these on purpose"
            },
            "a short stretch of digital silence in the middle of the sound is usually lost audio at a join or a glitched decode",
        );
        row.measured(gaps.len(), json!({"max": 0}), "gaps");
    }
}
