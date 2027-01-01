//! check --compare and its declarations (--expect-changed, --expect-audio-changed,
//! --expect-removed), ported from ffmpeg-skill's check.py and `_common.probe`: the picture's SSIM and
//! PSNR against a reference, and where the picture (per tile, per frame) and the sound (per 0.1 s)
//! differ from it, graded against what the edit declared. render --compare-project is graded by it.

use crate::analysis::{display_size, run_analysis, square_pixels};
use crate::checkrows::Rows;
use crate::clock::read_time;
use crate::contentcheck::{frame_time, presentation_times};
use crate::decision::{escape_filter_path, truthy, whole_numbers};
use crate::probe::{Role, probe};
use crate::py::{g, py_float, repr};
use crate::round_to;
use crate::runner::{make_temp_dir, remove_temp_dir, require_tool};
use crate::stage::py_text;
use crate::state::{die, parse_py_float};
use serde_json::{Map, Value, json};

const SSIM_WARN: f64 = 0.98;
const AUDIO_WINDOW: f64 = 0.1;
const AUDIO_REL_DB: f64 = -3.0;
const AUDIO_LEVEL_DB: f64 = 2.5;
const AUDIO_GATE_DB: f64 = -70.0;

/// A declared span, and the rectangle of displayed pixels a picture's change is held to.
#[derive(Clone)]
pub struct Declared {
    pub start: f64,
    pub end: f64,
    rect: Option<Vec<i128>>,
}

/// What a check was asked to compare.
#[derive(Default)]
pub struct Asked {
    pub reference: String,
    pub picture: Option<Vec<Declared>>,
    pub sound: Option<Vec<Declared>>,
    pub removed: Vec<(f64, f64)>,
    /// tiles across and down, and the difference (0-255) above which one changed
    pub grid: (usize, usize),
    pub floor: i128,
}

/// parse_expect_changed(values, flag)
fn declarations(values: &[String], flag: &str) -> Vec<Declared> {
    let sound = flag != "--expect-changed";
    if values.iter().any(|v| v.trim().to_lowercase() == "none") {
        if values.len() > 1 {
            die(format!(
                "{flag} none says the {} must not change at all; it cannot be combined with a span",
                if sound { "sound" } else { "picture" }
            ));
        }
        return vec![];
    }
    let mut out = vec![];
    for raw in values {
        let text = raw.trim();
        let (span, rect) = match text.split_once('@') {
            Some((s, r)) => (s, Some(r)),
            None => (text, None),
        };
        let times = span
            .split_once('-')
            .filter(|(a, b)| !a.is_empty() && !b.is_empty())
            .and_then(|(a, b)| Some((read_time(a, None).ok()?, read_time(b, None).ok()?)));
        let Some((start, end)) = times else {
            die(format!(
                "{flag} takes START-END (seconds or H:MM:SS){} or none; got {}",
                if sound { "" } else { ", optionally @X,Y,W,H," },
                repr(raw)
            ))
        };
        if start < 0.0 || end < start {
            die(format!(
                "{flag} {}: a span starts at 0 or later and ends at or after its start",
                repr(raw)
            ));
        }
        let rect = rect.map(|r| {
            if sound {
                die(format!(
                    "{flag} {}: only --expect-changed takes a rectangle; give START-END only",
                    repr(raw)
                ));
            }
            whole_numbers(r, ',', 4, false)
                .filter(|r| r[2] > 0 && r[3] > 0)
                .unwrap_or_else(|| {
                    die(format!(
                        "{flag} {}: the rectangle is X,Y,W,H in displayed pixels, whole numbers, W and H above 0",
                        repr(raw)
                    ))
                })
        });
        out.push(Declared { start, end, rect });
    }
    out
}

const FLOORS: [(i128, i128); 3] = [(32, 24), (64, 32), (96, 48)];

impl Asked {
    /// The options as main() reads them, or its refusal.
    pub fn read(
        reference: Option<String>,
        changed: &[String],
        audio: &[String],
        removed: &[String],
        grid: Option<i128>,
        floor: Option<i128>,
    ) -> Asked {
        let reference = reference.unwrap_or_default();
        let list = |values: &[String], flag: &str, what: &str| {
            if values.is_empty() {
                return None;
            }
            if reference.is_empty() {
                die(format!(
                    "{flag} says where the {what} may differ from a reference, so it needs --compare REFERENCE"
                ));
            }
            Some(declarations(values, flag))
        };
        let picture = list(changed, "--expect-changed", "picture");
        let sound = list(audio, "--expect-audio-changed", "sound");
        let mut spans: Vec<(f64, f64)> = vec![];
        if !removed.is_empty() {
            if picture.is_none() && sound.is_none() {
                die(
                    "--expect-removed says what the edit cut out of the reference, so it needs --expect-changed or --expect-audio-changed",
                );
            }
            if removed.iter().any(|v| v.trim().to_lowercase() == "none") {
                die("--expect-removed takes START-END; leave it out when nothing was cut");
            }
            spans = declarations(removed, "--expect-removed")
                .iter()
                .map(|d| (d.start, d.end))
                .collect();
            spans.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
            for w in spans.windows(2) {
                if w[1].0 < w[0].1 {
                    die(format!(
                        "--expect-removed {}-{} and {}-{} overlap; give the cut once",
                        g(w[0].0),
                        g(w[0].1),
                        g(w[1].0),
                        g(w[1].1)
                    ));
                }
            }
            if spans.iter().any(|(s, e)| e <= s) {
                die("--expect-removed: a removed span ends after its start");
            }
        }
        if picture.is_none() && (grid.is_some() || floor.is_some()) {
            die(
                "--change-grid and --change-floor set how --expect-changed measures, so they need --expect-changed",
            );
        }
        let across = grid.unwrap_or(32);
        let Some((_, own_floor)) = FLOORS.iter().find(|f| f.0 == across) else {
            die(format!(
                "--change-grid {across}: the grid is 32, 64, 96 tiles across"
            ))
        };
        let floor = floor.unwrap_or(*own_floor);
        if !(1..=254).contains(&floor) {
            die(format!(
                "--change-floor {floor} is outside 1..254 (a difference of 0-255 per channel)"
            ));
        }
        Asked {
            reference,
            picture,
            sound,
            removed: spans,
            grid: (across as usize, across as usize * 9 / 16),
            floor,
        }
    }

