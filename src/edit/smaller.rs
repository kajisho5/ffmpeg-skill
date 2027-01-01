//! `--smaller`: how far the picture can be compressed before it shows. It is the old question of the floor
//! an egg may fall from. Two strengths are tried at the same time on a few moments of the video; what is
//! lost grows evenly with the strength, so the two say where it breaks, and the next two are tried there.
//! Every video gets a strength of its own, after four tries as a rule.

use super::out::{self, Quality};
use super::work::{Shown, Work};
use crate::make::graph::{chosen, dimmed, scaled};
use crate::make::source::by_clock;
use ffskill::analysis::run_analysis;
use ffskill::runner::{ffmpeg_base, limit_for, stream_child};
use ffskill::state::joined;
use senses::loss::Loss;
use std::collections::BTreeMap;

/// As near as this, in decibels, nobody sees a difference between the picture and what it was. Found by
/// looking at faces, rain, houses, water and leaves at twice their size.
const SAME: f64 = 36.0;
/// What is tried first, on x264's scale: a higher number is a smaller file.
const FIRST: [i64; 2] = [24, 31];
/// Nothing is lost at the lower one, and at the higher one there is hardly a picture that holds.
const ENDS: (i64, i64) = (20, 39);
/// Pictures of one moment. Where little moves the encoder spends more on a picture the longer it stays: a
/// shorter moment would look worse than the whole video does.
const LONG: u64 = 24;

pub struct Found {
    pub strength: i64,
    /// Every strength that was tried, and how near the worst moment still was.
    pub tried: BTreeMap<i64, f64>,
}

/// The highest strength at which nothing shows; None where nothing could be measured.
pub fn strength(work: &Work, preset: &str, dir: &str) -> Option<Found> {
    let moments = moments(work);
    let (was, long) = (format!("{dir}/moments.mkv"), LONG as usize);
    if moments.is_empty() || !cut(work, &moments, &was) {
        return None;
    }
    let mut tried = BTreeMap::new();
    let mut round = FIRST.to_vec();
    while !round.is_empty() {
        let near: Vec<Option<f64>> = std::thread::scope(|s| {
            let ask = |q: &i64| {
                let (q, was) = (*q, &was);
                s.spawn(move || near(work, was, long, q, preset, dir))
            };
            let all: Vec<_> = round.iter().map(ask).collect();
            all.into_iter().map(joined).collect()
        });
        for (q, n) in round.iter().zip(near) {
            tried.insert(*q, n?);
        }
        round = next(&tried);
    }
    let strength = held(&tried).unwrap_or(ENDS.0);
    Some(Found { strength, tried })
}

/// Say so where what was made is not smaller than as much of its source is.
pub fn compare(asked: bool, work: &Work) {
    let [part] = &work.parts[..] else { return };
    if !asked || ffskill::state::st().dry_run || part.src.still {
        return;
    }
    let bytes = |p: &str| std::fs::metadata(p).map_or(0.0, |m| m.len() as f64);
    let share = (work.seconds() / part.src.clip.seconds.max(0.01)).min(1.0);
    let (now, was) = (bytes(&work.output), bytes(&part.src.path) * share);
    if now > 0.0 && was > 0.0 && now >= was {
        ffskill::state::note(format!(
            "this is no smaller than the source ({:.0} KB, and that much of the source has {:.0} KB): it is compressed as far already, or by a stronger codec; --codec hevc or a smaller --size takes it further",
            now / 1e3,
            was / 1e3
        ));
    }
}

/// The highest that held before the first that broke.
fn held(tried: &BTreeMap<i64, f64>) -> Option<i64> {
    let good = tried.iter().take_while(|t| *t.1 >= SAME);
    good.last().map(|t| *t.0)
}

/// What to try after that: the two strengths between which it should break, going by those that were
/// tried; nothing when the last that held and the first that broke are next to each other.
fn next(tried: &BTreeMap<i64, f64>) -> Vec<i64> {
    let low = held(tried).unwrap_or(ENDS.0 - 1);
    let high = tried.keys().copied().find(|q| *q > low);
    let high = high.unwrap_or(ENDS.1 + 1);
    if high - low < 2 {
        return vec![];
    }
    // how much a step costs says the widest span; where it stands says the try next to the place
    let (Some(a), Some(b)) = (tried.first_key_value(), tried.last_key_value()) else {
        return vec![];
    };
    let each = ((a.1 - b.1) / (b.0 - a.0).max(1) as f64).max(0.1);
    let near = tried.iter().min_by_key(|t| (2 * *t.0 - low - high).abs());
    let (at, still) = near.unwrap_or(a);
    let last = (*at as f64 + (still - SAME) / each).floor() as i64;
    let last = last.clamp(low + 1, high - 1);
    let beside = if last + 1 < high { last + 1 } else { last - 1 };
    [last, beside].into_iter().filter(|q| *q > low).collect()
}

/// Where to look: the part, and the first picture of its source. Spread evenly over what is made.
fn moments(work: &Work) -> Vec<(usize, u64)> {
    let mut places: Vec<(usize, u64, u64)> = vec![];
    for (i, p) in work.parts.iter().enumerate().filter(|(_, p)| !p.src.still) {
        let whole = p.pieces.iter().filter(|(a, b)| b - a >= LONG);
        places.extend(whole.map(|(a, b)| (i, *a, *b)));
    }
    let all: u64 = places.iter().map(|p| p.2 - p.1).sum();
    let seconds = work.seconds();
    let n = (seconds / 6.0).clamp(1.0, if seconds > 180.0 { 8.0 } else { 4.0 }) as u64;
    let mut out = vec![];
    for k in 0..n {
        let mut at = (2 * k + 1) * all / (2 * n);
        for (i, a, b) in &places {
            if at < b - a {
                out.push((*i, (a + at).min(b - LONG)));
                break;
            }
            at -= b - a;
        }
    }
    out.dedup();
    out
}

