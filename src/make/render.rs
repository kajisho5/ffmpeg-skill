//! Doing what was planned: the letters' films, the sound, and the one encode.

use super::captions::{self, Written};
use super::graph::{chosen, dimmed, framed};
use super::level::Sound;
use super::pieces;
use super::sound::{self, Level};
use super::source::{Source, by_clock};
use editing::captions::{band, top};
use editing::facts::Word;
use editing::pace;
use editing::plan::Plan;
use ffskill::runner::{ffmpeg_base, make_temp_dir, remove_temp_dir, run_ffmpeg};
use ffskill::state::{joined, st};
use senses::film::Strip;
use senses::letters::Letters;
use senses::voice;

/// How the picture is encoded.
pub struct How {
    pub crf: String,
    pub preset: String,
}

#[derive(Default)]
pub struct Made {
    pub level: Option<Level>,
    /// The longest rest between two stretches of speech, heard in the finished sound.
    pub longest_rest: Option<f64>,
    /// The captions, and the box they fill in the frame at their widest.
    pub captions: Option<(Written, (u32, u32, u32, u32))>,
}

/// Make the clip. `words`: those left in it, on its own clock. `keep`: what is encoded is kept for the next time.
#[allow(clippy::too_many_arguments)]
pub fn render(
    src: &Source,
    plan: &Plan,
    words: &[Word],
    room: f64,
    lufs: f64,
    how: &How,
    keep: bool,
    letters: &mut Letters,
    output: &str,
) -> Made {
    let work = make_temp_dir("make-");
    let at = |name: &str| format!("{work}/{name}");
    let frame = &plan.frame;
    let mut made = Made::default();
    let mut films: Vec<(Strip, (u32, u32))> = vec![];
    if !plan.pages.is_empty() {
        let w = captions::film(
            &plan.pages,
            frame,
            &plan.look,
            room,
            letters,
            &at("captions.mov"),
        );
        let top = top(frame, band(frame, &plan.look).1, plan.captions_at);
        films.push((w.film.clone(), (0, top)));
        let (x, y, cw, ch) = w.filled;
        made.captions = Some((w, (x, top + y, cw, ch)));
    }
    if let Some(t) = &plan.title {
        let (film, h) = captions::title_film(t, frame, letters, &at("title.mov"));
        films.push((film, (0, top(frame, h, t.at))));
    }
    let mut finished: Sound = vec![];
    if src.sound {
        let mut n = 0;
        let sample = |f: u64| (src.time(f) * sound::RATE as f64).round() as u64;
        let spans: Vec<(u64, u64)> = plan
            .pieces
            .iter()
            .map(|(x, y)| {
                // the lengths add up on the finished clip's own clock, so nothing drifts
                let long = sample(n + y - x) - sample(n);
                n += y - x;
                (sample(*x), sample(*x) + long)
            })
            .collect();
        let cut = sound::cut(src, &spans);
        (made.level, finished) = sound::deliver(&cut, lufs, -1.0, &work, &at("sound.m4a"), false);
    }
    let sound_file = src.sound.then(|| at("sound.m4a"));
    let whole = |sound: Option<String>| {
        let shot = Shot {
            pieces: &plan.pieces,
            window: framed(src.shown, &plan.window, (frame.width, frame.height), src),
            frames: frame.frames,
        };
        let films: Vec<_> = films.iter().map(|(f, at)| (f.path.clone(), *at)).collect();
        encode(src, &shot, &films, sound, how, output)
    };
    st().duration_hint = Some(plan.seconds());
    // while the picture is encoded, the finished sound is listened to once more: the rests left are
    // heard in it, not worked out from what was cut
    made.longest_rest = std::thread::scope(|s| {
        let ear = (!finished.is_empty() && !st().dry_run).then(|| {
            s.spawn(|| {
                let pcm = sound::thinned(&finished);
                pace::longest_unrequested_rest(&pcm, &voice::chances(&pcm), words, &plan.restored)
            })
        });
        let kept = if st().dry_run {
            None
        } else {
            pieces::film(src, plan, &films, how, keep, &work)
        };
        match kept {
            Some(film) => pieces::with_sound(&film, sound_file, output),
            None => run_ffmpeg(whole(sound_file), true),
        };
        ear.and_then(joined)
    });
    if std::env::var("FFMPEG_SKILL_TIMES").is_ok_and(|v| v == "keep") {
        eprintln!(
            "kept {work}: {}",
            st().commands.last().cloned().unwrap_or_default()
        );
        st().temp_dirs.retain(|d| *d != work);
    } else {
        remove_temp_dir(&work);
    }
    made
}

/// So many frames of the finished clip, one after the other: the pieces of the source they are, and the filters
/// that frame them.
pub struct Shot<'a> {
    pub pieces: &'a [(u64, u64)],
    pub window: String,
    pub frames: u64,
}

/// The kept pieces, framed, with the films laid over them and the sound beside.
pub fn encode(
    src: &Source,
    shot: &Shot,
    films: &[(String, (u32, u32))],
    sound: Option<String>,
    how: &How,
    output: &str,
) -> Vec<String> {
    let window = &shot.window;
    let rate = format!("{}/{}", src.rate.0, src.rate.1);
    let light = dimmed(src);
    let mut cmd = ffmpeg_base();
    let mut inputs = 0;
    let head = chosen(src, shot.pieces, by_clock(&src.meta), "", "s", |args| {
        cmd.extend(args);
        inputs += 1;
        inputs - 1
    });
    let mut graph = format!("{head},{window}{light},setsar=1,format=yuv420p[p0]");
    for (i, (_, (x, y))) in films.iter().enumerate() {
        let input = inputs + usize::from(sound.is_some()) + i;
        graph.push_str(&format!(
            ";[{input}:v:0]scale=out_color_matrix=bt709:out_range=tv,format=yuva420p[f{i}];\
             [p{i}][f{i}]overlay={x}:{y}:eof_action=pass:format=yuv420[p{}]",
            i + 1
        ));
    }
    for f in sound.iter().chain(films.iter().map(|f| &f.0)) {
        cmd.extend(["-i".into(), f.clone()]);
    }
    cmd.extend([
        "-filter_complex".into(),
        graph,
        "-map".into(),
        format!("[p{}]", films.len()),
    ]);
    if sound.is_some() {
        cmd.extend(["-map", &format!("{inputs}:a:0"), "-c:a", "copy"].map(String::from));
    }
    cmd.extend(
        [
            "-c:v",
            "libx264",
            "-crf",
            &how.crf,
            "-preset",
            &how.preset,
            "-profile:v",
            "high",
            "-pix_fmt",
            "yuv420p",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-color_range",
            "tv",
            "-r",
            &rate,
            "-frames:v",
            &shot.frames.to_string(),
            "-map_metadata",
            "-1",
            "-movflags",
            "+faststart",
            output,
        ]
        .map(String::from),
    );
    cmd
}
