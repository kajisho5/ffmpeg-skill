//! `--behind`: somebody filmed before a green or blue screen, put in front of something else. The colour is read
//! from the edges of the picture, and how close to it a pixel has to be from how evenly they are lit; what has
//! no colour of its own, a white shirt or grey hair, always stays.

use super::work::{Part, Work};
use crate::make::graph::{chosen, dimmed, scaled};
use crate::make::source::{Source, by_clock};
use ffskill::runner::stream_child;
use ffskill::runner::{ffmpeg_base, limit_for};
use ffskill::state::{die_hint, note};

/// A colour that is taken out: as it is written in the video, and how far from it nothing is left (`near`) and
/// from where on all of it stays (`near` + `soft`), on chromakey's scale.
#[derive(Debug, PartialEq)]
pub struct Key {
    colour: [u8; 3],
    near: f64,
    soft: f64,
    green: bool,
    /// The part of the picture that goes.
    pub gone: f64,
}

const WIDE: usize = 160;
const HIGH: usize = 90;

fn apart(a: (u8, u8), b: (u8, u8)) -> f64 {
    let (u, v) = (a.0 as f64 - b.0 as f64, a.1 as f64 - b.1 as f64);
    ((u * u + v * v) / (2.0 * 255.0 * 255.0)).sqrt()
}

/// What to take out of pictures of WIDE x HIGH, planes of brightness and both colours; None where there is no
/// plain green or blue around.
fn read(pictures: &[Vec<u8>]) -> Option<Key> {
    let pixel = |p: &[u8], i: usize| {
        let n = WIDE * HIGH;
        [p[i], p[n + i], p[2 * n + i]]
    };
    // the sides down to where the shoulders may begin, and the top
    let edge = |i: &usize| {
        let (x, y) = (i % WIDE, i / WIDE);
        y < 5 || (y < HIGH * 3 / 5 && !(6..WIDE - 6).contains(&x))
    };
    let around: Vec<[u8; 3]> = pictures
        .iter()
        .flat_map(|p| (0..WIDE * HIGH).filter(edge).map(move |i| pixel(p, i)))
        .collect();
    let middle = |k: usize| {
        let mut all: Vec<u8> = around.iter().map(|p| p[k]).collect();
        all.sort_unstable();
        all.get(all.len() / 2).copied()
    };
    let colour = [middle(0)?, middle(1)?, middle(2)?];
    let (u, v) = (colour[1], colour[2]);
    let strong = apart((u, v), (128, 128));
    let (green, blue) = (v < 122 && u < 134, u > 138 && v < 134);
    if strong < 0.04 || !(green || blue) {
        return None;
    }
    let mut far: Vec<f64> = around.iter().map(|p| apart((p[1], p[2]), (u, v))).collect();
    far.sort_by(f64::total_cmp);
    let within = |part: f64| far[((far.len() - 1) as f64 * part) as usize];
    // somebody's arm may reach over an edge, but most of it has to be the one colour
    if within(0.6) > 0.5 * strong {
        return None;
    }
    let near = (1.2 * within(0.9)).clamp(0.25 * strong, 0.55 * strong);
    let soft = 0.85 * strong - near;
    let all = pictures.len() * WIDE * HIGH;
    let gone = pictures
        .iter()
        .flat_map(|p| (0..WIDE * HIGH).map(move |i| pixel(p, i)));
    let gone = gone.filter(|p| apart((p[1], p[2]), (u, v)) < near).count();
    Some(Key {
        colour,
        near,
        soft,
        green,
        gone: gone as f64 / all as f64,
    })
}

/// The colour behind whoever is in this part.
pub fn key(p: &Part) -> Key {
    let last = p.pieces[p.pieces.len() - 1].1;
    let mut pictures = vec![];
    for k in 0..4u64 {
        let (a, b) = p.pieces[(k as usize * p.pieces.len()) / 4];
        let at = (a + (b - a) * (2 * k + 1) / 8).min(last.saturating_sub(1));
        let mut cmd = ffmpeg_base();
        let head = if p.src.still {
            cmd.extend(["-i".into(), p.src.path.clone()]);
            "[0:V:0]null".to_string()
        } else {
            chosen(
                &p.src,
                &[(at, at + 1)],
                by_clock(&p.src.meta),
                "",
                "k",
                |args| {
                    cmd.extend(args);
                    0
                },
            )
        };
        let (small, light) = (scaled(WIDE, HIGH, &p.src), dimmed(&p.src));
        cmd.extend([
            "-filter_complex".into(),
            format!("{head},{small}{light},format=yuv444p[z]"),
        ]);
        let rest = "-map [z] -frames:v 1 -f rawvideo -";
        cmd.extend(rest.split(' ').map(String::from));
        let limit = limit_for(&cmd);
        stream_child(&cmd, 3 * WIDE * HIGH, limit, |one| {
            pictures.push(one.to_vec());
            false
        });
        if p.src.still {
            break;
        }
    }
    let found = read(&pictures);
    found.unwrap_or_else(|| {
        die_hint(
            format!("--behind: there is no plain green or blue around the picture of {}", p.src.path),
            "it takes out the colour of a green or blue screen; for a small picture in a corner: ffmpeg-skill overlay --help",
        )
    })
}