    fn removed_doc(&self) -> Value {
        json!(
            self.removed
                .iter()
                .map(|(s, e)| json!({"start": s, "end": e}))
                .collect::<Vec<_>>()
        )
    }
}

fn plural(n: usize) -> &'static str {
    if n != 1 { "s" } else { "" }
}

struct Similar {
    ssim: f64,
    worst: f64,
    worst_frame: usize,
    frames: usize,
    psnr: Option<String>,
}

/// The digits and points after `key` in `line`.
fn figure(line: &str, key: &str) -> Option<f64> {
    let i = line.rfind(key)? + key.len();
    let rest = &line[i..];
    let n = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(rest.len());
    rest[..n].parse().ok()
}

/// compare_pictures(): SSIM (mean and the worst frame) and PSNR of the two pictures, in one pass.
/// `squares`: each file's square_pixels() filter; the caller checks display_size() first.
fn compare_pictures(path: &str, reference: &str, squares: (&str, &str)) -> Option<Similar> {
    let lead = |s: &str| {
        if s.is_empty() {
            String::new()
        } else {
            format!("{s},")
        }
    };
    let tmp = make_temp_dir("ffskill_compare_");
    let stats = crate::os::path_join(&tmp, "ssim.log");
    let graph = format!(
        "[0:V:0]{}settb=1/1000,setpts=N,format=yuv444p,split[a0][a1];[1:V:0]{}settb=1/1000,setpts=N,format=yuv444p,split[b0][b1];[a0][b0]ssim=shortest=1:stats_file={};[a1][b1]psnr=shortest=1",
        lead(squares.0),
        lead(squares.1),
        escape_filter_path(&stats)
    );
    let mut cmd = vec![require_tool("ffmpeg")];
    cmd.extend(
        [
            "-hide_banner",
            "-nostdin",
            "-i",
            path,
            "-i",
            reference,
            "-filter_complex",
            &graph,
            "-f",
            "null",
            "-",
        ]
        .map(String::from),
    );
    let o = run_analysis(cmd, false, true);
    let log = std::fs::read_to_string(&stats).unwrap_or_default();
    remove_temp_dir(&tmp);
    if !o.ok() {
        return None;
    }
    // SSIM Y:0.99 (22.1) ... All:0.99 (21.3) / PSNR y:40.1 ... average:41.0 min:...
    let line = |key: &str, what: &str| {
        o.stderr
            .lines()
            .find(|l| l.contains(key) && l.contains(what))
    };
    let ssim = figure(line("SSIM ", "All:")?, "All:")?;
    let psnr = line("PSNR ", "average:").and_then(|l| {
        l[l.rfind("average:")? + 8..]
            .split_whitespace()
            .next()
            .map(str::to_string)
    });
    let frames: Vec<(usize, f64)> = log
        .lines()
        .filter_map(|l| Some((figure(l, "n:")? as usize, figure(l, "All:")?)))
        .collect();
    let mut worst = *frames.first()?;
    for f in &frames {
        if f.1 < worst.1 {
            worst = *f;
        }
    }
    Some(Similar {
        ssim,
        worst: worst.1,
        worst_frame: worst.0.saturating_sub(1),
        frames: frames.len(),
        psnr,
    })
}

