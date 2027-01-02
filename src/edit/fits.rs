//! What a wish can do to the kind of file that is made. What cannot come true is refused before anything is written,
//! and what has nothing to change there is said: a wish is never passed over without a word.

use super::out::{self, Kind};
use super::wish::{To, Wish};
use super::work::Work;
use ffskill::probe::subtitles;
use ffskill::state::{die_hint, note};

/// A track of captions as this container writes it; None: it has no such tracks.
pub fn track_codec(ext: &str) -> Option<&'static str> {
    match ext {
        "webm" => Some("webvtt"),
        "mkv" => Some("srt"),
        "mp4" | "m4v" | "mov" => Some("mov_text"),
        _ => None,
    }
}

const NO_TAGS: [&str; 10] = [
    "gif", "jpg", "jpeg", "png", "webp", "aac", "srt", "vtt", "txt", "",
];
const NO_CHAPTERS: [&str; 3] = ["wav", "flac", "ogg"];

/// Refuse what this file cannot hold.
fn refused(w: &Wish, work: &Work) {
    let ext = out::ext(&work.output);
    let e = ext.as_str();
    if w.mute && work.kind == Kind::Sound {
        die_hint(
            format!("a .{e} is nothing but sound, and --mute takes the sound away"),
            "write a video (.mp4), or leave --mute out",
        );
    }
    if w.captions_to.contains(&To::Track) && track_codec(e).is_none() {
        die_hint(
            format!("a .{e} has no tracks for captions, so --captions-to track has nowhere to go"),
            "an .mp4, .mov, .mkv or .webm has; or write them beside it: --captions-to talk.srt",
        );
    }
    if !w.tags.is_empty() && NO_TAGS.contains(&e) {
        die_hint(
            format!("a .{e} keeps no tags, so --tag has nowhere to go"),
            "an .mp4, .mov, .mkv, .webm, .mp3, .m4a, .wav or .flac does",
        );
    }
    if !w.chapters.is_empty() && (NO_TAGS.contains(&e) || NO_CHAPTERS.contains(&e)) {
        die_hint(
            format!("a .{e} keeps no chapters, so --chapters has nowhere to go"),
            "an .mp4, .mov, .mkv, .webm, .mp3, .m4a or .opus does",
        );
    }
}

/// The wishes that have nothing to change in this kind of file.
fn idle(w: &Wish, kind: Kind) -> Vec<&'static str> {
    let sound = [
        (w.gain != 0.0 || !w.gains.is_empty(), "--gain"),
        (w.lufs.is_some(), "--lufs"),
        (w.audio.is_some(), "--audio"),
        (w.music.is_some(), "--music"),
        (w.clean, "--clean"),
        (w.delay != 0.0, "--sound-delay"),
    ];
    let moving = [
        (w.speed != 1.0, "--speed"),
        (w.fps.is_some(), "--fps"),
        (w.crossfade > 0.0, "--crossfade"),
        (w.no_pauses, "--no-pauses"),
        (w.keep_moving, "--keep-moving"),
        (!w.protect.is_empty(), "--protect"),
        (w.no_ums, "--no-ums"),
        (w.trim, "--trim"),
        (w.fade != (0.0, 0.0), "--fade"),
    ];
    let picture = [
        (w.size.is_some(), "--size"),
        (w.shape.is_some(), "--frame"),
        (w.fit.is_some(), "--fit"),
        (w.focus.is_some() || !w.views.is_empty(), "--focus"),
        (w.turn != 0, "--rotate"),
        (w.mirror != (false, false), "--flip"),
        (w.fps.is_some(), "--fps"),
        (w.gray, "--grayscale"),
        (w.brightness != 0.0, "--brightness"),
        (w.contrast != 1.0, "--contrast"),
        (w.saturation != 1.0, "--saturation"),
        (!w.letters.is_empty(), "--text"),
        (w.downwards, "--text-vertical"),
        (w.logo.is_some(), "--logo"),
        (w.behind.is_some(), "--behind"),
    ];
    let mut all: Vec<(bool, &str)> = vec![];
    match kind {
        Kind::Video => {}
        Kind::Gif => all.extend(sound),
        Kind::Still => {
            all.extend(sound);
            all.extend(moving);
        }
        Kind::Sound => {
            all.extend(picture);
            all.push((w.burned() && w.captions_to.is_empty(), "--captions"));
        }
        Kind::Words => {
            all.extend(picture);
            all.push((w.title.is_some(), "--title"));
            all.push((w.fade != (0.0, 0.0), "--fade"));
            all.extend(sound.into_iter().filter(|s| s.1 != "--audio"));
        }
    }
    if kind != Kind::Still {
        all.push((w.at.is_some(), "--at"));
    }
    all.into_iter().filter(|a| a.0).map(|a| a.1).collect()
}

