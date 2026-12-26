//! How fine the proof sees here. What came out is spoilt on purpose, its pictures so and so much too late, and read
//! once more: a proof that says nothing then would have said nothing about the command either.

use super::read::{self, Read, Run, What};
use super::say;
use super::stand::Stands;
use ffskill::runner::{ffmpeg_base, run_quiet};

/// The smallest shift that was noticed, in seconds; None where even the largest that was tried was not.
pub struct Tried {
    pub picture: Option<f64>,
    /// Between the picture and its sound; None too where the two do not belong together.
    pub sound: Option<f64>,
    /// Picture and sound do belong together somewhere.
    pub pair: bool,
}

/// Which second of its source a stretch shows at a moment.
fn at(r: &Run, t: f64) -> f64 {
    r.start + (t - r.from) * r.speed()
}

/// It is tried on so many seconds from the start: how fine the proof sees does not hang on the length.
const ENOUGH: f64 = 20.0;

pub fn tried(file: &str, r: &Read, s: &Stands, dir: &str) -> Option<Tried> {
    let until = r.to.min(r.from + ENOUGH);
    let long = |x: &Run| x.to.min(until) - x.from;
    let runs = r.seen.iter().filter(|x| {
        matches!(x.what, What::Source(i) if s.all[i].still.is_none())
            && long(x) > 0.5
            && x.speed().abs() > 0.05
    });
    let longest = runs.max_by(|a, b| long(a).total_cmp(&long(b)))?;
    let step = (r.to - r.from) / r.pictures.max(1) as f64;
    let middle = longest.from + long(longest) / 2.0;
    let slip = r.slips.iter().find(|x| (x.from..x.to).contains(&middle));
    let least = say::least(r).max(slip.map_or(0.0, |x| x.loose));
    let pair = !r.slips.is_empty();
    let mut out = Tried {
        picture: None,
        sound: None,
        pair,
    };
    let first = (least / step).floor() as usize + 1;
    for drop in [first, 2 * first, 4 * first] {
        let shift = drop as f64 * step;
        if drop + 8 > r.pictures || shift > long(longest) / 3.0 {
            break;
        }
        let spoilt = format!("{dir}/spoilt.nut");
        let mut cmd = ffmpeg_base();
        let late = format!("select='gte(n,{drop})',setpts=PTS-STARTPTS+{}/TB", r.from);
        cmd.extend(
            [
                "-y", "-copyts", "-i", file, "-map", "0:v:0", "-map", "0:a:0?",
            ]
            .map(String::from),
        );
        cmd.extend(["-vf".into(), late]);
        cmd.extend(["-fps_mode", "passthrough", "-c:v", "ffv1", "-c:a", "copy"].map(String::from));
        cmd.extend(["-t".into(), format!("{:.3}", until - r.from.min(0.0))]);
        cmd.push(spoilt.clone());
        if run_quiet(cmd).code != 0 {
            return None;
        }
        let again = read::read(&spoilt, &spoilt, s);
        // by about as much as it was shifted, not by anything
        let near = |by: f64, meant: f64| (by - meant).abs() < 0.35 * meant.abs();
        let middle = middle - shift;
        let now = again
            .seen
            .iter()
            .find(|x| x.what == longest.what && (x.from..x.to).contains(&middle));
        if out.picture.is_none()
            && now
                .is_some_and(|x| near(at(x, middle) - at(longest, middle), shift * longest.speed()))
        {
            out.picture = Some(shift);
        }
        let by = |r: &Read| {
            let here = r.slips.iter().find(|x| (x.from..x.to).contains(&middle));
            here.map(|x| x.by)
        };
        if out.sound.is_none()
            && let (Some(a), Some(b)) = (by(r), by(&again))
            && near(b - a, shift)
        {
            out.sound = Some(shift);
        }
        if out.picture.is_some() && (out.sound.is_some() || !pair) {
            break;
        }
    }
    Some(out)
}

impl Tried {
    /// As somebody would say it: what would have been seen, and what would not.
    pub fn told(&self) -> (Option<String>, Option<String>) {
        let all = [
            ("a picture too early or late", self.picture, true),
            ("sound beside its picture", self.sound, self.pair),
        ];
        let by = |v: f64| format!("by {v:.2} s");
        let (mut yes, mut no) = (vec![], vec![]);
        for (what, least, counts) in all {
            match least {
                Some(v) => yes.push(format!("{what} {}", by(v))),
                None if counts => no.push(what),
                None => {}
            }
        }
        let list = |l: Vec<String>| (!l.is_empty()).then(|| l.join(", "));
        let no: Vec<String> = no.into_iter().map(String::from).collect();
        (list(yes), list(no))
    }
}