/// The --compare row (similarity).
pub fn similarity(
    path: &str,
    reference: &str,
    meta: &Value,
    notes: &mut Vec<String>,
    row: &mut Rows,
) {
    let v = &meta["video"];
    let rv = &probe(reference, Role::Input)["video"];
    if !truthy(v) || !truthy(rv) {
        return row.add(
            "similarity",
            "WARN",
            json!("not compared"),
            "two pictures",
            "--compare needs a video stream in both files",
            "one of the files has no picture",
        );
    }
    let (a, b) = (display_size(v), display_size(rv));
    if a != b {
        return row.add(
            "similarity",
            "WARN",
            json!(format!(
                "not compared: {}x{} vs {}x{} (as displayed)",
                a.0, a.1, b.0, b.1
            )),
            "the same frame size",
            "compare against a reference at the delivery size (ffmpeg-skill fit or ffmpeg-skill export it first)",
            "SSIM and PSNR compare pixels, so the two frames must be the same size",
        );
    }
    let want = format!("mean SSIM >= {}", g(SSIM_WARN));
    let Some(s) = compare_pictures(path, reference, (&square_pixels(v), &square_pixels(rv))) else {
        return row.add(
            "similarity",
            "WARN",
            json!("could not measure"),
            &want,
            "ffmpeg-skill look --compare at a few times",
            "the comparison pass failed",
        );
    };
    let start = |v: &Value| v["start_time"].as_f64().unwrap_or(0.0);
    let pts = presentation_times(path, start(v));
    let at = frame_time(s.worst_frame, v, meta, &pts);
    let seek = if at.starts_with("frame") {
        "0"
    } else {
        at.trim_start_matches('~').trim_end_matches('s')
    };
    let psnr = match &s.psnr {
        None => "?".into(),
        Some(p) if p == "inf" => "identical".into(),
        Some(p) => format!("{:.1} dB", p.parse::<f64>().unwrap_or(f64::NAN)),
    };
    let low = s.ssim < SSIM_WARN;
    row.add(
        "similarity",
        if low { "WARN" } else { "PASS" },
        json!(format!(
            "SSIM {:.4} (worst {:.4} at {at}), PSNR {psnr}, {} frames",
            s.ssim, s.worst, s.frames
        )),
        &want,
        &if low {
            format!("ffmpeg-skill look --compare {reference} --at {seek}")
        } else {
            String::new()
        },
        "the picture differs visibly from the reference somewhere",
    );
    row.measured(s.ssim, json!({"min": SSIM_WARN}), "SSIM");
    let nout = count(v, pts.len());
    let nref = count(rv, 0).or_else(|| count(rv, presentation_times(reference, start(rv)).len()));
    if let (Some(nout), Some(nref)) = (nout, nref)
        && nout != nref
    {
        notes.push(format!(
            "--compare: {nout} frames against the reference's {nref}; frames were paired in order, so an added or dropped frame shifts every later pair, and only the first {} were compared",
            nout.min(nref)
        ));
    }
}

/// A stream's frame count: the one it states, else its packets'.
fn count(v: &Value, packets: usize) -> Option<i64> {
    v["nb_frames"]
        .as_i64()
        .filter(|n| *n != 0)
        .or((packets > 0).then_some(packets as i64))
}

type Mask = Vec<u64>;

fn bit(mask: &Mask, t: usize) -> bool {
    mask[t / 64] >> (t % 64) & 1 == 1
}

struct Tiles {
    frames: usize,
    /// (frame, the tiles above the floor, its largest tile)
    changed: Vec<(usize, Mask, u8)>,
    quiet: u8,
}

/// change_tiles(): which tiles of which frames differ from the reference, frame by frame.
fn change_tiles(
    path: &str,
    ask: &Asked,
    squares: [String; 2],
    removed: &[(f64, f64)],
) -> Option<Tiles> {
    let (gw, gh) = ask.grid;
    let [sq_a, sq_b] = squares.map(|s| if s.is_empty() { s } else { format!("{s},") });
    let drop: Vec<String> = removed
        .iter()
        .map(|(s, e)| format!("gte(t\\,{})*lt(t\\,{})", py_float(*s), py_float(*e)))
        .collect();
    let sq_b = if drop.is_empty() {
        sq_b
    } else {
        format!("select=not({}),{sq_b}", drop.join("+"))
    };
    let graph = format!(
        "[0:V:0]{sq_a}settb=1/1000,setpts=N,format=gbrp[a];[1:V:0]{sq_b}settb=1/1000,setpts=N,format=gbrp[b];[a][b]blend=all_mode=difference:shortest=1,scale={gw}:{gh}:flags=area[o]"
    );
    let mut cmd = vec![require_tool("ffmpeg")];
    cmd.extend(
        [
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-i",
            path,
            "-i",
            &ask.reference,
            "-filter_complex",
            &graph,
            "-map",
            "[o]",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ]
        .map(String::from),
    );
    let o = run_analysis(cmd, false, false);
    let size = gw * gh * 3;
    if !o.ok() || o.raw.is_empty() || !o.raw.len().is_multiple_of(size) {
        return None;
    }
    let floor = ask.floor as u8;
    let mut t = Tiles {
        frames: 0,
        changed: vec![],
        quiet: 0,
    };
    for frame in o.raw.chunks(size) {
        let mut mask: Mask = vec![0; (gw * gh).div_ceil(64)];
        let mut top = 0;
        for (i, px) in frame.chunks(3).enumerate() {
            let value = px[0].max(px[1]).max(px[2]);
            top = top.max(value);
            if value > floor {
                mask[i / 64] |= 1 << (i % 64);
            } else {
                t.quiet = t.quiet.max(value);
            }
        }
        if top > floor {
            t.changed.push((t.frames, mask, top));
        }
        t.frames += 1;
    }
    Some(t)
}