/// The moments one after the other as they will be in the frame, without loss.
fn cut(work: &Work, moments: &[(usize, u64)], to: &str) -> bool {
    let (w, h) = (work.frame.width, work.frame.height);
    let clock = work.parts.iter().any(|p| by_clock(&p.src.meta));
    let mut cmd = ffmpeg_base();
    let (mut graph, mut names, mut inputs) = (String::new(), String::new(), 0);
    for (k, (i, from)) in moments.iter().enumerate() {
        let p = &work.parts[*i];
        let head = chosen(
            &p.src,
            &[(*from, from + LONG)],
            clock,
            "",
            &format!("m{k}"),
            |args| {
                cmd.extend(args);
                inputs += 1;
                inputs - 1
            },
        );
        // of what is cut off at the sides or above, nothing has to hold
        let fit = match p.views[0].shown {
            Shown::Window(_) => format!("crop='min(iw,ih*{w}/{h})':'min(ih,iw*{h}/{w})',"),
            _ => String::new(),
        };
        let (shape, light) = (scaled(w, h, &p.src), dimmed(&p.src));
        graph += &format!(
            "{head},{fit}{shape}{light},setsar=1,format=yuv420p,trim=end_frame={LONG},setpts=round(N/(25*TB))[k{k}];"
        );
        names += &format!("[k{k}]");
    }
    graph += &format!(
        "{names}concat=n={}:v=1:a=0,settb=1/25,setpts=N[all]",
        moments.len()
    );
    let plain = "-map [all] -c:v libx264 -qp 0 -preset ultrafast -r 25";
    cmd.extend(["-filter_complex".into(), graph]);
    cmd.extend(plain.split(' ').map(String::from));
    cmd.push(to.into());
    run_analysis(cmd, false, false).code == 0
}

/// How near the worst moment comes to what it was at this strength.
fn near(work: &Work, was: &str, long: usize, q: i64, preset: &str, dir: &str) -> Option<f64> {
    let (w, h) = (work.frame.width as usize, work.frame.height as usize);
    let made = format!("{dir}/strength{q}.{}", out::ext(&work.output));
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), was.into()]);
    cmd.extend(out::picture(&work.output, &Quality::Crf(q), preset));
    cmd.push(made.clone());
    if run_analysis(cmd, false, false).code != 0 {
        return None;
    }
    let mut cmd = ffmpeg_base();
    let same = "settb=1/25,setpts=N";
    let graph = format!("[0:v]{same}[a];[1:v]{same}[b];[a][b]vstack,format=gray[both]");
    let read = [
        "-i",
        was,
        "-i",
        &made,
        "-filter_complex",
        &graph,
        "-map",
        "[both]",
    ];
    cmd.extend(read.map(String::from));
    cmd.extend(["-f", "rawvideo", "-"].map(String::from));
    let limit = limit_for(&cmd);
    let (mut loss, mut moments, mut n) = (Loss::new(w, h), vec![], 0);
    let ran = stream_child(&cmd, 2 * w * h, limit, |both| {
        if n % long == 0 {
            (loss, n) = (Loss::new(w, h), 0);
            moments.push(0.0);
        }
        let (a, b) = both.split_at(w * h);
        if let Some(m) = moments.last_mut() {
            *m += loss.next(a, b) / long as f64;
        }
        n += 1;
        true
    });
    let _ = std::fs::remove_file(&made);
    ran.filter(|r| r.code == 0 && n == long)?;
    moments.into_iter().reduce(f64::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is asked for a video whose picture holds up to `limit` when `each` decibels are lost with every
    /// step, a little more or less of them now and then: the strength, and the rounds.
    fn search(limit: i64, each: f64, uneven: f64) -> (i64, Vec<Vec<i64>>) {
        let loss = |q: i64| {
            let wave = if q % 2 == 0 { uneven } else { -uneven };
            SAME + each * (limit as f64 + 0.5 - q as f64) + wave
        };
        let (mut tried, mut asked) = (BTreeMap::new(), vec![]);
        let mut round = FIRST.to_vec();
        while !round.is_empty() {
            tried.extend(round.iter().map(|q| (*q, loss(*q))));
            asked.push(round);
            round = next(&tried);
        }
        (held(&tried).unwrap_or(ENDS.0), asked)
    }

    #[test]
    fn the_floor_is_found_with_few_tries() {
        for limit in ENDS.0..=ENDS.1 {
            for (each, uneven) in [(0.5, 0.0), (0.55, 0.2), (0.3, 0.1), (0.8, 0.0)] {
                let (found, asked) = search(limit, each, uneven);
                assert_eq!(found, limit, "{each} {asked:?}");
                assert!(asked.concat().len() <= 6, "{limit} {each} {asked:?}");
            }
            assert!(search(limit, 0.5, 0.0).1.len() <= 2);
        }
        assert_eq!(search(28, 0.5, 0.0).1, [vec![24, 31], vec![28, 29]]);
        // what is worse than that is not made worse still
        assert_eq!(search(10, 0.5, 0.0).0, ENDS.0);
        assert_eq!(search(60, 0.5, 0.0).0, ENDS.1);
    }
}