/// The filters that take the colour out of a framed picture, and its shimmer off what stays.
pub fn out(k: &Key) -> String {
    let [y, u, v] = k.colour;
    format!(
        "format=yuva444p,chromakey=color=0x{y:02x}{u:02x}{v:02x}:similarity={:.4}:blend={:.4}:yuv=1,\
         scale=in_color_matrix=bt709:in_range=tv:out_range=pc:flags=accurate_rnd+full_chroma_int,format=rgba,\
         despill=type={}:mix=0.5:expand=0,scale=out_color_matrix=bt709:out_range=tv,format=yuva420p",
        k.near,
        k.soft,
        if k.green { "green" } else { "blue" }
    )
}

/// What is put behind: as large as the frame and as long as the part, a short video over and over.
/// Its input's words, and its filters.
pub fn backdrop(path: &str, work: &Work, frames: u64) -> (Vec<String>, String) {
    let src = Source::any(path);
    let f = &work.frame;
    if src.meta["video"].is_null() {
        die_hint(
            format!("--behind {path}: there is no picture in it"),
            "a photo or a video goes there",
        );
    }
    let again = if src.still {
        ["-loop", "1"]
    } else {
        ["-stream_loop", "-1"]
    };
    let mut input: Vec<String> = again.map(String::from).to_vec();
    let long = f.seconds(frames) + 1.0;
    input.extend(["-t".into(), format!("{long:.4}"), "-i".into(), path.into()]);
    let (w, h) = (f.width, f.height);
    let cover = format!("crop='min(iw,ih*{w}/{h})':'min(ih,iw*{h}/{w})'");
    let chain = format!(
        "{}{cover},{}{},fps={}/{}:start_time=0,trim=end_frame={frames},setsar=1,format=yuv420p",
        crate::make::graph::squared(&src),
        scaled(w, h, &src),
        dimmed(&src),
        f.rate.0,
        f.rate.1
    );
    (input, chain)
}

/// What is said about it, and a word where hardly anything went or stayed.
pub fn told(k: &Key, path: &str) -> String {
    if !(0.05..0.97).contains(&k.gone) {
        note(format!(
            "--behind: {:.0} % of the picture had the colour of the screen: look whether that is right",
            100.0 * k.gone
        ));
    }
    let screen = if k.green { "green" } else { "blue" };
    format!("the {screen} screen out, {path} behind")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(screen: [u8; 3], who: [u8; 3]) -> Vec<u8> {
        let mut p = vec![0; 3 * WIDE * HIGH];
        for i in 0..WIDE * HIGH {
            let (x, y) = (i % WIDE, i / WIDE);
            let c = if (50..110).contains(&x) && y > 20 {
                who
            } else {
                screen
            };
            for k in 0..3 {
                p[k * WIDE * HIGH + i] = c[k];
            }
        }
        p
    }

    #[test]
    fn the_screen_goes_and_white_stays() {
        // a pale green, as cameras see it, behind a white shirt
        let k = read(&[picture([140, 104, 92], [230, 128, 128])]).unwrap();
        assert!(k.green && (0.6..0.8).contains(&k.gone), "{k:?}");
        assert!(k.near + k.soft < apart((104, 92), (128, 128)));
        let k = read(&[picture([60, 200, 110], [150, 110, 150])]).unwrap();
        assert!(!k.green);
    }

    #[test]
    fn a_room_is_no_screen() {
        assert_eq!(read(&[picture([120, 126, 131], [150, 110, 150])]), None);
        assert_eq!(read(&[]), None);
        // half green, half sky: which of them?
        let mut p = picture([140, 80, 80], [230, 128, 128]);
        for i in (0..WIDE * HIGH).filter(|i| i % WIDE > WIDE / 2) {
            (p[WIDE * HIGH + i], p[2 * WIDE * HIGH + i]) = (150, 118);
        }
        assert_eq!(read(&[p]), None);
    }
}