/// Sorted indexes -> (first, last) of each consecutive run, as positions in the list.
fn runs(list: &[usize]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = vec![];
    for (i, n) in list.iter().enumerate() {
        match out.last_mut() {
            Some(r) if list[r.1] + 1 == *n => r.1 = i,
            _ => out.push((i, i)),
        }
    }
    out
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn span_text(d: &Value) -> String {
    format!("{:.2}-{:.2}", num(&d["start"]), num(&d["end"]))
}

/// A row that says why nothing could be compared: a FAIL, never a WARN or a PASS.
fn not_compared(row: &mut Rows, name: &str, why: &str, want: &str, fix: &str) {
    let what = if name == "change_scope" {
        "picture"
    } else {
        "sound"
    };
    row.add(
        name,
        "FAIL",
        json!(format!("not compared: {why}")),
        want,
        fix,
        &format!("nothing was measured, so this does not say the rest of the {what} is unchanged"),
    );
}

const STEP: &str = "write the file again from the reference, or say with --expect-changed and --expect-audio-changed that all of it was meant to change";

/// Where a track of the reference begins once what was removed before it is gone.
fn closed_up((own, other): (f64, f64), ask: &Asked) -> (f64, f64) {
    let before = |(s, e): &(f64, f64)| (e.min(other) - s.min(other)).max(0.0);
    (own, other - ask.removed.iter().map(before).sum::<f64>())
}

/// Why a track cannot be compared from its first sample or picture on: it starts at another time than the
/// reference's does, and all of it is out of step with the other track.
fn moved(
    what: &str,
    (own, other): (f64, f64),
    length: f64,
    declared: &[Declared],
) -> Option<String> {
    let mut whole: Vec<(f64, f64)> = declared
        .iter()
        .filter(|d| d.rect.is_none())
        .map(|d| (d.start, d.end))
        .collect();
    whole.sort_by(|a, b| a.0.total_cmp(&b.0));
    // how far they reach without a gap, from where the earlier of the two begins
    let begin = own.min(other);
    let reach = whole.iter().fold(begin, |to, (start, end)| {
        let late = if to > begin { 1e-6 } else { AUDIO_WINDOW };
        if *start <= to + late {
            to.max(*end)
        } else {
            to
        }
    });
    let all = reach > begin && reach >= begin + length - AUDIO_WINDOW;
    ((own - other).abs() > AUDIO_WINDOW && !all).then(|| {
        format!("the {what} starts {own:.2} s into this file and {other:.2} s into the reference")
    })
}

const DECLARE: &str =
    "declare the removed spans with --expect-removed START-END (the reference's time)";
const MISMATCH: &str = "the removed spans do not match the cut: give them in the reference's time, as the edit was asked";

/// The --expect-changed row (change_scope), and its document.
pub fn picture_scope(
    path: &str,
    ask: &Asked,
    meta: &Value,
    notes: &mut Vec<String>,
    row: &mut Rows,
) -> Option<Value> {
    const NAME: &str = "change_scope";
    let declared = ask.picture.as_ref()?;
    let want = if declared.is_empty() {
        "no change in the picture"
    } else {
        "a change only where declared"
    };
    let look = format!("ffmpeg-skill look --compare {} --at ", ask.reference);
    let reference = probe(&ask.reference, Role::Input);
    let (v, rv) = (&meta["video"], &reference["video"]);
    let mut stop = |why: String, fix: &str| -> Option<Value> {
        not_compared(row, NAME, &why, want, fix);
        None
    };
    if !truthy(v) || !truthy(rv) {
        return stop(
            "one of the files has no picture".into(),
            "--expect-changed needs a video stream in both files",
        );
    }
    let (size, other) = (display_size(v), display_size(rv));
    if size != other {
        return stop(
            format!(
                "{}x{} against {}x{} (as displayed)",
                size.0, size.1, other.0, other.1
            ),
            "compare two renders of the same frame size",
        );
    }
    let (gw, gh) = ask.grid;
    let (tw, th) = (size.0 as f64 / gw as f64, size.1 as f64 / gh as f64);
    if gw != 32 && tw.min(th) < 30.0 {
        die(format!(
            "--change-grid {gw}: the {}x{} picture in {gw}x{gh} tiles is {:.0} px a tile, and the floors hold from 30 px: use a coarser grid",
            size.0,
            size.1,
            tw.min(th)
        ));
    }
    for r in declared.iter().filter_map(|d| d.rect.as_ref()) {
        if r[0] + r[2] > size.0 as i128 || r[1] + r[3] > size.1 as i128 {
            let r: Vec<String> = r.iter().map(i128::to_string).collect();
            die(format!(
                "--expect-changed: the rectangle {} does not fit inside the {}x{} picture",
                r.join(","),
                size.0,
                size.1
            ));
        }
    }
    let start = |v: &Value| num(&v["start_time"]);
    let pts = presentation_times(path, start(v));
    let ref_pts = presentation_times(&ask.reference, start(rv));
    let counts = (count(v, pts.len()), count(rv, ref_pts.len()));
    let (Some(nout), Some(mut nref)) = counts else {
        return stop(
            "a frame count could not be read".into(),
            "remux the file that has no readable frame count (ffmpeg-skill export --preset copy)",
        );
    };
    let cut = !ask.removed.is_empty();
    let origin = start(&reference);
    let late = |s: &Value, m: &Value| (start(s) - start(m)).max(0.0);
    let begins = closed_up((late(v, meta), late(rv, &reference)), ask);
    // the file's length counts from its own beginning, and not from where the pictures begin
    let own = num(&meta["duration"]) - begins.0.min(begins.1);
    if let Some(why) = moved("picture", begins, own, declared) {
        return stop(why, STEP);
    }
    if cut {
        if ref_pts.is_empty() {
            return stop(
                "the reference's frame times could not be read".into(),
                "remux the reference (ffmpeg-skill export --preset copy) and check it again",
            );
        }
        let gone = |t: f64| ask.removed.iter().any(|(s, e)| *s <= t && t < *e);
        nref = ref_pts.iter().filter(|t| !gone(**t - origin)).count() as i64;
    }
    if nout != nref {
        return stop(
            format!(
                "{nout} frames against the reference's {nref}{}",
                if cut {
                    " left after --expect-removed"
                } else {
                    ""
                }
            ),
            if cut { MISMATCH } else { DECLARE },
        );
    }
    let spans: Vec<(f64, f64)> = ask
        .removed
        .iter()
        .map(|(s, e)| (s + origin, e + origin))
        .collect();
    let Some(tiles) = change_tiles(path, ask, [square_pixels(v), square_pixels(rv)], &spans) else {
        return stop("the comparison pass failed".into(), &format!("{look}0"));
    };
    let n = tiles.frames;
    if pts.len() < n {
        return stop(
            "the frame times could not be read".into(),
            "remux the file (ffmpeg-skill export --preset copy) and check it again",
        );
    }
    let zero = start(meta);
    let mut times: Vec<f64> = pts[..n].iter().map(|t| (t - zero).max(0.0)).collect();
    let fps = num(&v["fps"]);
    let step = if n > 1 {
        times[n - 1] - times[n - 2]
    } else if fps != 0.0 {
        1.0 / fps
    } else {
        0.0
    };
    times.push(times[n - 1] + step);

    // change_scope(): the measured tiles against the declaration
    let allowed = |d: &Declared, t: usize| {
        let Some(r) = &d.rect else { return true };
        let (c, y) = ((t % gw) as f64, (t / gw) as f64);
        let r: Vec<f64> = r.iter().map(|x| *x as f64).collect();
        c * tw < r[0] + r[2]
            && (c + 1.0) * tw > r[0]
            && y * th < r[1] + r[3]
            && (y + 1.0) * th > r[1]
    };
    let describe = |frames: &[(usize, Mask, u8)]| -> Vec<Value> {
        let index: Vec<usize> = frames.iter().map(|f| f.0).collect();
        runs(&index)
            .into_iter()
            .map(|(a, b)| {
                let hit: Vec<usize> = (0..gw * gh)
                    .filter(|t| frames[a..=b].iter().any(|f| bit(&f.1, *t)))
                    .collect();
                let cols = hit.iter().map(|t| t % gw);
                let rows = hit.iter().map(|t| t / gw);
                let (c0, c1) = (cols.clone().min().unwrap(), cols.max().unwrap());
                let (r0, r1) = (rows.clone().min().unwrap(), rows.max().unwrap());
                let (x0, y0) = ((c0 as f64 * tw) as i64, (r0 as f64 * th) as i64);
                let x1 = ((c1 + 1) as f64 * tw).round_ties_even() as i64;
                let y1 = ((r1 + 1) as f64 * th).round_ties_even() as i64;
                json!({"start": round_to(times[index[a]], 3), "end": round_to(times[index[b] + 1], 3),
                    "frames": index[b] - index[a] + 1, "rect": [x0, y0, x1 - x0, y1 - y0],
                    "peak": frames[a..=b].iter().map(|f| f.2).max()})
            })
            .collect()
    };
    let mut seen = vec![false; declared.len()];
    let mut outside: Vec<(usize, Mask, u8)> = vec![];
    for (f, mask, peak) in &tiles.changed {
        let mut left = mask.clone();
        for (k, d) in declared.iter().enumerate() {
            if times[*f] <= d.end && times[f + 1] > d.start {
                for t in (0..gw * gh).filter(|t| bit(mask, *t) && allowed(d, *t)) {
                    seen[k] = true;
                    left[t / 64] &= !(1 << (t % 64));
                }
            }
        }
        if left.iter().any(|w| *w != 0) {
            outside.push((*f, left, *peak));
        }
    }
    let said = |d: &Declared| {
        let rect = d
            .rect
            .as_ref()
            .map(|r| r.iter().map(|x| *x as i64).collect::<Vec<_>>());
        json!({"start": d.start, "end": d.end, "rect": rect})
    };
    let unchanged: Vec<Value> = declared
        .iter()
        .zip(&seen)
        .filter(|(_, s)| !**s)
        .map(|(d, _)| said(d))
        .collect();
    let (observed, undeclared) = (describe(&tiles.changed), describe(&outside));
    let mut doc = json!({"declared": declared.iter().map(said).collect::<Vec<_>>(),
        "observed": observed, "undeclared": undeclared, "declared_unchanged": unchanged,
        "floor": ask.floor as i64, "tile": [gw, gh], "frames": n, "quiet_peak": tiles.quiet});
    if cut {
        doc["removed"] = ask.removed_doc();
    }

    let idle: Vec<String> = unchanged
        .iter()
        .map(|d| format!("declared {} but nothing changed there", span_text(d)))
        .collect();
    let idle = idle.join("; ");
    let stored = |x: &Value| format!("{}x{}", py_text(&x["width"]), py_text(&x["height"]));
    let mut differ: Vec<String> = ["codec", "pix_fmt", "fps"]
        .iter()
        .filter(|k| v[**k] != rv[**k])
        .map(|k| format!("{k} {} against {}", py_text(&v[*k]), py_text(&rv[*k])))
        .collect();
    if stored(v) != stored(rv) {
        differ.push(format!("stored size {} against {}", stored(v), stored(rv)));
    }
    let differ = differ.join(", ");
    if !differ.is_empty() {
        notes.push(format!("--expect-changed: the two files are not encoded alike ({differ}), so part of what was measured is the encoder's difference, not the edit"));
    }
    let floor = format!(
        "floor {} on {gw}x{gh} tiles, largest unchanged tile {}",
        ask.floor, tiles.quiet
    );
    if let Some(first) = undeclared.first() {
        let r: Vec<i64> = first["rect"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_i64().unwrap())
            .collect();
        let frames = first["frames"].as_u64().unwrap_or(0) as usize;
        let place = format!(
            "{} ({frames} frame{}, around x {}-{}, y {}-{})",
            span_text(first),
            plural(frames),
            r[0],
            r[0] + r[2],
            r[1],
            r[1] + r[3]
        );
        row.add(
            NAME,
            "FAIL",
            json!(outside_text(&place, undeclared.len() - 1, &idle, &floor)),
            want,
            &format!("{look}{}", g(num(&first["start"]))),
            "the picture changed where the edit was not meant to reach",
        );
        row.measured(undeclared.len(), json!({"max": 0}), "spans");
    } else {
        inside_row(
            row,
            NAME,
            &observed,
            declared.len(),
            &idle,
            &differ,
            want,
            &floor,
            ("no tile above the floor in any frame", "frames", n),
        );
    }
    Some(doc)
}

/// The FAIL's text: the first undeclared change, how many more, and what was declared for nothing.
fn outside_text(place: &str, more: usize, idle: &str, floor: &str) -> String {
    format!(
        "changed {place}{}: not declared{} ({floor})",
        if more > 0 {
            format!(" and {more} more span{}", plural(more))
        } else {
            String::new()
        },
        if idle.is_empty() {
            String::new()
        } else {
            format!("; {idle}")
        }
    )
}

/// The row of a change that stayed inside what was declared.
#[allow(clippy::too_many_arguments)]
fn inside_row(
    row: &mut Rows,
    name: &str,
    observed: &[Value],
    declared: usize,
    idle: &str,
    differ: &str,
    want: &str,
    floor: &str,
    (nothing, unit, n): (&str, &str, usize),
) {
    if !idle.is_empty() {
        return row.add(
            name,
            "WARN",
            json!(format!("{idle} ({floor})")),
            want,
            &format!(
                "{} that span: the edit probably did not apply",
                if name == "change_scope" {
                    "look at"
                } else {
                    "listen to"
                }
            ),
            "a declared change was not found",
        );
    }
    let seen: Vec<String> = observed.iter().map(span_text).collect();
    let value = if declared > 0 {
        format!(
            "changed {} inside the declared span{}; nothing else above the floor",
            if seen.is_empty() {
                "nothing".into()
            } else {
                seen.join(", ")
            },
            plural(declared)
        )
    } else {
        nothing.to_string()
    };
    row.add(
        name,
        if differ.is_empty() { "PASS" } else { "WARN" },
        json!(format!("{value} ({floor}, {n} {unit})")),
        want,
        if differ.is_empty() {
            ""
        } else {
            "compare two renders made with the same encoder settings"
        },
        &format!("the two files are not encoded alike: {differ}"),
    );
    row.measured(0, json!({"max": 0}), "spans");
}

struct Windows {
    count: usize,
    changed: Vec<usize>,
    peaks: Vec<Option<f64>>,
    quiet: Option<f64>,
}

/// audio_change_windows(): which 0.1 s windows of the sound differ from the reference's.
fn audio_windows(
    path: &str,
    reference: &str,
    seconds: f64,
    removed: &[(f64, f64)],
) -> Option<Windows> {
    let count = (seconds / AUDIO_WINDOW + 0.05) as usize;
    if count < 1 {
        return None;
    }
    let pre = "aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo";
    let mut other = format!("[1:a:0]{pre}[b];");
    if !removed.is_empty() {
        let mut kept: Vec<(f64, Option<f64>)> = vec![];
        let mut from = 0.0;
        for (s, e) in removed {
            if *s > from {
                kept.push((from, Some(*s)));
            }
            from = *e;
        }
        kept.push((from, None));
        let n = kept.len();
        let pads = |c: &str| (0..n).map(|i| format!("[{c}{i}]")).collect::<String>();
        other = format!("[1:a:0]{pre},asetpts=PTS-STARTPTS,asplit={n}{};", pads("r"));
        for (i, (s, e)) in kept.iter().enumerate() {
            let end = e.map_or(String::new(), |e| format!(":end={}", py_float(e)));
            other.push_str(&format!(
                "[r{i}]atrim=start={}{end},asetpts=PTS-STARTPTS[k{i}];",
                py_float(*s)
            ));
        }
        other.push_str(&format!("{}concat=n={n}:v=0:a=1[b];", pads("k")));
    }
    let graph = format!(
        "[0:a:0]{pre}[a];{other}[a][b]amerge=inputs=2,pan=6c|c0=c0-c2|c1=c1-c3|c2=c0|c3=c1|c4=c2|c5=c3,atrim=end_sample={},asetnsamples=n=4800,astats=metadata=1:reset=1:measure_perchannel=RMS_level:measure_overall=none,ametadata=mode=print:file=-",
        count * 4800
    );
    let mut cmd = vec![require_tool("ffmpeg")];
    cmd.extend(
        [
            "-hide_banner",
            "-nostdin",
            "-loglevel",
            "error",
            "-i",
            path,
            "-i",
            reference,
            "-filter_complex",
            &graph,
            "-f",
            "null",
            "-",
        ]
        .map(String::from),
    );
    let o = run_analysis(cmd, false, false);
    let levels: Vec<f64> = o
        .stdout
        .lines()
        .filter(|l| l.starts_with("lavfi.astats."))
        .filter_map(|l| parse_py_float(l.rsplit('=').next()?))
        .collect();
    if !o.ok() || levels.len() != 6 * count {
        return None;
    }
    let mut w = Windows {
        count,
        changed: vec![],
        peaks: vec![],
        quiet: None,
    };
    for (n, l) in levels.chunks(6).enumerate() {
        let mut rel: Option<f64> = None;
        let mut apart = false;
        for ch in 0..2 {
            let (d, x, y) = (l[ch], l[2 + ch], l[4 + ch]);
            if d > AUDIO_GATE_DB {
                let r = d - x.max(y);
                rel = Some(rel.map_or(r, |m| m.max(r)));
            }
            apart |= x.max(y) > -60.0 && (x - y).abs() > AUDIO_LEVEL_DB;
        }
        if rel.is_some_and(|r| r > AUDIO_REL_DB) || apart {
            w.changed.push(n);
            w.peaks.push(rel.map(|r| round_to(r, 1)));
        } else if let Some(r) = rel
            && w.quiet.is_none_or(|q| r > q)
        {
            w.quiet = Some(r);
        }
    }
    w.quiet = w.quiet.map(|q| round_to(q, 1));
    Some(w)
}

/// The --expect-audio-changed row (audio_change_scope), and its document.
pub fn sound_scope(
    path: &str,
    ask: &Asked,
    meta: &Value,
    notes: &mut Vec<String>,
    row: &mut Rows,
) -> Option<Value> {
    const NAME: &str = "audio_change_scope";
    let declared = ask.sound.as_ref()?;
    let want = if declared.is_empty() {
        "no change in the sound"
    } else {
        "a change only where declared"
    };
    let ref_meta = probe(&ask.reference, Role::Input);
    let (a, ra) = (&meta["audio"], &ref_meta["audio"]);
    if !truthy(a) || !truthy(ra) {
        not_compared(
            row,
            NAME,
            "one of the files has no sound",
            want,
            "--expect-audio-changed needs an audio track in both files",
        );
        return None;
    }
    // Matroska stores no length per track: the container's then stands for it
    let length = |s: &Value, m: &Value| {
        if truthy(&s["duration"]) {
            s["duration"].as_f64()
        } else {
            m["duration"].as_f64()
        }
    };
    let (own, whole) = (length(a, meta), length(ra, &ref_meta));
    let cut = !ask.removed.is_empty();
    let left = whole.map(|d| {
        d - ask
            .removed
            .iter()
            .filter(|(s, _)| *s < d)
            .map(|(s, e)| e.min(d) - s)
            .sum::<f64>()
    });
    let compared = own
        .zip(left)
        .filter(|(own, left)| (own - left).abs() <= AUDIO_WINDOW);
    let Some((own, left)) = compared else {
        let shown = |x: Option<f64>| x.map_or("None".into(), py_float);
        let after = match left.filter(|_| cut) {
            Some(l) => format!(" ({l:.3} s left after --expect-removed)"),
            None => String::new(),
        };
        not_compared(
            row,
            NAME,
            &format!(
                "{} s against the reference's {} s{after}",
                shown(own),
                shown(whole)
            ),
            want,
            if cut { MISMATCH } else { DECLARE },
        );
        return None;
    };
    let lead_of = |s: &Value, m: &Value| (num(&s["start_time"]) - num(&m["start_time"])).max(0.0);
    let ref_lead = lead_of(ra, &ref_meta);
    if let Some(why) = moved(
        "sound",
        closed_up((lead_of(a, meta), ref_lead), ask),
        own,
        declared,
    ) {
        not_compared(row, NAME, &why, want, STEP);
        return None;
    }
    let removed: Vec<(f64, f64)> = ask
        .removed
        .iter()
        .map(|(s, e)| ((s - ref_lead).max(0.0), (e - ref_lead).max(0.0)))
        .collect();
    let Some(w) = audio_windows(path, &ask.reference, own.min(left), &removed) else {
        not_compared(
            row,
            NAME,
            "the comparison pass failed",
            want,
            &format!("check that both files decode: ffmpeg-skill probe {path}"),
        );
        return None;
    };
    let lead = lead_of(a, meta);
    let at = |n: usize| round_to(lead + n as f64 * AUDIO_WINDOW, 3);
    let inside = |n: usize, d: &Declared| at(n) <= d.end && at(n + 1) > d.start;
    let describe = |list: &[usize]| -> Vec<Value> {
        runs(list)
            .into_iter()
            .map(|(f, l)| {
                let (f, l) = (list[f], list[l]);
                let peak = w
                    .changed
                    .iter()
                    .zip(&w.peaks)
                    .filter(|(n, _)| (f..=l).contains(*n))
                    .filter_map(|(_, p)| *p)
                    .fold(None, |m: Option<f64>, x| Some(m.map_or(x, |m| m.max(x))));
                json!({"start": at(f), "end": at(l + 1), "windows": l - f + 1, "peak": peak})
            })
            .collect()
    };
    let outside: Vec<usize> = w
        .changed
        .iter()
        .copied()
        .filter(|n| !declared.iter().any(|d| inside(*n, d)))
        .collect();
    let said = |d: &Declared| json!({"start": d.start, "end": d.end});
    let quiet: Vec<Value> = declared
        .iter()
        .filter(|d| !w.changed.iter().any(|n| inside(*n, d)))
        .map(said)
        .collect();
    let (observed, undeclared) = (describe(&w.changed), describe(&outside));
    let mut doc = Map::new();
    doc.insert(
        "declared".into(),
        json!(declared.iter().map(said).collect::<Vec<_>>()),
    );
    doc.insert("observed".into(), json!(observed));
    doc.insert("undeclared".into(), json!(undeclared));
    doc.insert("declared_unchanged".into(), json!(quiet));
    if cut {
        doc.insert("removed".into(), ask.removed_doc());
    }
    doc.insert("window".into(), json!(AUDIO_WINDOW));
    doc.insert(
        "floor".into(),
        json!({"relative_db": AUDIO_REL_DB, "level_db": AUDIO_LEVEL_DB}),
    );
    doc.insert("windows".into(), json!(w.count));
    doc.insert("quiet_peak".into(), json!(w.quiet));

    let idle: Vec<String> = quiet
        .iter()
        .map(|d| format!("declared {} but nothing changed there", span_text(d)))
        .collect();
    let idle = idle.join("; ");
    let differ: Vec<String> = [
        ("codec", "codec"),
        ("sample rate", "sample_rate"),
        ("channels", "channels"),
    ]
    .iter()
    .filter(|(_, k)| a[*k] != ra[*k])
    .map(|(n, k)| format!("{n} {} against {}", py_text(&a[*k]), py_text(&ra[*k])))
    .collect();
    let differ = differ.join(", ");
    if !differ.is_empty() {
        notes.push(format!("--expect-audio-changed: the two files are not encoded alike ({differ}), so part of what was measured is the encoder's difference, not the edit"));
    }
    let quiet = w.quiet.map_or("no unchanged window".into(), |q| {
        format!("largest unchanged window {} dB", py_float(q))
    });
    let floor = format!(
        "floor {} dB against the signal and {} dB of level, {quiet}",
        g(AUDIO_REL_DB),
        g(AUDIO_LEVEL_DB),
    );
    if let Some(first) = undeclared.first() {
        let n = first["windows"].as_u64().unwrap_or(0) as usize;
        let place = format!(
            "{} ({n} window{} of {} s)",
            span_text(first),
            plural(n),
            g(AUDIO_WINDOW)
        );
        row.add(
            NAME,
            "FAIL",
            json!(outside_text(&place, undeclared.len() - 1, &idle, &floor)),
            want,
            &format!(
                "listen to {path} and {} from {} s",
                ask.reference,
                g(num(&first["start"]))
            ),
            "the sound changed where the edit was not meant to reach",
        );
        row.measured(undeclared.len(), json!({"max": 0}), "spans");
    } else {
        inside_row(
            row,
            NAME,
            &observed,
            declared.len(),
            &idle,
            &differ,
            want,
            &floor,
            ("no window above the floor", "windows", w.count),
        );
    }
    Some(Value::Object(doc))
}