/// Before anything is made: what cannot be is refused, and what will not show is said.
pub fn begin(w: &Wish, work: &mut Work) {
    refused(w, work);
    let ext = out::ext(&work.output);
    let idle = idle(w, work.kind);
    if !idle.is_empty() {
        note(format!(
            "{}: there is nothing in a .{ext} for {} to change",
            idle.join(", "),
            if idle.len() == 1 { "it" } else { "them" }
        ));
    }
    if work.kind == Kind::Sound
        && let Some(t) = &w.title
        && out::ext(&work.output) != "aac"
    {
        work.did.push(format!("its title is {t:?}, as a tag"));
    }
    own_tracks(w, work);
}

/// The subtitles somebody can switch on that are in the input already: taken over where their times still hold, and
/// said where they cannot be.
fn own_tracks(w: &Wish, work: &mut Work) {
    if work.kind != Kind::Video {
        return;
    }
    let ext = out::ext(&work.output);
    let all: Vec<_> = work.parts.iter().map(|p| subtitles(&p.src.meta)).collect();
    let n: usize = all.iter().map(Vec::len).sum();
    if n == 0 {
        return;
    }
    let whose = &work.parts[0].src;
    let what = if n == 1 {
        "the subtitle track".to_string()
    } else {
        format!("the {n} subtitle tracks")
    };
    let lost = |why: &str| {
        note(format!(
            "{what} of {} will not be in {}: {why}",
            whose.path, work.output
        ))
    };
    if w.tracked() {
        return lost("the new captions take their place");
    }
    let begins = |v: &serde_json::Value| v["start_time"].as_f64().unwrap_or(0.0);
    let late = begins(&whose.meta["video"]) - begins(&whose.meta);
    if !work.whole(w) || !work.keep_picture && late.abs() > 0.02 {
        return lost("what is made has other times than they have");
    }
    let pictures = ["hdmv_pgs_subtitle", "dvd_subtitle", "dvb_subtitle", "xsub"];
    let mut kept = vec![];
    for s in &all[0] {
        let (at, codec) = (s["index"].as_i64(), s["codec"].as_str().unwrap_or(""));
        let drawn = pictures.contains(&codec);
        let how = match (track_codec(&ext), drawn) {
            (Some(own), false) if own == codec => "copy",
            (Some(own), false) if ext != "mkv" || codec == "mov_text" => own,
            (Some(_), _) if ext == "mkv" => "copy",
            _ => continue,
        };
        if let Some(at) = at {
            // a file without tags still says in which language its tracks are
            let language = s["language"].as_str().unwrap_or("und");
            kept.push((at, how, language.to_string()));
        }
    }
    if kept.len() < n {
        lost(&format!("a .{ext} holds no subtitles that are pictures"));
    }
    work.own_tracks = kept;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_file_cannot_hold_is_known() {
        for e in ["mp4", "m4v", "mov", "mkv", "webm"] {
            assert!(track_codec(e).is_some() && !NO_TAGS.contains(&e), "{e}");
        }
        for e in ["gif", "png", "mp3", "wav"] {
            assert!(track_codec(e).is_none(), "{e}");
        }
    }
}
