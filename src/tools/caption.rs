//! caption: a port of ffmpeg-skill's caption.py. Burns SRT/WebVTT or ASS subtitles into a video
//! (libass through the subtitles= or ass= filter, as the Python version chooses), writes the cue
//! file a plain-text cue list describes, generates its own ASS for --animate and --karaoke (word
//! timings from a whisper JSON beside the SRT, the speech energy, or an even split), fits the type
//! size to --max-lines before a cue is split, and with --mode mux adds the cues as soft subtitle
//! tracks. tests/compare.py runs both on the same inputs.
//!
//! --transcribe writes down what is said with the speech model of this machine (heard.rs), where 4.x
//! called a program somebody had installed.

use crate::analysis::{
    display_size, guard_sidecar, own_length, probe_soft, read_text_or_die, run_analysis,
    sound_clock, square_pixels, square_pixels_note, write_sidecar,
};
use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse_opts, refuse_unread};
use crate::brand::{brand_caption_style, color_hex, load_brand, text_of, unusable};
use crate::captions::*;
use crate::chars::{detect_script, emoji_clusters, has_emoji, script_in_text};
use crate::clock::{fmt_smpte_time, ntsc_rate, parse_time};
use crate::color::{drawn_chain, rgb_chain_to_bt709};
use crate::cuetimes::{
    CueTimeErr, cue_time, cue_times_match, digit, drop_frame_clock_at, skip_ws, ws,
};
use crate::decision::{
    X264_PRESETS, cfr_args, cfr_at_input, default_output, default_output_ext, escape_filter_path,
    file_origin, fmt_secs, overlay_format, truthy, video_args, with_cfr,
};
use crate::emit::emit;
use crate::emoji::{self, Held, Onto, Pictures, Script};
use crate::fonts::{Asked, script_font_for_text};
use crate::heard;
use crate::layers::{kept_audio_args, layer_base_chain, measure_placement};
use crate::platforms::{PLATFORM_CHOICES, frame_and_safe, resolve};
use crate::probe::{Role, probe};
use crate::py::{g, repr, round_int};
use crate::round_to;
use crate::runner::{
    absent_word, basename, carried_stream_maps, ffmpeg_base, realpath, refuse_output_is_input,
    require_filter, require_tool, run_ffmpeg, same_file, subtitle_codec_for,
    subtitle_container_holds,
};
use crate::state::{DieOpts, die, die_hint, die_with, info, note, refuse, st, warn};
use crate::text::{
    BIDI_SCRIPTS, SAFE_WIDTH_FRACTION, libass_font_choice, record_font_choice,
    resolve_emoji_assets, width_em, width_em_with,
};
use crate::text_tables::SHAPING_SCRIPTS;
use serde_json::{Map, Value, json};
use std::path::Path;

mod beat;
mod canvas;
mod parts;
pub mod script;
mod sung;

const TOOL: &str = "caption";
const POSITIONS: [&str; 7] = [
    "bottom",
    "bottom-left",
    "bottom-right",
    "center",
    "top",
    "top-left",
    "top-right",
];

fn align(pos: &str) -> u32 {
    match pos {
        "bottom" => 2,
        "top" => 8,
        "center" => 5,
        "bottom-left" => 1,
        "bottom-right" => 3,
        "top-left" => 7,
        _ => 9,
    }
}

fn force_style_align(pos: &str) -> u32 {
    match pos {
        "bottom" => 2,
        "top" => 6,
        "center" => 10,
        "bottom-left" => 1,
        "bottom-right" => 3,
        "top-left" => 5,
        _ => 7,
    }
}

fn animate_fade_ms(kind: &str) -> Option<(i64, i64)> {
    match kind {
        "fade" => Some((200, 200)),
        "pop" => Some((80, 120)),
        "slide" => Some((150, 150)),
        _ => None,
    }
}
const SLIDE_MS: i64 = 250;

const LANG_TITLES: [(&str, &str); 35] = [
    ("en", "English"),
    ("es", "Español"),
    ("pt", "Português"),
    ("fr", "Français"),
    ("de", "Deutsch"),
    ("it", "Italiano"),
    ("nl", "Nederlands"),
    ("pl", "Polski"),
    (
        "ru",
        "\u{0420}\u{0443}\u{0441}\u{0441}\u{043a}\u{0438}\u{0439}",
    ),
    ("ja", "\u{65e5}\u{672c}\u{8a9e}"),
    ("zh", "\u{4e2d}\u{6587}"),
    ("ko", "\u{d55c}\u{ad6d}\u{c5b4}"),
    (
        "ar",
        "\u{0627}\u{0644}\u{0639}\u{0631}\u{0628}\u{064a}\u{0629}",
    ),
    ("he", "\u{05e2}\u{05d1}\u{05e8}\u{05d9}\u{05ea}"),
    ("hi", "\u{0939}\u{093f}\u{0928}\u{094d}\u{0926}\u{0940}"),
    ("th", "\u{0e44}\u{0e17}\u{0e22}"),
    ("tr", "Türkçe"),
    ("id", "Bahasa Indonesia"),
    ("vi", "Tiếng Việt"),
    ("sv", "Svenska"),
    ("da", "Dansk"),
    ("no", "Norsk"),
    ("fi", "Suomi"),
    ("cs", "Čeština"),
    (
        "uk",
        "\u{0423}\u{043a}\u{0440}\u{0430}\u{0457}\u{043d}\u{0441}\u{044c}\u{043a}\u{0430}",
    ),
    ("el", "Ελληνικά"),
    ("hu", "Magyar"),
    ("ro", "Română"),
    ("bg", "Български"),
    ("ca", "Català"),
    ("fa", "فارسی"),
    ("ta", "தமிழ்"),
    ("bn", "বাংলা"),
    ("ms", "Bahasa Melayu"),
    ("fil", "Filipino"),
];

const ISO639_1_TO_2: [(&str, &str); 35] = [
    ("en", "eng"),
    ("es", "spa"),
    ("pt", "por"),
    ("fr", "fra"),
    ("de", "deu"),
    ("it", "ita"),
    ("nl", "nld"),
    ("pl", "pol"),
    ("ru", "rus"),
    ("ja", "jpn"),
    ("zh", "zho"),
    ("ko", "kor"),
    ("ar", "ara"),
    ("he", "heb"),
    ("hi", "hin"),
    ("th", "tha"),
    ("tr", "tur"),
    ("id", "ind"),
    ("vi", "vie"),
    ("sv", "swe"),
    ("da", "dan"),
    ("no", "nor"),
    ("fi", "fin"),
    ("cs", "ces"),
    ("uk", "ukr"),
    ("el", "ell"),
    ("hu", "hun"),
    ("ro", "ron"),
    ("bg", "bul"),
    ("ca", "cat"),
    ("fa", "fas"),
    ("ta", "tam"),
    ("bn", "ben"),
    ("ms", "msa"),
    ("fil", "fil"),
];

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        choice(&["--mode"], "mode", &["burn", "mux"], "burn"),
        opt(
            &["--soft", "--mux"],
            "soft",
            Ty::Flag,
            "the same as --mode mux: a track that can be switched on and off",
            Val::Bool(false),
        ),
        opt(
            &["--audio-stream"],
            "audio_stream",
            Ty::Int,
            "which audio stream of the input to keep, 0-based in file order (ffmpeg-skill probe lists them under audio_streams) -- matters on a multi-track input (dubbed languages, M&E stems); default 0, the first track, same as leaving it unset always did",
            Val::Int(0),
        ),
        opt(&["--srt"], "srt", Ty::Append, "", Val::None),
        opt(&["--ass"], "ass", Ty::Str, "", Val::None),
        opt(&["--text"], "text", Ty::Str, "", Val::None),
        opt(
            &["--transcribe"],
            "transcribe",
            Ty::Flag,
            "",
            Val::Bool(false),
        ),
        opt(
            &["--language", "--lang"],
            "language",
            Ty::Str,
            "",
            Val::None,
        ),
        opt(&["--track-title"], "track_title", Ty::Append, "", Val::None),
        opt(
            &["--default-track"],
            "default_track",
            Ty::Str,
            "",
            Val::None,
        ),
        opt(&["--offset"], "offset", Ty::Str, "", Val::Str("0".into())),
        opt(&["--model"], "model", Ty::Str, "", Val::None),
        Opt {
            choices: Some(vec![
                "auto",
                "parakeet-mlx",
                "parakeet.cpp",
                "whisper.cpp",
                "faster-whisper",
                "openai-whisper",
            ]),
            ..opt(&["--engine"], "engine", Ty::Str, "", Val::None)
        },
        opt(&["--write-srt"], "write_srt", Ty::Str, "", Val::None),
        opt(
            &["--auto-seconds"],
            "auto_seconds",
            Ty::Seconds,
            "duration for cues without timing, > 0 (default 3)",
            Val::Float(3.0),
        ),
        opt(
            &["--gap"],
            "gap",
            Ty::Seconds,
            "gap after auto-timed cues in seconds",
            Val::Float(0.0),
        ),
        opt(
            &["--fps"],
            "fps",
            Ty::Fps,
            "frame rate for SMPTE cues in --text (hh:mm:ss:ff or hh:mm:ss;ff at 29.97 or 59.94); defaults to the input video's own fps when --input is given, required otherwise",
            Val::None,
        ),
        opt(&["--brand"], "brand", Ty::Str, "", Val::None),
        opt(&["--font"], "font", Ty::Str, "", Val::None),
        opt(&["--fonts-dir"], "fonts_dir", Ty::Str, "", Val::None),
        opt(
            &["--font-size", "--size"],
            "size",
            Ty::Int,
            "font size in ASS points, 1..2000 (relative to a 288p script height, scales automatically)",
            Val::None,
        ),
        opt(&["--color"], "color", Ty::Str, "", Val::None),
        opt(
            &["--outline-color"],
            "outline_color",
            Ty::Str,
            "",
            Val::None,
        ),
        opt(
            &["--outline"],
            "outline",
            Ty::Float,
            "outline width (default 2)",
            Val::None,
        ),
        opt(
            &["--shadow"],
            "shadow",
            Ty::Float,
            "shadow depth (default 0)",
            Val::Float(0.0),
        ),
        opt(&["--bold"], "bold", Ty::Flag, "", Val::Bool(false)),
        Opt {
            choices: Some(POSITIONS.to_vec()),
            ..opt(&["--position"], "position", Ty::Str, "", Val::None)
        },
        opt(
            &["--margin"],
            "margin",
            Ty::Int,
            "vertical margin from the edge in ASS units (default 30, or the --platform safe zone)",
            Val::None,
        ),
        Opt {
            choices: Some(PLATFORM_CHOICES.to_vec()),
            ..opt(&["--platform"], "platform", Ty::Str, "", Val::None)
        },
        opt(&["--box"], "box", Ty::Flag, "", Val::Bool(false)),
        choice(
            &["--emoji"],
            "emoji",
            &["auto", "color", "png", "mono", "none"],
            "auto",
        ),
        opt(&["--emoji-assets"], "emoji_assets", Ty::Str, "", Val::None),
        opt(
            &["--emoji-scale"],
            "emoji_scale",
            Ty::Float,
            "emoji box as a multiple of the line's font size, > 0 (default 1.0)",
            Val::Float(1.0),
        ),
        opt(
            &["--emoji-max"],
            "emoji_max",
            Ty::Int,
            "most emoji overlays one run may build (default 60)",
            Val::Int(60),
        ),
        opt(
            &["--max-lines"],
            "max_lines",
            Ty::Int,
            "most lines one cue may occupy; a longer cue is split into consecutive cues (default 2)",
            Val::Int(2),
        ),
        choice(&["--fit-size"], "fit_size", &["auto", "on", "off"], "auto"),
        opt(
            &["--min-size"],
            "min_size",
            Ty::Int,
            "smallest size --fit-size may use, in ASS points (default 13 = 4.5%% of the frame height, the legibility floor)",
            Val::None,
        ),
        choice(
            &["--fit-size-scope"],
            "fit_size_scope",
            &["file", "cue"],
            "file",
        ),
        opt(
            &["--min-duration"],
            "min_duration",
            Ty::Seconds,
            "shortest time a cue stays on screen in seconds, never past the next cue or the end of the picture (default 1.0)",
            Val::Float(1.0),
        ),
        choice(&["--wrap"], "wrap", &["phrase", "measured"], "phrase"),
        Opt {
            choices: Some(vec!["none", "fade", "pop", "slide", "beat"]),
            ..opt(&["--animate"], "animate", Ty::Str, "", Val::None)
        },
        opt(&["--karaoke"], "karaoke", Ty::Flag, "", Val::Bool(false)),
        choice(
            &["--karaoke-style"],
            "karaoke_style",
            &["sweep", "word"],
            "sweep",
        ),
        opt(
            &["--highlight-color"],
            "highlight_color",
            Ty::Str,
            "",
            Val::None,
        ),
        opt(
            &["--upcoming-color"],
            "upcoming_color",
            Ty::Str,
            "",
            Val::None,
        ),
        opt(
            &["--karaoke-scale"],
            "karaoke_scale",
            Ty::Float,
            "--karaoke-style word: the active word's size as a percentage of the caption size (default 112)",
            Val::Float(112.0),
        ),
        choice(
            &["--karaoke-timing"],
            "karaoke_timing",
            &["even", "energy"],
            "energy",
        ),
        opt(&["--write-ass"], "write_ass", Ty::Str, "", Val::None),
        opt(
            &["--script"],
            "script",
            Ty::Str,
            "the text that is read out in the video, a plain text file: the captions are spelled as it is and timed by what is heard (as --transcribe, which it includes). What was not said is left out and named",
            Val::None,
        ),
        opt(
            &["--lyrics"],
            "lyrics",
            Ty::Str,
            "the words of the song that is sung in the video, a plain text file with a line for each line: each is shown while it is sung, and with --karaoke it lights up letter by letter (English word by word). The voice is taken out of the music for it (`ffmpeg-skill setup lyrics` fetches the models once). [Chorus] and the like are left out; a reading can follow a word as 大丈夫《だいじょうぶ》",
            Val::None,
        ),
        opt(
            &["--write-words"],
            "write_words",
            Ty::Str,
            "with --script: also write every word of both to this .json file: when it was said, what was heard, what the script has, what the captions have and why. With --lyrics: every letter and line with its time",
            Val::None,
        ),
        opt(
            &["--spoken-only"],
            "spoken_only",
            Ty::Flag,
            "with --script: leave out every word that was not said, a single one in the middle of a sentence too. Without it one or two such words stay as the script has them",
            Val::Bool(false),
        ),
        opt(
            &["--captions-only"],
            "captions_only",
            Ty::Optional("transparent"),
            "a clip of the captions alone, as large, as quick and as long as the video, without its sound, to lay over it in another program: transparent (default; .mov is ProRes 4444, .webm is VP9), green for a green screen, or any other colour",
            Val::None,
        ),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
    ];
    o.extend(parts::options());
    o.extend(common(18));
    o
}

/// _glue_negative_offset(argv): `--offset -0:00:02` as `--offset=-0:00:02`.
fn glue_negative_offset() {
    let argv = crate::args::argv();
    let mut out: Vec<String> = vec![];
    let mut i = 0;
    while i < argv.len() {
        let nxt = argv.get(i + 1).map(String::as_str).unwrap_or("");
        if argv[i] == "--offset" && nxt.starts_with('-') && !nxt.starts_with("--") {
            out.push(format!("--offset={nxt}"));
            i += 2;
            continue;
        }
        out.push(argv[i].clone());
        i += 1;
    }
    crate::args::set_argv(out);
}

/// Whether the command line gives the optional positional `input`: a word that is neither an
/// option nor an option's value.
fn has_positional(opts: &[Opt]) -> bool {
    let argv: Vec<String> = crate::args::argv();
    let negative = |s: &str| {
        let t = &s[1..];
        !t.is_empty()
            && (t.chars().all(|c| c.is_ascii_digit())
                || t.split_once('.').is_some_and(|(a, b)| {
                    a.chars().all(|c| c.is_ascii_digit())
                        && !b.is_empty()
                        && b.chars().all(|c| c.is_ascii_digit())
                }))
    };
    let mut i = 0;
    while i < argv.len() {
        let w = &argv[i];
        if w == "--" {
            return i + 1 < argv.len();
        }
        if !w.starts_with('-') || w == "-" || negative(w) {
            return true;
        }
        let name = w.split('=').next().unwrap();
        let found = opts.iter().find(|o| o.names.contains(&name)).or_else(|| {
            let hits: Vec<&Opt> = opts
                .iter()
                .filter(|o| {
                    o.names
                        .iter()
                        .any(|n| n.starts_with("--") && n.starts_with(name))
                })
                .collect();
            (name.starts_with("--") && hits.len() == 1).then(|| hits[0])
        });
        if found.is_some_and(|o| o.ty != Ty::Flag && !w.contains('=')) {
            i += 1;
        }
        i += 1;
    }
    false
}

fn plus_g(x: f64) -> String {
    let s = g(x);
    if s.starts_with('-') {
        s
    } else {
        format!("+{s}")
    }
}

/// LANG_TOKEN_RE: ^[a-z]{2,3}(-[A-Za-z0-9]{2,8})*$
fn lang_token(s: &str) -> bool {
    let mut parts = s.split('-');
    let head = parts.next().unwrap_or("");
    (2..=3).contains(&head.len())
        && head.chars().all(|c| c.is_ascii_lowercase())
        && parts.all(|p| (2..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// refuse_bad_lang(value, flag, tag=True)
fn refuse_bad_lang_tag(value: Option<&str>, flag: &str) {
    if let Some(v) = value.filter(|v| !v.is_empty())
        && !lang_token(v)
    {
        die_with(
            "input",
            format!(
                "{flag}: '{v}' is not a language code (two or three letters, optionally with a region, e.g. en, ja, pt-BR)"
            ),
            DieOpts::default(),
        );
    }
}

fn exists(p: &str) -> bool {
    !p.is_empty() && Path::new(p).exists()
}

/// split_srt_lang(token): `file.srt:ja` -> ("file.srt", "ja").
fn split_srt_lang(token: &str) -> (String, Option<String>) {
    if !token.contains(':') || exists(token) {
        return (token.to_string(), None);
    }
    let (head, tail) = token.rsplit_once(':').unwrap();
    if !head.is_empty() && lang_token(tail) {
        return (head.to_string(), Some(tail.to_string()));
    }
    let shaped = tail.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && tail.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !head.is_empty() && !tail.is_empty() && !exists(token) && exists(head) && shaped {
        die_with(
            "input",
            format!(
                "--srt {token}: '{tail}' is not a language code (two or three letters, optionally with a region, e.g. en, ja, pt-BR)"
            ),
            DieOpts::default(),
        );
    }
    (token.to_string(), None)
}

fn container_language(code: &str, output: &str) -> String {
    let ext = crate::py::path_suffix(output).to_lowercase();
    if ![".mp4", ".m4v", ".mov"].contains(&ext.as_str()) {
        return code.to_string();
    }
    iso639_2(code)
}

/// `ja` as MP4 writes it: `jpn`.
/// A language of two letters that is known here.
pub fn is_language(code: &str) -> bool {
    ISO639_1_TO_2.iter().any(|(k, _)| *k == code)
}

pub fn iso639_2(code: &str) -> String {
    let primary = code.split('-').next().unwrap_or("").to_lowercase();
    ISO639_1_TO_2
        .iter()
        .find(|(k, _)| *k == primary)
        .map(|(_, v)| v.to_string())
        .unwrap_or_else(|| code.to_string())
}

fn track_title_for(code: Option<&str>, given: Option<&str>) -> Option<String> {
    if let Some(gv) = given.filter(|g| !g.is_empty()) {
        return Some(gv.to_string());
    }
    let code = code.filter(|c| !c.is_empty())?;
    let primary = code.split('-').next().unwrap_or("").to_lowercase();
    Some(
        LANG_TITLES
            .iter()
            .find(|(k, _)| *k == primary)
            .map(|(_, v)| v.to_string())
            .unwrap_or_else(|| code.to_string()),
    )
}

/// _SHARED_SRT_TIMING (re.ASCII)
fn shared_timing(line: &str) -> bool {
    let b = line.as_bytes();
    let n = b.len();
    let wsb = |c: u8| matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c);
    let mut i = 0;
    while i < n && wsb(b[i]) {
        i += 1;
    }
    // \d{2,}:\d{2}:\d{2}[,.]\d{3}
    let full = |i: usize| -> Option<usize> {
        let s = i;
        let mut j = i;
        while j < n && b[j].is_ascii_digit() {
            j += 1;
        }
        if j - s < 2 || j >= n || b[j] != b':' {
            return None;
        }
        j += 1;
        if !(j + 2 < n && b[j].is_ascii_digit() && b[j + 1].is_ascii_digit() && b[j + 2] == b':') {
            return None;
        }
        j += 3;
        if !(j + 2 < n
            && b[j].is_ascii_digit()
            && b[j + 1].is_ascii_digit()
            && (b[j + 2] == b',' || b[j + 2] == b'.'))
        {
            return None;
        }
        j += 3;
        if !(j + 2 < n && b[j..j + 3].iter().all(u8::is_ascii_digit)) {
            return None;
        }
        Some(j + 3)
    };
    let Some(e) = full(i) else { return false };
    let mut j = e;
    while j < n && wsb(b[j]) {
        j += 1;
    }
    if !b[j..].starts_with(b"-->") {
        return false;
    }
    j += 3;
    while j < n && wsb(b[j]) {
        j += 1;
    }
    let Some(f) = full(j) else { return false };
    f == n || wsb(b[f])
}

fn srt_timings_shared_grammar(path: &str) -> bool {
    srt_file_blocks(path)
        .1
        .iter()
        .all(|(times, _)| shared_timing(times))
}

/// parse_srt() for a count only: None where it would refuse.
fn count_srt(path: &str) -> Option<usize> {
    let bytes = std::fs::read(path).ok()?;
    let text = crate::analysis::normalize_text(&String::from_utf8(bytes).ok()?);
    let blocks = srt_blocks(&text);
    let mut n = 0;
    for (times, body) in &blocks {
        let (a, b) = srt_timing_times(times);
        if format!("{a}{b}")
            .chars()
            .any(|c| c.is_numeric() && !c.is_ascii())
        {
            return None;
        }
        let _ = body;
        parse_time(&a, None, false).ok()?;
        parse_time(&b, None, false).ok()?;
        n += 1;
    }
    (n > 0).then_some(n)
}

fn mux_subtitle_codec(output: &str) -> &'static str {
    let ext = crate::py::path_suffix(output).to_lowercase();
    match ext.as_str() {
        ".mp4" | ".m4v" | ".mov" => "mov_text",
        ".mkv" => "srt",
        ".webm" => "webvtt",
        _ => die(format!(
            "--mode mux: don't know a soft-subtitle codec for '{ext}' output (know .mp4/.m4v/.mov, .mkv, .webm) -- use --mode burn, or pick one of those containers with -o"
        )),
    }
}

// ---- --text cue files (a line's own times: crate::cuetimes) ---------------------------------

/// DROP_FRAME_RE.match(raw)
fn drop_frame_re(raw: &str) -> bool {
    let s: Vec<char> = raw.chars().collect();
    let n = s.len();
    let i = skip_ws(&s, 0);
    if drop_frame_clock_at(&s, i) {
        return true;
    }
    // (?:\d[\d:.,]*(?:@[^\s-]+)?\s*(?:-->|-|–|to)\s*)
    if i >= n || !digit(s[i]) {
        return false;
    }
    let mut p = i + 1;
    while p < n && (digit(s[p]) || ":.,".contains(s[p])) {
        p += 1;
    }
    let mut ends = vec![p];
    if p < n && s[p] == '@' {
        let mut q = p + 1;
        while q < n && !ws(s[q]) && s[q] != '-' {
            q += 1;
            ends.push(q);
        }
    }
    for q in ends {
        let r = skip_ws(&s, q);
        let rest: String = s[r..].iter().collect();
        for sep in ["-->", "-", "\u{2013}", "to"] {
            if rest.starts_with(sep)
                && drop_frame_clock_at(&s, skip_ws(&s, r + sep.chars().count()))
            {
                return true;
            }
        }
    }
    false
}

/// \d+:\d{2}:\d{2}[,.]\d+ or (with `short`) (?:\d+:)?\d{1,2}:\d{2}[,.]\d+, from `i`; its end.
fn hms_at(s: &[char], i: usize, short: bool) -> Option<usize> {
    let n = s.len();
    let mut j = i;
    while j < n && (digit(s[j]) || s[j] == ':') {
        j += 1;
    }
    if j >= n || !(s[j] == ',' || s[j] == '.') {
        return None;
    }
    let head: String = s[i..j].iter().collect();
    let fields: Vec<&str> = head.split(':').collect();
    let all_digits = |f: &str| !f.is_empty() && f.chars().all(digit);
    let ok = if short {
        match fields.len() {
            2 => (1..=2).contains(&fields[0].chars().count()) && fields[1].chars().count() == 2,
            3 => {
                (1..=2).contains(&fields[1].chars().count())
                    && fields[2].chars().count() == 2
                    && !fields[0].is_empty()
            }
            _ => false,
        }
    } else {
        fields.len() == 3
            && fields[1].chars().count() == 2
            && fields[2].chars().count() == 2
            && !fields[0].is_empty()
    } && fields.iter().all(|f| all_digits(f));
    if !ok {
        return None;
    }
    let k0 = j + 1;
    let mut k = k0;
    while k < n && digit(s[k]) {
        k += 1;
    }
    (k > k0).then_some(k)
}

fn timing_line(raw: &str, short: bool) -> bool {
    let s: Vec<char> = raw.chars().collect();
    let Some(e) = hms_at(&s, skip_ws(&s, 0), short) else {
        return false;
    };
    let j = skip_ws(&s, e);
    let rest: String = s[j..].iter().collect();
    if !rest.starts_with("-->") {
        return false;
    }
    let Some(f) = hms_at(&s, skip_ws(&s, j + 3), short) else {
        return false;
    };
    skip_ws(&s, f) == s.len()
}

/// refuse_not_a_cue_file(path, lines)
fn refuse_not_a_cue_file(path: &str, lines: &[&str]) {
    let head = lines
        .iter()
        .map(|l| pystrip(l))
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let cue_shape = "A cue file has one cue per line: `START-END text` (or text alone, timed --auto-seconds apart)";
    let head20: String = head.chars().take(20).collect();
    let input = |m: String| -> ! { die_with("input", m, DieOpts::default()) };
    if head.to_uppercase().starts_with("WEBVTT") {
        input(format!(
            "--text: {path} is a WebVTT subtitle file (it starts with {}); pass it as --srt, which reads WebVTT (render: --srt, not --cues). {cue_shape}",
            repr(&head20)
        ));
    }
    if ["[script info]", "[v4+ styles]", "[v4 styles]", "[events]"]
        .contains(&head.to_lowercase().as_str())
        || head.starts_with("Dialogue:")
    {
        input(format!(
            "--text: {path} is an ASS/SSA subtitle file (it starts with {}); pass it as --ass, which burns it with the styles inside it (in a render project, the captions stage's \"ass\" key). {cue_shape}",
            repr(&head20)
        ));
    }
    if head.is_empty() || head.starts_with('{') || head.starts_with('[') {
        let doc: Option<Value> = serde_json::from_str(&lines.join("\n")).ok();
        let is_doc = match &doc {
            Some(Value::Object(_)) => true,
            Some(Value::Array(a)) => a.first().is_some_and(|f| f.is_object() || f.is_array()),
            _ => false,
        };
        if is_doc {
            input(format!(
                "--text: {path} is a JSON document, not a cue file. {cue_shape}. A whisper JSON is a transcript: ffmpeg-skill caption --transcribe writes the cues from the audio"
            ));
        }
    }
}

/// parse_text_cues(path, auto_seconds, gap, fps, source_fps=, source_vfr=)
fn parse_text_cues(
    path: &str,
    auto_seconds: f64,
    gap: f64,
    fps: Option<f64>,
    source_fps: Option<f64>,
    source_vfr: bool,
) -> Vec<Cue> {
    let text = read_text_or_die(path, "--text");
    let lines: Vec<&str> = text.split('\n').collect();
    refuse_not_a_cue_file(path, &lines);
    let input = |m: String| -> ! { die_with("input", m, DieOpts::default()) };
    for (n, raw) in lines.iter().enumerate() {
        let n = n + 1;
        if timing_line(raw, true) && !timing_line(raw, false) {
            input(format!(
                "--text: {path} is a subtitle file, not a cue file (line {n} is a timing line with no text: '{}'); pass it as --srt (render: --srt, not --cues)",
                pystrip(raw)
            ));
        }
        if timing_line(raw, false) {
            input(format!(
                "--text: {path} is an SRT file (line {n} is a timing line with no text: '{}'); pass it as --srt (render: --srt, not --cues)",
                pystrip(raw)
            ));
        }
        if drop_frame_re(raw) && cue_times_match(raw).is_none() {
            input(format!(
                "--text: line {n} has malformed drop-frame timing; give two times and caption text"
            ));
        }
    }
    let mut cues: Vec<Cue> = vec![];
    let mut mismatch: Option<(f64, f64, Option<f64>, String)> = None;
    let mut cursor = 0.0;
    for line in &lines {
        if pystrip(line).is_empty() {
            continue;
        }
        let (start, end, text);
        if let Some((a, _sep, b, t)) = cue_times_match(line) {
            let both = cue_time(&a, fps).and_then(|s| cue_time(&b, fps).map(|e| (s, e)));
            match both {
                Err(CueTimeErr::MissingFps(e)) => die(format!(
                    "cue '{line}': {e} -- pass --fps, or --input's own fps is used automatically when given"
                )),
                Err(CueTimeErr::Field(e)) => die(format!("cue '{line}': {e}")),
                Err(CueTimeErr::Bad(e)) => {
                    if a.contains(';') || b.contains(';') {
                        die(e);
                    }
                    start = cursor;
                    end = cursor + auto_seconds;
                    text = pystrip(&t).to_string();
                }
                Ok((s, e)) => {
                    start = s;
                    end = e;
                    text = pystrip(&t).to_string();
                    for (token, chosen) in [(&a, s), (&b, e)] {
                        let tk = token.replace(',', ".");
                        let (label, suffix, rate) = match tk.split_once('@') {
                            Some((l, r)) => (l.to_string(), true, r.to_string()),
                            None => (tk.clone(), false, String::new()),
                        };
                        let Some(sf) = source_fps.filter(|f| *f != 0.0) else {
                            continue;
                        };
                        if !(label.contains(';') || label.matches(':').count() == 3) {
                            continue;
                        }
                        let cue_fps = if suffix {
                            crate::state::parse_py_float(&rate)
                        } else {
                            fps
                        };
                        let Some(cf) = cue_fps.filter(|f| *f != 0.0) else {
                            continue;
                        };
                        if (ntsc_rate(cf) - ntsc_rate(sf)).abs() <= 0.005 {
                            continue;
                        }
                        if mismatch.as_ref().is_none_or(|m| chosen > m.0) {
                            let drift = if source_vfr {
                                None
                            } else {
                                cue_time(&label, Some(sf)).ok().map(|t| chosen - t)
                            };
                            mismatch = Some((chosen, cf, drift, label));
                        }
                    }
                }
            }
        } else {
            start = cursor;
            end = cursor + auto_seconds;
            text = pystrip(line).to_string();
        }
        if end <= start {
            die(format!("cue '{line}': end must be after start"));
        }
        let text = text.replace(" | ", "\n").replace('|', "\n");
        cues.push((start, end, text));
        cursor = end + gap;
    }
    if cues.is_empty() {
        die(format!("no cues found in {path}"));
    }
    if let Some((_, cf, drift, label)) = mismatch {
        let sf = source_fps.unwrap();
        let impact = match drift {
            Some(d) => format!("{d:+.3}s at {label} compared with the source-rate reading"),
            None => format!("no source-rate offset can be calculated for {label}"),
        };
        warn(
            &format!(
                "caption timecode uses {} fps; input probes at {} fps ({impact})",
                g(cf),
                g(sf)
            ),
            "caption_timecode_rate_mismatch",
            vec![
                ("cue_fps", json!(cf)),
                ("source_fps", json!(sf)),
                ("cue_timecode", json!(label)),
                (
                    "drift_seconds",
                    drift.map_or(Value::Null, |d| json!(crate::round_to(d, 6))),
                ),
            ],
        );
    }
    cues
}

// ---- ASS files --------------------------------------------------------------------------------

fn read_ass(path: &str) -> String {
    read_text_or_die(path, "--ass")
}

/// parse_ass_dialogue(path): the spoken text of an ASS file.
fn parse_ass_dialogue(path: &str) -> String {
    let mut text = vec![];
    for line in read_ass(path).split('\n') {
        if !line.starts_with("Dialogue:") {
            continue;
        }
        let fields: Vec<&str> = line.splitn(10, ',').collect();
        if fields.len() == 10 {
            text.push(strip_override_blocks(fields[9]));
        }
    }
    text.join("\n")
}

fn ass_secs(stamp: &str) -> Option<f64> {
    let parts: Vec<&str> = pystrip(stamp).split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h = crate::state::parse_py_int(parts[0])?;
    let m = crate::state::parse_py_int(parts[1])?;
    let r = crate::state::parse_py_float(parts[2])?;
    Some(h as f64 * 3600.0 + m as f64 * 60.0 + r)
}

/// parse_ass_cues(path): every Dialogue line's (start, end, drawn text), and how many could not
/// be read.
fn parse_ass_cues(path: &str) -> (Vec<Cue>, usize) {
    let mut cues = vec![];
    let mut malformed = 0;
    let mut names: Vec<String> = [
        "layer", "start", "end", "style", "name", "marginl", "marginr", "marginv", "effect", "text",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for line in read_ass(path).split('\n') {
        if line.starts_with("Format:") && line.to_lowercase().contains("text") {
            let rest = line.split_once(':').map(|x| x.1).unwrap_or("");
            names = rest.split(',').map(|n| pystrip(n).to_lowercase()).collect();
            continue;
        }
        if !line.starts_with("Dialogue:") {
            continue;
        }
        let rest = line.split_once(':').map(|x| x.1).unwrap_or("");
        let fields: Vec<&str> = rest.splitn(names.len().max(1), ',').collect();
        let si = names.iter().position(|n| n == "start");
        let ei = names.iter().position(|n| n == "end");
        if fields.len() < names.len() || si.is_none() || ei.is_none() {
            malformed += 1;
            continue;
        }
        let (Some(s), Some(e)) = (
            fields.get(si.unwrap()).and_then(|x| ass_secs(x)),
            fields.get(ei.unwrap()).and_then(|x| ass_secs(x)),
        ) else {
            malformed += 1;
            continue;
        };
        let text = strip_override_blocks(fields[fields.len() - 1])
            .replace("\\N", "\n")
            .replace("\\n", "\n")
            .replace("\\h", " ");
        cues.push((s, e, text));
    }
    (cues, malformed)
}

/// shift_ass_text(source, offset): (text, lines shifted, lines left).
fn shift_ass_text(source: &str, offset: f64) -> (String, usize, usize) {
    let shift = |stamp: &str| -> Option<String> {
        let parts: Vec<&str> = stamp.split(':').collect();
        if parts.len() != 3 {
            return None;
        }
        let h = crate::state::parse_py_int(parts[0])?;
        let m = crate::state::parse_py_int(parts[1])?;
        let r = crate::state::parse_py_float(parts[2])?;
        let mut secs = h as f64 * 3600.0 + m as f64 * 60.0 + r + offset;
        if secs.is_nan() || secs < 0.0 {
            secs = 0.0;
        }
        let cs = py_round(secs * 100.0);
        let (hh, rem) = (cs.div_euclid(360000), cs.rem_euclid(360000));
        let (mm, rem) = (rem.div_euclid(6000), rem.rem_euclid(6000));
        let (ss, cc) = (rem.div_euclid(100), rem.rem_euclid(100));
        Some(format!("{hh}:{mm:02}:{ss:02}.{cc:02}"))
    };
    let (mut n, mut unshifted) = (0, 0);
    let body = crate::analysis::normalize_text(source);
    let body = body.strip_suffix('\n').unwrap_or(&body);
    let mut out = vec![];
    for line in body.split('\n') {
        let mut line = line.to_string();
        if line.starts_with("Dialogue:") {
            let (head, rest) = line.split_once(':').unwrap();
            let mut fields: Vec<String> = rest.split(',').map(str::to_string).collect();
            let mut done = false;
            if fields.len() >= 3
                && let (Some(a), Some(b)) = (shift(pystrip(&fields[1])), shift(pystrip(&fields[2])))
            {
                fields[1] = a;
                fields[2] = b;
                line = format!("{head}:{}", fields.join(","));
                n += 1;
                done = true;
            }
            if !done {
                unshifted += 1;
            }
        }
        out.push(line);
    }
    (out.join("\n") + "\n", n, unshifted)
}

fn cue_text_visible(text: &str) -> bool {
    !pystrip(&strip_markup(text)).is_empty()
}

fn count_visible_cues(cues: &[Cue], duration: Option<f64>) -> (usize, usize) {
    let (mut burned, mut outside) = (0, 0);
    let dur = duration.filter(|d| *d != 0.0);
    for (s, e, t) in cues {
        if !cue_text_visible(t) {
            continue;
        }
        if *e > 0.0 && dur.is_none_or(|d| *s < d) {
            burned += 1;
        } else {
            outside += 1;
        }
    }
    (burned, outside)
}

fn sample_cues(cues: &[Cue], duration: Option<f64>) -> Vec<f64> {
    let dur = duration.filter(|d| *d != 0.0);
    let seen: Vec<&Cue> = cues
        .iter()
        .filter(|(s, _, t)| !pystrip(t).is_empty() && dur.is_none_or(|d| *s < d))
        .collect();
    let cap = 12usize;
    let mut pick: Vec<usize> = if seen.len() > cap {
        (0..cap).map(|i| i * (seen.len() - 1) / (cap - 1)).collect()
    } else {
        (0..seen.len()).collect()
    };
    if !seen.is_empty() {
        let mut best = 0;
        for (i, c) in seen.iter().enumerate() {
            if c.2.chars().count() > seen[best].2.chars().count() {
                best = i;
            }
        }
        pick.push(best);
    }
    pick.sort();
    pick.dedup();
    pick.iter()
        .map(|&i| ((seen[i].0 + seen[i].1) / 2.0).min(dur.unwrap_or(1e9) - 0.001))
        .collect()
}

fn own_end(s: &Value) -> Option<f64> {
    let fin = |v: &Value| v.as_f64().filter(|x| x.is_finite());
    if let Some(d) = fin(&s["duration"])
        && d > 0.0
    {
        return Some(fin(&s["start_time"]).unwrap_or(0.0) + d);
    }
    own_length(s)?;
    fin(&s["tagged_duration"])
}

/// (lead, centiseconds per word) from real word timings.
fn word_durations_from_timings(
    words: &[Cue],
    start: f64,
    end: f64,
    n_words: usize,
) -> Option<(i64, Vec<i64>)> {
    let inside: Vec<&Cue> = words
        .iter()
        .filter(|w| w.1 > start + 0.01 && w.0 < end - 0.01)
        .collect();
    if inside.len() != n_words || n_words == 0 {
        return None;
    }
    let total_cs = round_int((end - start) * 100.0).max(1);
    let first = end.min(start.max(inside[0].0));
    let lead = round_int((first - start) * 100.0);
    let mut bounds = vec![first];
    bounds.extend(inside.iter().map(|w| first.max(end.min(w.1))));
    let mut out: Vec<i64> = (0..n_words)
        .map(|i| round_int((bounds[i + 1] - bounds[i]) * 100.0).max(1))
        .collect();
    let sum: i64 = out.iter().sum();
    let last = out.len() - 1;
    out[last] += total_cs - lead - sum;
    if out[last] < 1 {
        return None;
    }
    Some((lead, out))
}

fn even_split(total_cs: i64, n: usize) -> Vec<i64> {
    let per = total_cs.div_euclid(n as i64);
    let mut v = vec![per; n - 1];
    v.push(total_cs - per * (n as i64 - 1));
    v
}

/// word_durations_from_audio(video, start, end, n_words, audio_stream)
fn word_durations_from_audio(
    video: &str,
    start: f64,
    end: f64,
    n_words: usize,
    audio_stream: i128,
) -> Vec<i64> {
    let total_cs = round_int((end - start) * 100.0).max(1);
    if n_words <= 1 {
        return vec![total_cs];
    }
    let ffmpeg = require_tool("ffmpeg");
    let cmd: Vec<String> = [
        ffmpeg.as_str(),
        "-hide_banner",
        "-loglevel",
        "error",
        "-nostdin",
        "-copyts",
        "-ss",
        &format!("{start:.3}"),
        "-i",
        video,
        "-map",
        &format!("0:a:{audio_stream}"),
        "-t",
        &format!("{:.3}", end - start),
        "-vn",
        "-af",
        &sound_clock(&probe_soft(video), start, true),
        "-ac",
        "1",
        "-ar",
        "8000",
        "-f",
        "s16le",
        "-",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let proc = run_analysis(cmd, false, false);
    let n = proc.raw.len() / 2;
    if proc.code != 0 || n < 800 {
        return even_split(total_cs, n_words);
    }
    let samples: Vec<i64> = proc.raw[..n * 2]
        .chunks(2)
        .map(|c| i64::from(i16::from_le_bytes([c[0], c[1]])))
        .collect();
    let step = 80;
    let mut env = vec![];
    let mut i = 0;
    while i + step <= n {
        let sum: i64 = samples[i..i + step].iter().map(|x| x * x).sum();
        env.push((sum as f64 / step as f64).powf(0.5));
        i += step;
    }
    let mut sorted = env.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let floor = sorted[env.len() / 5];
    let energy: Vec<f64> = env.iter().map(|e| (e - floor).max(0.0)).collect();
    let mut total_e = 0.0;
    for e in &energy {
        total_e += e;
    }
    if total_e <= 0.0 {
        return even_split(total_cs, n_words);
    }
    let mut bounds = vec![];
    let mut acc = 0.0;
    let mut k = 1;
    for (idx, e) in energy.iter().enumerate() {
        acc += e;
        while k < n_words && acc >= total_e * k as f64 / n_words as f64 {
            bounds.push(idx + 1);
            k += 1;
        }
    }
    while bounds.len() < n_words - 1 {
        bounds.push(energy.len());
    }
    let mut prev = 0;
    let mut out: Vec<i64> = vec![];
    for b in bounds {
        out.push(round_int((b - prev) as f64 * 1.0).max(5));
        prev = b;
    }
    let s: i64 = out.iter().sum();
    out.push((total_cs - s).max(5));
    if total_cs < 5 * n_words as i64 {
        let per = total_cs.div_euclid(n_words as i64).max(1);
        let mut v = vec![per; n_words - 1];
        v.push((total_cs - per * (n_words as i64 - 1)).max(1));
        return v;
    }
    let s: i64 = out.iter().sum();
    let scale = total_cs as f64 / s.max(1) as f64;
    let mut out: Vec<i64> = out
        .iter()
        .map(|x| round_int(*x as f64 * scale).max(5))
        .collect();
    let s: i64 = out.iter().sum();
    let last = out.len() - 1;
    out[last] += total_cs - s;
    while out[last] < 1 {
        let mut best = 0;
        for j in 0..last {
            if out[j] > out[best] {
                best = j;
            }
        }
        let take = if out[best] > 5 {
            (out[best] - 5).min(1 - out[last])
        } else {
            0
        };
        if take <= 0 {
            break;
        }
        out[best] -= take;
        out[last] += take;
    }
    out
}

fn shift_words(words: Vec<Cue>, offset: f64) -> Vec<Cue> {
    if offset == 0.0 {
        return words;
    }
    words
        .into_iter()
        .map(|(s, e, w)| (s + offset, e + offset, w))
        .collect()
}

/// re.sub(r"(?<!\\)\{\\[^{}]*\}", "", token)
fn strip_written_overrides(token: &str) -> String {
    let s: Vec<char> = token.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        if s[i] == '{' && (i == 0 || s[i - 1] != '\\') && i + 1 < s.len() && s[i + 1] == '\\' {
            let mut j = i + 2;
            while j < s.len() && s[j] != '{' && s[j] != '}' {
                j += 1;
            }
            if j < s.len() && s[j] == '}' {
                i = j + 1;
                continue;
            }
        }
        out.push(s[i]);
        i += 1;
    }
    out
}

fn karaoke_word(token: &str) -> bool {
    !strip_written_overrides(token)
        .trim_matches('\u{e000}')
        .is_empty()
}

fn line_anchor(
    al: u32,
    play_w: i64,
    play_h: i64,
    margin: i64,
    margin_l: i64,
    margin_r: i64,
) -> (i64, i64) {
    let x = if [1, 4, 7].contains(&al) {
        margin_l
    } else if [3, 6, 9].contains(&al) {
        play_w - margin_r
    } else {
        margin_l + (play_w - margin_l - margin_r).div_euclid(2)
    };
    let y = if [7, 8, 9].contains(&al) {
        margin
    } else if [4, 5, 6].contains(&al) {
        play_h.div_euclid(2)
    } else {
        play_h - margin
    };
    (x, y)
}

fn animate_fx(kind: &str, o: i64, e: i64, dur: i64, anchor: (i64, i64), rise: i64) -> String {
    let Some((fin, fout)) = animate_fade_ms(kind) else {
        return String::new();
    };
    let (x, y2) = anchor;
    let y1 = y2 + rise;
    let whole = o == 0 && e == dur;
    let fade = if whole {
        format!("\\fad({fin},{fout})")
    } else {
        let out_at = dur - fout;
        let alpha = |t: i64| -> i64 {
            let t = t as f64;
            let mut a = 0.0;
            if t < fin as f64 {
                a = 255.0 * (1.0 - t / fin as f64);
            }
            if t > out_at as f64 && fout != 0 {
                a = f64::max(a, 255.0 * (t - out_at as f64) / fout as f64);
            }
            round_int(a.clamp(0.0, 255.0))
        };
        if o >= fin && e <= out_at {
            String::new()
        } else {
            let a1 = alpha(o);
            let t2 = (fin - o).max(0);
            let t3 = t2.max(out_at - o);
            format!(
                "\\fade({a1},{},255,0,{t2},{t3},{})",
                if o > out_at { a1 } else { 0 },
                t3.max(dur - o)
            )
        }
    };
    let tags = match kind {
        "fade" => fade,
        "pop" => {
            let scale = if o == 0 {
                "\\fscx60\\fscy60\\t(0,120,\\fscx110\\fscy110)\\t(120,200,\\fscx100\\fscy100)"
                    .to_string()
            } else if o < 120 {
                let v = round_int(60.0 + 50.0 * o as f64 / 120.0);
                format!(
                    "\\fscx{v}\\fscy{v}\\t(0,{},\\fscx110\\fscy110)\\t({},{},\\fscx100\\fscy100)",
                    120 - o,
                    120 - o,
                    200 - o
                )
            } else if o < 200 {
                let v = round_int(110.0 - 10.0 * (o - 120) as f64 / 80.0);
                format!("\\fscx{v}\\fscy{v}\\t(0,{},\\fscx100\\fscy100)", 200 - o)
            } else {
                String::new()
            };
            fade + &scale
        }
        _ => {
            let mv = if o == 0 {
                format!("\\move({x},{y1},{x},{y2},0,{SLIDE_MS})")
            } else if o < SLIDE_MS {
                format!(
                    "\\move({x},{},{x},{y2},0,{})",
                    round_int(y1 as f64 + (y2 - y1) as f64 * o as f64 / SLIDE_MS as f64),
                    SLIDE_MS - o
                )
            } else {
                format!("\\pos({x},{y2})")
            };
            fade + &mv
        }
    };
    if tags.is_empty() {
        String::new()
    } else {
        format!("{{{tags}}}")
    }
}

fn ass_time(sec: f64) -> String {
    let cs = py_round(sec * 100.0);
    let (h, rem) = (cs.div_euclid(360000), cs.rem_euclid(360000));
    let (m, rem) = (rem.div_euclid(6000), rem.rem_euclid(6000));
    let (s, cs) = (rem.div_euclid(100), rem.rem_euclid(100));
    format!("{h}:{m:02}:{s:02}.{cs:02}")
}

// ---- the run ------------------------------------------------------------------------------------

/// layout_cues()'s answer: the cues, what changed, the held-cue notes, and each cue's own size.
type Layout = (
    Vec<Cue>,
    Map<String, Value>,
    Vec<String>,
    Option<Vec<Option<i64>>>,
);

struct Caption {
    mode: String,
    audio_stream: i128,
    language: Option<String>,
    offset: f64,
    font: String,
    fonts_dir: Option<String>,
    size: i64,
    color: String,
    outline_color: String,
    outline: f64,
    shadow: f64,
    bold: bool,
    position: String,
    margin: i64,
    platform: Option<String>,
    boxed: bool,
    max_lines: i64,
    fit_size: String,
    fit_size_scope: String,
    min_duration: f64,
    wrap: String,
    animate: String,
    /// When the music beats, with --animate beat.
    beats: Vec<f64>,
    karaoke: bool,
    karaoke_style: String,
    highlight_color: String,
    upcoming_color: String,
    karaoke_scale: f64,
    karaoke_timing: String,
    /// How many cues had no word timings of their own.
    estimated: std::cell::Cell<usize>,
    ass: Option<String>,
    size_explicit: bool,
    fit_floor: i64,
    fit_cue_em: Option<Vec<Option<f64>>>,
    fit_cue_size: Option<Vec<i64>>,
    fit_sizes_out: Option<Vec<Option<i64>>>,
    word_timings: Option<Vec<Cue>>,
    /// What is sung in each cue, with --lyrics.
    sung: Option<Vec<sung::Sung>>,
    play_w: i64,
    play_h: i64,
    planned_frame: bool,
    fit_unmeasurable: bool,
    fit_stats: Map<String, Value>,
    caption_stats: Map<String, Value>,
    picture_end: Option<f64>,
}

impl Caption {
    fn platform_frame(&self) -> bool {
        self.platform
            .as_deref()
            .and_then(frame_and_safe)
            .is_some_and(|f| f.0.is_some())
    }

    fn draws_own_ass(&self) -> bool {
        if self.ass.is_some() {
            return false;
        }
        self.animate != "none" || self.karaoke
    }

    fn margins_x(&self, play_w: i64) -> (i64, i64) {
        if play_w == 0 {
            return (0, 0);
        }
        let (l, r) = if self.platform_frame() && self.draws_own_ass() {
            let s = frame_and_safe(self.platform.as_deref().unwrap()).unwrap().1;
            (s.left, s.right)
        } else {
            let b = (1.0 - SAFE_WIDTH_FRACTION) / 2.0;
            (b, b)
        };
        (round_int(l * play_w as f64), round_int(r * play_w as f64))
    }

    fn line_fraction(&self, play_w: i64) -> f64 {
        let mut frac = if play_w == 0 {
            SAFE_WIDTH_FRACTION
        } else {
            let (l, r) = self.margins_x(play_w);
            f64::max(0.05, (play_w - l - r) as f64 / play_w as f64)
        };
        if self.karaoke && self.karaoke_style == "word" {
            frac /= f64::max(1.0, self.karaoke_scale / 100.0);
        }
        frac
    }

    fn max_line_em(&self) -> Option<f64> {
        line_em_for_size(
            self.size as f64,
            self.play_w,
            self.play_h,
            self.line_fraction(self.play_w),
        )
    }

    fn fit_the_size(&mut self, cues: &[Cue]) {
        if self.fit_size == "off" || (self.fit_size == "auto" && self.size_explicit) {
            self.fit_stats.insert("size_used".into(), json!(self.size));
            return;
        }
        if self.fit_unmeasurable || self.mode == "mux" {
            return;
        }
        let texts: Vec<String> = cues.iter().map(|c| strip_markup(&c.2)).collect();
        let requested = self.fit_stats["size_requested"].as_i64().unwrap();
        let fit = fit_size(
            &texts,
            requested,
            self.fit_floor,
            self.max_lines,
            self.play_w,
            self.play_h,
            self.line_fraction(self.play_w),
            &self.wrap,
            self.language.as_deref(),
            &self.fit_size_scope,
        );
        let pct = crate::round_to(fit.size as f64 * 100.0 / ASS_SCRIPT_HEIGHT, 2);
        let exhausted = fit.shrunk > 0 && !fit.fits;
        self.fit_stats.insert("size_used".into(), json!(fit.size));
        self.fit_stats.insert(
            "size_source".into(),
            json!(if self.planned_frame {
                "platform-frame"
            } else {
                "input"
            }),
        );
        self.fit_stats.insert("shrunk".into(), json!(fit.shrunk));
        self.fit_stats
            .insert("fit_exhausted".into(), json!(exhausted));
        self.fit_stats.insert("size_pct_height".into(), json!(pct));
        if fit.size != self.size {
            info(&format!(
                "caption size {} -> {} ASS units ({pct:.1} % of frame height) so {} cue(s) fit --max-lines {}; floor {}",
                self.size, fit.size, fit.shrunk, self.max_lines, self.fit_floor
            ));
            self.size = fit.size;
        } else if exhausted {
            info(&format!(
                "caption size stays {} ASS units: {} cue(s) still need more than {} line(s) at the floor {} and are split (--min-size goes smaller; `|` sets the break yourself)",
                self.size, fit.shrunk, self.max_lines, self.fit_floor
            ));
        }
        if self.fit_size_scope == "cue" {
            let frac = self.line_fraction(self.play_w);
            let per = |i: usize| fit.per_cue.get(i).copied().unwrap_or(fit.size);
            self.fit_cue_em = Some(
                (0..cues.len())
                    .map(|i| line_em_for_size(per(i) as f64, self.play_w, self.play_h, frac))
                    .collect(),
            );
            self.fit_cue_size = Some((0..cues.len()).map(per).collect());
        }
    }

    /// layout_cues(): shifted, wrapped, split and lengthened; the stats of what changed.
    fn layout_cues(&self, cues: &[Cue], max_em: Option<f64>) -> Layout {
        let mut stats = Map::new();
        for k in [
            "shifted",
            "wrapped",
            "split",
            "extended",
            "dropped",
            "rebalanced",
        ] {
            stats.insert(k.into(), json!(0));
        }
        stats.insert("wrap".into(), json!(self.wrap));
        stats.insert("phrase_breaks".into(), json!(0));
        let bump = |stats: &mut Map<String, Value>, k: &str, by: i64| {
            let v = stats.get(k).and_then(Value::as_i64).unwrap_or(0);
            stats.insert(k.into(), json!(v + by));
        };
        let mut staged: Vec<Cue> = vec![];
        let mut staged_sizes: Vec<Option<i64>> = vec![];
        for (idx, (start, end, text)) in cues.iter().enumerate() {
            let (mut start, mut end, mut text) = (*start, *end, text.clone());
            let mut own_em = max_em;
            let mut own_size = None;
            if let Some(per) = &self.fit_cue_em
                && idx < per.len()
            {
                own_em = per[idx];
            }
            if let Some(per) = &self.fit_cue_size
                && idx < per.len()
            {
                own_size = Some(per[idx]);
            }
            if self.offset != 0.0 {
                start += self.offset;
                end += self.offset;
                if end <= 0.0 {
                    bump(&mut stats, "dropped", 1);
                    continue;
                }
                start = start.max(0.0);
                bump(&mut stats, "shifted", 1);
            }
            if let Some(em) = own_em.filter(|e| *e > 0.0) {
                let mut sliced = vec![];
                let plain = strip_markup(&text);
                let (lines, greedy, measured) = wrap_variants(
                    &plain,
                    em,
                    &self.wrap,
                    self.language.as_deref(),
                    &mut sliced,
                );
                let given: Vec<String> = plain
                    .split('\n')
                    .filter(|l| !pystrip(l).is_empty())
                    .map(str::to_string)
                    .collect();
                if lines != given {
                    bump(&mut stats, "wrapped", 1);
                }
                if !sliced.is_empty() {
                    bump(&mut stats, "broken_inside_word", sliced.len() as i64);
                }
                if lines.iter().any(|l| width_em(l) > em) {
                    bump(&mut stats, "overlong", 1);
                }
                if lines != greedy {
                    bump(&mut stats, "rebalanced", 1);
                }
                if self.wrap != "measured" && lines != measured {
                    bump(&mut stats, "phrase_breaks", 1);
                }
                let marked = if plain != text {
                    reinsert_markup(&text, &lines)
                } else {
                    lines.clone()
                };
                let ml = self.max_lines as usize;
                if lines.len() > ml {
                    let chunks: Vec<&[String]> = lines.chunks(ml).collect();
                    let weights: Vec<f64> = chunks
                        .iter()
                        .map(|c| {
                            f64::max(
                                1.0,
                                c.iter().map(|l| l.chars().count()).sum::<usize>() as f64,
                            )
                        })
                        .collect();
                    let mut total_w = 0.0;
                    for w in &weights {
                        total_w += w;
                    }
                    let joined: Vec<String> = marked.chunks(ml).map(|c| c.join("\n")).collect();
                    let pieces = carry_markup(&joined);
                    let mut t = start;
                    for (piece, weight) in pieces.iter().zip(&weights) {
                        let seg = (end - start) * weight / total_w;
                        staged.push((t, end.min(t + seg), piece.clone()));
                        staged_sizes.push(own_size);
                        t += seg;
                    }
                    bump(&mut stats, "split", chunks.len() as i64 - 1);
                    continue;
                }
                text = marked.join("\n");
            }
            staged.push((start, end, text));
            staged_sizes.push(own_size);
        }
        let mut out = vec![];
        let mut held = vec![];
        for i in 0..staged.len() {
            let (start, end, text) = staged[i].clone();
            let mut new_end = end;
            if self.min_duration != 0.0 && end - start < self.min_duration {
                let target = match staged.get(i + 1) {
                    None => start + self.min_duration,
                    Some(nx) => f64::min(start + self.min_duration, nx.0),
                };
                new_end = f64::max(end, target);
            }
            if let Some(pe) = self.picture_end {
                if start < pe && pe < new_end {
                    held.push(format!(
                        "cue {} ends with the picture at {pe:.3} s, not at {new_end:.3} s {}",
                        i + 1,
                        if new_end > end {
                            "(--min-duration)"
                        } else {
                            "(its own end)"
                        }
                    ));
                    new_end = pe;
                } else if start >= pe {
                    new_end = end;
                }
            }
            if new_end > end {
                bump(&mut stats, "extended", 1);
            }
            out.push((start, new_end, text));
        }
        let sizes = self.fit_cue_size.as_ref().map(|_| staged_sizes);
        (out, stats, held, sizes)
    }

    /// lay_out(cues): the one place every cue source goes through.
    fn lay_out(&mut self, cues: &[Cue]) -> (Vec<Cue>, bool) {
        self.fit_the_size(cues);
        let max_em = if self.mode == "mux" {
            None
        } else {
            self.max_line_em()
        };
        let (out, stats, held, sizes) = self.layout_cues(cues, max_em);
        self.fit_sizes_out = sizes;
        let parts: Vec<String> = [
            "shifted",
            "wrapped",
            "rebalanced",
            "phrase_breaks",
            "split",
            "extended",
            "dropped",
            "broken_inside_word",
            "overlong",
        ]
        .iter()
        .filter_map(|k| {
            stats
                .get(*k)
                .and_then(Value::as_i64)
                .filter(|v| *v != 0)
                .map(|v| format!("{v} {k}"))
        })
        .collect();
        if !parts.is_empty() {
            info(&format!("cues: {}", parts.join(", ")));
        }
        if let Some(n) = stats
            .get("broken_inside_word")
            .and_then(Value::as_i64)
            .filter(|n| *n != 0)
        {
            info(&format!(
                "{n} cue line(s) had a word or run with no break point (Thai writes none inside a phrase) that was still wider than the column alone -- it was sliced at the column edge (after its own hyphen when it has one) instead of clipping past the frame; put a space or `|` where the line may break, or use a smaller --size, to avoid the slice"
            ));
        }
        if let Some(n) = stats
            .get("overlong")
            .and_then(Value::as_i64)
            .filter(|n| *n != 0)
        {
            info(&format!(
                "{n} cue line(s) wider than the safe width even after slicing: a single character was wider than the column -- use a smaller --size"
            ));
        }
        for line in &held {
            note(line.clone());
        }
        let changed = stats
            .iter()
            .any(|(k, v)| k != "wrap" && v.as_i64().is_some_and(|x| x != 0))
            || !held.is_empty();
        self.caption_stats = stats;
        for (k, v) in &self.fit_stats {
            self.caption_stats.insert(k.clone(), v.clone());
        }
        (out, changed)
    }

    /// write_ass(cues, path, args, play_w, play_h, video). `gaps`: how much room each cue's emoji
    /// get.
    fn write_ass(
        &self,
        cues: &[Cue],
        gaps: &[Option<i64>],
        path: &str,
        play_w: i64,
        play_h: i64,
        video: Option<&str>,
    ) -> Written {
        let scale = play_h as f64 / 288.0;
        let size = round_int(self.size as f64 * scale);
        let margin = round_int(self.margin as f64 * scale);
        let (margin_l, margin_r) = self.margins_x(play_w);
        let primary = ass_color(
            if self.karaoke {
                &self.highlight_color
            } else {
                &self.color
            },
            0,
        );
        let secondary = ass_color(&self.color, 0);
        let outline = ass_color(&self.outline_color, 0);
        let back = ass_color(&self.outline_color, 0x80);
        let word_style = self.karaoke && self.karaoke_style == "word";
        let word_past = ass_color(&self.color, 0);
        let word_active = ass_color(&self.highlight_color, 0);
        let word_upcoming = ass_color(&self.upcoming_color, 0);
        let word_bord = format!(
            "{:.2}",
            self.outline * scale * (f64::max(1.0, self.karaoke_scale) / 100.0)
        );
        let style_bord = format!("{:.2}", self.outline * scale);
        let word_scale = round_int(self.karaoke_scale);
        let read: Vec<String> = cues.iter().map(|c| strip_markup(&c.2)).collect();
        let header = vec![
            "[Script Info]".to_string(),
            "ScriptType: v4.00+".into(),
            format!("PlayResX: {play_w}"),
            format!("PlayResY: {play_h}"),
            format!("WrapStyle: {}", if word_style || !self.beats.is_empty() { 2 } else { 0 }),
            "ScaledBorderAndShadow: yes".into(),
            "YCbCr Matrix: None".into(),
            String::new(),
            "[V4+ Styles]".into(),
            "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding".into(),
            format!(
                "Style: Default,{},{size},{primary},{secondary},{outline},{back},{},0,0,0,100,100,0,0,{},{:.1},{:.1},{},{margin_l},{margin_r},{margin},{}",
                ass_font_name(&self.font),
                if self.bold { -1 } else { 0 },
                if self.boxed { 3 } else { 1 },
                self.outline * scale,
                self.shadow * scale,
                align(&self.position),
                ass_base_encoding(read.iter().map(String::as_str))
            ),
            String::new(),
            "[Events]".into(),
            "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text".into(),
        ];
        let rise = (30.0 * scale) as i64;
        let mut lines: Vec<String> = vec![];
        let mut set: Vec<String> = vec![];
        for (idx, (start, end, text)) in cues.iter().enumerate() {
            let (start, end) = (*start, *end);
            let gap = emoji_placeholder(gaps[idx].unwrap_or(size) as f64, 0x80, self.boxed);
            let with_gaps = |body: &str| body.replace(EMOJI_SENTINEL, &gap);
            let anchor = line_anchor(
                srt_alignment(text).unwrap_or_else(|| align(&self.position)),
                play_w,
                play_h,
                margin,
                margin_l,
                margin_r,
            );
            let body = ass_escape_markup(text, !self.karaoke);
            let cue_ms = round_int((end - start) * 100.0).max(1) * 10;
            let mut fx = animate_fx(&self.animate, 0, cue_ms, cue_ms, anchor, rise);
            // an emoji drawn as a picture stays where it is, and so do the words around it
            if !text.contains(EMOJI_SENTINEL) {
                fx += &beat::pulse(&self.beats, start, end);
            }
            let mut size_fx = String::new();
            let own = self
                .fit_sizes_out
                .as_ref()
                .and_then(|s| s.get(idx).copied().flatten());
            if let Some(own) = own.filter(|o| *o != 0 && *o != self.size) {
                size_fx = format!("{{\\fs{}}}", round_int(own as f64 * scale));
                fx += &size_fx;
            }
            let sung = self.sung.as_ref().filter(|_| self.karaoke);
            let sung = sung.and_then(|s| s.get(idx));
            if let (Some(sung), true) = (sung, word_style) {
                let look = |letter: &str, how: i8| match how {
                    -1 => format!("{{\\c{word_past}}}{letter}"),
                    0 => format!(
                        "{{\\c{word_active}\\fscx{word_scale}\\fscy{word_scale}\\bord{word_bord}}}{letter}{{\\fscx100\\fscy100\\bord{style_bord}}}"
                    ),
                    _ => format!("{{\\c{word_upcoming}}}{letter}"),
                };
                let steps = sung::steps(&body, (start, end), sung, look);
                set.push(format!("{size_fx}{}", steps.last().map_or(&body, |s| &s.2)));
                for (from, to, text) in &steps {
                    let fx = animate_fx(&self.animate, from * 10, to * 10, cue_ms, anchor, rise);
                    lines.push(format!(
                        "Dialogue: 0,{},{},Default,,0,0,0,,{fx}{size_fx}{}",
                        ass_time(start + *from as f64 / 100.0),
                        ass_time(start + *to as f64 / 100.0),
                        with_gaps(text)
                    ));
                }
                continue;
            }
            if word_style {
                let line_words: Vec<Vec<&str>> = body
                    .split("\\N")
                    .map(|seg| seg.split(' ').filter(|w| !w.is_empty()).collect())
                    .collect();
                let flat: Vec<&str> = line_words.iter().flatten().copied().collect();
                let real_idx: Vec<usize> = flat
                    .iter()
                    .enumerate()
                    .filter(|(_, w)| karaoke_word(w))
                    .map(|(i, _)| i)
                    .collect();
                if real_idx.is_empty() {
                    set.push(format!("{size_fx}{body}"));
                    lines.push(format!(
                        "Dialogue: 0,{},{},Default,,0,0,0,,{fx}{}",
                        ass_time(start),
                        ass_time(end),
                        with_gaps(&body)
                    ));
                    continue;
                }
                let (lead, durs) = self.karaoke_durations(video, start, end, real_idx.len());
                let mut events: Vec<(i64, i64, i64)> = if lead > 0 {
                    vec![(0, lead, -1)]
                } else {
                    vec![]
                };
                let mut acc = lead;
                for (j, d) in durs.iter().enumerate() {
                    events.push((acc, *d, j as i64));
                    acc += d;
                }
                let span_ms = acc * 10;
                let middle = events.len() / 2;
                for (n, (ev_cs, ev_len, j)) in events.into_iter().enumerate() {
                    let w_start = start + ev_cs as f64 / 100.0;
                    let w_end = start + (ev_cs + ev_len) as f64 / 100.0;
                    let mut styled = vec![];
                    let mut flat_pos = 0;
                    for lw in &line_words {
                        let mut sl = vec![];
                        for w in lw {
                            if !karaoke_word(w) {
                                sl.push(w.to_string());
                            } else {
                                let rank =
                                    real_idx.iter().position(|r| *r == flat_pos).unwrap() as i64;
                                if rank < j {
                                    sl.push(format!("{{\\c{word_past}}}{w}"));
                                } else if rank == j {
                                    sl.push(format!(
                                        "{{\\c{word_active}\\fscx{word_scale}\\fscy{word_scale}\\bord{word_bord}}}{w}{{\\fscx100\\fscy100\\bord{style_bord}}}"
                                    ));
                                } else {
                                    sl.push(format!("{{\\c{word_upcoming}}}{w}"));
                                }
                            }
                            flat_pos += 1;
                        }
                        styled.push(sl.join(" "));
                    }
                    let out_body = styled.join("\\N");
                    if n == middle {
                        set.push(format!("{size_fx}{out_body}"));
                    }
                    let out_body = with_gaps(&out_body);
                    let event_fx = animate_fx(
                        &self.animate,
                        ev_cs * 10,
                        (ev_cs + ev_len) * 10,
                        span_ms,
                        anchor,
                        rise,
                    ) + &size_fx;
                    lines.push(format!(
                        "Dialogue: 0,{},{},Default,,0,0,0,,{event_fx}{out_body}",
                        ass_time(w_start),
                        ass_time(w_end)
                    ));
                }
                continue;
            }
            let mut body = body;
            if let Some(sung) = sung {
                body = sung::filling(&body, start, sung);
            } else if self.karaoke {
                let segments: Vec<&str> = body.split("\\N").collect();
                let n_words = segments
                    .iter()
                    .flat_map(|seg| seg.split(' '))
                    .filter(|w| !w.is_empty() && karaoke_word(w))
                    .count();
                let (lead, durs) = self.karaoke_durations(video, start, end, n_words);
                let mut it = durs.into_iter();
                let out: Vec<String> = segments
                    .iter()
                    .map(|seg| {
                        seg.split(' ')
                            .filter(|w| !w.is_empty())
                            .map(|w| {
                                if !karaoke_word(w) {
                                    format!("{{\\kf0}}{w}")
                                } else {
                                    format!("{{\\kf{}}}{w}", it.next().unwrap_or(0))
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .collect();
                body = out.join("\\N");
                if lead > 0 {
                    body = format!("{{\\k{lead}}}{body}");
                }
            }
            set.push(format!("{size_fx}{body}"));
            lines.push(format!(
                "Dialogue: 0,{},{},Default,,0,0,0,,{fx}{}",
                ass_time(start),
                ass_time(end),
                with_gaps(&body)
            ));
        }
        let mut all = header.clone();
        all.extend(lines);
        write_sidecar(path, &format!("\u{feff}{}\n", all.join("\n")));
        Written { head: header, set }
    }

    fn karaoke_durations(
        &self,
        video: Option<&str>,
        start: f64,
        end: f64,
        n_words: usize,
    ) -> (i64, Vec<i64>) {
        let dur_cs = round_int((end - start) * 100.0).max(1);
        if let Some(t) = word_durations_from_timings(
            self.word_timings.as_deref().unwrap_or(&[]),
            start,
            end,
            n_words,
        ) {
            return t;
        }
        self.estimated
            .set(self.estimated.get() + usize::from(n_words > 0));
        if self.karaoke_timing == "energy"
            && let Some(v) = video
        {
            return (
                0,
                word_durations_from_audio(v, start, end, n_words, self.audio_stream),
            );
        }
        let per = dur_cs.div_euclid(n_words.max(1) as i64).max(1);
        (0, vec![per; n_words])
    }
}

/// The subtitle file a run wrote: its head, and what each cue is set by, a sentinel at each gap.
#[derive(Default)]
struct Written {
    head: Vec<String>,
    set: Vec<String>,
}

/// The claim() of every file this run writes: one artifact per path, none existing unasked.
struct Claims {
    claimed: Vec<(String, String)>,
}

impl Claims {
    fn claim(&mut self, items: &[(String, &str)], side_inputs: &[String]) {
        let mut todo: Vec<String> = vec![];
        for (path, owner) in items {
            if path.is_empty() {
                continue;
            }
            let real = realpath(path);
            let mut held = self
                .claimed
                .iter()
                .find(|(r, _)| *r == real)
                .map(|x| x.1.clone());
            if held.is_none() && Path::new(&real).exists() {
                held = self
                    .claimed
                    .iter()
                    .find(|(r, _)| Path::new(r).exists() && same_file(r, &real))
                    .map(|x| x.1.clone());
            }
            match held {
                None => {
                    self.claimed.push((real, owner.to_string()));
                    todo.push(path.clone());
                }
                Some(h) if h != *owner => refuse(
                    "input",
                    "output_path_taken",
                    format!(
                        "{} is named for both the {h} and the {owner} this run writes; give each its own path",
                        repr(path)
                    ),
                    None,
                    json!({"output": path, "other": h}),
                ),
                _ => {}
            }
        }
        crate::runner::refuse_existing_outputs(&todo);
        let inputs: Vec<&str> = side_inputs.iter().map(String::as_str).collect();
        for p in &todo {
            guard_sidecar(p, &inputs, &[]);
        }
    }
}

/// The emoji of the cues, and how they are drawn (plan_emoji).
struct EmojiPlan {
    mode: &'static str,
    count: usize,
    clusters: Vec<String>,
    assets: Option<String>,
    missing: Vec<String>,
    /// The cues with a gap for a picture, by their number.
    held: Vec<(usize, Held)>,
}

impl EmojiPlan {
    /// What a viewer of the result should know about them.
    fn notes(&self, asked: &str) -> Vec<String> {
        let mut out: Vec<String> = match self.mode {
            "mono" => vec![
                "emoji rendered monochrome (no colour path on this ffmpeg; --emoji-assets DIR for colour)".into(),
            ],
            "none" if asked == "none" => {
                vec!["emoji stripped from the drawn text (--emoji none)".into()]
            }
            "none" => vec![
                "emoji left out of the drawn text: nothing here draws them (--emoji auto; the emoji_not_drawn warning says why)".into(),
            ],
            _ => vec![],
        };
        if !self.missing.is_empty() {
            out.push(format!("no PNG asset for {}", self.missing.join(", ")));
        }
        out
    }
}

/// What was asked about emoji, and how much of the font size the letters' em is.
struct EmojiAsked {
    mode: String,
    assets: Option<String>,
    scale: f64,
    max: i128,
    em_share: f64,
}

impl Caption {
    /// plan_emoji(cues): how this run draws the emoji of the cues, and where each picture goes. The
    /// cues come back with a gap in place of each emoji that has a picture, or without their emoji
    /// where none is drawn.
    fn plan_emoji(&mut self, cues: Vec<Cue>, asked: &EmojiAsked) -> (Vec<Cue>, Option<EmojiPlan>) {
        let of = |t: &str| emoji_clusters(&t.chars().collect::<Vec<_>>());
        let mut clusters = vec![];
        for cue in &cues {
            let named = of(&cue.2).into_iter();
            clusters.extend(named.map(|c| emoji::codepoint_name(&c.1)));
        }
        let count = clusters.len();
        if count == 0 {
            return (cues, None);
        }
        clusters.sort();
        clusters.dedup();
        let support = emoji::support(asked.assets.as_deref(), self.fonts_dir.as_deref());
        let boxes = format!(
            "so {count} emoji would come out as empty boxes -- pass --emoji-assets DIR for colour, or --emoji none to leave them out of the drawn text"
        );
        let mut mode = emoji::choose(&asked.mode, &support, &boxes);
        if mode == "mono" && asked.mode == "mono" && support.libass_color == Some(true) {
            mode = "color";
            support.say_in_colour();
        }
        let mut plan = EmojiPlan {
            mode,
            count,
            clusters,
            assets: asked.assets.clone(),
            missing: vec![],
            held: vec![],
        };
        if mode == "none" {
            let why = (asked.mode == "auto").then(|| support.why_none());
            support.say_left_out(count, why);
            let bare = |(s, e, t): Cue| (s, e, emoji::words_only(&t));
            return (cues.into_iter().map(bare).collect(), Some(plan));
        }
        if mode == "mono" {
            support.say_monochrome();
        }
        let (play_w, play_h) = (self.play_w, self.play_h);
        if mode != "png" || play_w == 0 || play_h == 0 {
            return (cues, Some(plan));
        }
        let place = Place::of(self, asked);
        let (fade_in, fade_out) = animate_fade_ms(&self.animate).unwrap_or((0, 0));
        let mut pictures = Pictures::new(asked.assets.as_deref());
        let mut out = vec![];
        for (at, (start, end, text)) in cues.into_iter().enumerate() {
            let lines: Vec<&str> = text.split('\n').collect();
            let own = self.fit_sizes_out.as_ref().and_then(|s| *s.get(at)?);
            let place = place.for_cue(&text, lines.len(), own.unwrap_or(self.size));
            let half = f64::max(0.0, (end - start) / 2.0);
            let fade = |ms: i64| round_to((ms as f64 / 1000.0).min(half), 3);
            let mut held = Held {
                text: String::new(),
                style: "Default".into(),
                pictures: vec![],
                reckoned: vec![],
                side: place.side,
                em: place.size * asked.em_share,
                start,
                end,
                fades: (fade(fade_in), fade(fade_out)),
                slides: None,
                rises: (self.animate == "slide")
                    .then_some((30.0 * play_h as f64 / 288.0, SLIDE_MS as f64 / 1000.0)),
            };
            let mut built = vec![];
            for (i, line) in lines.iter().enumerate() {
                let chars: Vec<char> = line.chars().collect();
                let row = place.row(i, line);
                let (mut kept, mut cursor) = (String::new(), 0);
                for (at, cluster) in emoji_clusters(&chars) {
                    let after = at + cluster.len();
                    let Some(file) = pictures.of(&cluster, place.side) else {
                        let name = emoji::codepoint_name(&cluster);
                        if !plan.missing.contains(&name) {
                            plan.missing.push(name);
                        }
                        kept.extend(&chars[cursor..after]);
                        cursor = after;
                        continue;
                    };
                    held.pictures.push(file);
                    held.reckoned.push(row.picture(&chars, at, after));
                    kept.extend(&chars[cursor..at]);
                    kept.push(EMOJI_SENTINEL);
                    cursor = after;
                }
                kept.extend(&chars[cursor..]);
                built.push(kept);
            }
            if !held.pictures.is_empty() {
                plan.held.push((at, held));
            }
            out.push((start, end, built.join("\n")));
        }
        let laid = plan.held.iter().map(|h| h.1.pictures.len()).sum();
        emoji::refuse_too_many(laid, asked.max);
        support.say_missing(&plan.missing);
        (out, Some(plan))
    }
}

/// Where the lines of a cue are reckoned to go, in pixels of the frame: a plan has nothing better,
/// and a run that could not ask libass falls back on it.
#[derive(Clone, Copy)]
struct Place {
    frame: (f64, f64),
    margins: (f64, f64),
    margin: f64,
    /// The font size, and how an emoji is sized beside it.
    size: f64,
    scale: f64,
    em_share: f64,
    side: i64,
    align: u32,
    lines: usize,
}

impl Place {
    fn of(c: &Caption, asked: &EmojiAsked) -> Self {
        let (w, h) = (c.play_w as f64, c.play_h as f64);
        let (left, right) = c.margins_x(c.play_w);
        Place {
            frame: (w, h),
            margins: (left as f64, right as f64),
            margin: c.margin as f64 * h / 288.0,
            size: 0.0,
            scale: asked.scale,
            em_share: asked.em_share,
            side: 0,
            align: align(&c.position),
            lines: 1,
        }
    }

    /// The same for one cue, which may have its own size and name its own corner ({\anN}).
    fn for_cue(self, text: &str, lines: usize, size: i64) -> Self {
        let size = size as f64 * self.frame.1 / 288.0;
        Place {
            align: srt_alignment(text).unwrap_or(self.align),
            lines,
            size,
            side: emoji::side(size, self.scale, self.em_share),
            ..self
        }
    }

    fn row(&self, i: usize, line: &str) -> Row<'_> {
        let (i, n) = (i as f64, self.lines as f64);
        let (w, h) = self.frame;
        let high = self.size * 1.2;
        let words = strip_markup(line);
        let width = width_em_with(&words, self.scale) * self.size;
        let (left, right) = self.margins;
        Row {
            place: self,
            top: match self.align {
                7..=9 => self.margin + i * high,
                4..=6 => h / 2.0 - (n * high) / 2.0 + i * high,
                _ => h - self.margin - (n - i) * high,
            },
            left: match self.align {
                1 | 4 | 7 => left,
                3 | 6 | 9 => w - right - width,
                _ => left + (w - left - right - width) / 2.0,
            },
            width,
            backwards: BIDI_SCRIPTS.contains(&detect_script(&words, None)),
        }
    }
}

/// One drawn line: where it starts, how long it is, and whether it runs from right to left.
struct Row<'a> {
    place: &'a Place,
    top: f64,
    left: f64,
    width: f64,
    backwards: bool,
}

impl Row<'_> {
    /// Where the picture of the emoji at `chars[at..after]` goes. A tag before it takes no room.
    fn picture(&self, chars: &[char], at: usize, after: usize) -> (f64, f64) {
        let p = self.place;
        let wide = |cs: &[char]| width_em_with(&cs.iter().collect::<String>(), p.scale) * p.size;
        let before: Vec<char> = strip_markup(&chars[..at].iter().collect::<String>())
            .chars()
            .collect();
        let x = if self.backwards {
            let with = [&before[..], &chars[at..after]].concat();
            self.left + self.width - wide(&with)
        } else {
            self.left + wide(&before)
        };
        (x, self.top + (p.size * 1.2 - p.side as f64) / 2.0)
    }
}

/// The text of `--script` or `--lyrics`.
fn read_script(path: &str, option: &str) -> String {
    let text = read_text_or_die(path, option);
    if !text.chars().any(char::is_alphanumeric) {
        die(format!("{option}: there is no text in {path}"));
    }
    text
}

/// The language that a text's script gives away.
fn language_of(text: &str) -> Option<&'static str> {
    let any = |r: std::ops::RangeInclusive<char>| text.chars().any(|c| r.contains(&c));
    match () {
        _ if any('\u{3041}'..='\u{30ff}') => Some("ja"),
        _ if any('\u{ac00}'..='\u{d7a3}') => Some("ko"),
        _ => None,
    }
}

/// The script beside the words that were heard: where they differ it is told. `part`: these are not all of the words
/// of the recording, and that the script has more is no news.
pub fn beside_script(
    path: &str,
    words: &[heard::Word],
    language: &str,
    spoken_only: bool,
    part: bool,
) -> script::Spelled {
    let text = read_script(path, "--script");
    let s = script::spelled(words, &text, language, spoken_only);
    let share = round_to(s.heard, 3);
    if s.heard.max(s.written) < 0.3 {
        die_with(
            "input",
            format!("--script: what is said in the video is not what {path} says"),
            DieOpts {
                hint: Some("give the text that is read out in this video, or drop --script to caption what is heard".into()),
                reason: Some("script_not_said".into()),
                details: Some(json!({"heard": share, "written": round_to(s.written, 3)})),
                ..Default::default()
            },
        );
    }
    let few = |all: Vec<String>| {
        let more = if all.len() > 3 { ", ..." } else { "" };
        format!("{}{more}", all[..all.len().min(3)].join(", "))
    };
    let short = |t: &str| -> String {
        let cut: String = t.chars().take(60).collect();
        format!("\"{cut}{}\"", if cut.len() < t.len() { "..." } else { "" })
    };
    if !s.unsaid.is_empty() && !part {
        note(format!(
            "in the script and not said, so left out: {}",
            few(s.unsaid.iter().map(|t| short(t)).collect())
        ));
    }
    for (shown, what) in [
        (
            true,
            "said and not in the script, so spelled as it was heard",
        ),
        (
            false,
            "short, said and not in the script, so not in the captions",
        ),
    ] {
        let its = s.added.iter().filter(|w| w.shown == shown);
        let its: Vec<String> = its
            .map(|w| format!("{} at {:.1} s", short(&w.text), w.start))
            .collect();
        if !its.is_empty() {
            note(format!("{what}: {}", few(its)));
        }
    }
    // the meaning is at stake: every one of them
    for o in &s.opposite {
        let who = if o.as_heard { "voice" } else { "script" };
        note(format!(
            "the script may say the opposite of what is said at {:.1} s, listen to it: {} in the script, heard as {}; the captions follow the {who}",
            o.start,
            short(&o.script),
            short(&o.heard)
        ));
    }
    s
}

/// The words that were heard, as the script spells them, and what the result says about it.
fn as_written(path: &str, spoken_only: bool, all: Option<&str>, heard: &mut heard::Heard) -> Value {
    let s = beside_script(path, &heard.words, &heard.language, spoken_only, false);
    let share = round_to(s.heard, 3);
    let time = |x: f64| round_to(x, 3);
    let added = s.added.iter();
    let added: Vec<Value> = added
        .map(|w| json!({"start": time(w.start), "end": time(w.end), "text": w.text, "shown": w.shown}))
        .collect();
    let opposite = s.opposite.iter();
    let opposite: Vec<Value> = opposite
        .map(|o| {
            json!({"start": time(o.start), "end": time(o.end), "script": o.script, "heard": o.heard,
            "captions": if o.as_heard { "voice" } else { "script" }})
        })
        .collect();
    if let Some(all) = all {
        let some = |t: &str| (!t.is_empty()).then(|| t.to_string());
        let rows = s.rows.iter().map(|r| {
            json!({"start": time(r.start), "end": time(r.end), "heard": some(&r.heard), "script": some(&r.script),
                "caption": some(&r.caption), "why": r.why})
        });
        // a word in a line: it is read by people too
        let rows: Vec<String> = rows.map(|r| format!("    {r}")).collect();
        let text = format!(
            "{{\n  \"script\": {},\n  \"language\": {},\n  \"words\": [\n{}\n  ]\n}}\n",
            json!(basename(path)),
            json!(heard.language),
            rows.join(",\n")
        );
        crate::analysis::write_sidecar(all, &text);
        info(&format!("wrote {all} ({} words)", s.rows.len()));
    }
    heard.words = s.words;
    let mut out =
        json!({"file": path, "heard": share, "not_said": s.unsaid, "not_in_script": added});
    if let Some(all) = all {
        out["words"] = all.into();
    }
    if !opposite.is_empty() {
        out["opposite"] = opposite.into();
    }
    out
}

#[allow(clippy::needless_range_loop)]
pub fn main() {
    glue_negative_offset();
    let opts = options();
    // the positional is optional (nargs="?")
    let mut a = parse_opts(TOOL, &opts, has_positional(&opts), &[]);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let input: Option<String> = Some(a.input.clone()).filter(|i| !i.is_empty());
    let mode = match a.flag("soft") {
        true => "mux".into(),
        false => a.str("mode").unwrap(),
    };
    let nonempty = |k: &str| a.str(k).filter(|s| !s.is_empty());
    let parts = parts::asked(&a, input.as_deref());

    let brand_path = nonempty("brand");
    let has_brand = brand_path.is_some();
    let brand = load_brand(brand_path.as_deref());
    let bc = brand["colors"].clone();
    let bcap = brand_caption_style(&brand);
    let bget = |k: &str| -> Value {
        if has_brand {
            bcap.get(k).cloned().unwrap_or(Value::Null)
        } else {
            Value::Null
        }
    };
    let stated = &brand["_stated"];
    let states_font = truthy(&stated["font"])
        || [&stated["caption"], &stated["styles"]["caption"]]
            .iter()
            .any(|b| b.is_object() && truthy(&b["font"]));
    let font_explicit = nonempty("font").is_some() || (has_brand && states_font);
    let language = nonempty("language").or_else(|| {
        if has_brand {
            text_of(&brand, &brand["lang"], "lang").filter(|s| !s.is_empty())
        } else {
            None
        }
    });
    let mut boxed = a.flag("box");
    if has_brand && truthy(&bget("box")) && !boxed {
        boxed = true;
    }
    let font = nonempty("font")
        .or_else(|| text_of(&brand, &bget("font"), "caption.font").filter(|s| !s.is_empty()))
        .or_else(|| text_of(&brand, &brand["font"], "font").filter(|s| !s.is_empty()))
        .unwrap_or_else(|| "DejaVu Sans".into());
    let size_flag = a.int("size");
    let size_explicit = size_flag.is_some() || (has_brand && !bget("size").is_null());
    let size: i64 = match size_flag {
        Some(s) => s as i64,
        None if has_brand => match bcap.get("size") {
            None => 24,
            Some(Value::Number(n)) if n.as_i64().is_some() => n.as_i64().unwrap(),
            Some(v) => unusable(
                &brand,
                "caption.size",
                &format!("must be a whole number, got {}", crate::compact(v)),
            ),
        },
        None => 24,
    };
    let pick = |flag: &str, fallback: Value| -> Value {
        match nonempty(flag) {
            Some(s) => json!(s),
            None => fallback,
        }
    };
    let color = color_hex(&pick(
        "color",
        if truthy(&bget("color")) {
            bget("color")
        } else if !bc["text"].is_null() {
            bc["text"].clone()
        } else {
            json!("FFFFFF")
        },
    ));
    let outline_color = color_hex(&pick(
        "outline_color",
        if bc.get("outline").is_some() && !bc["outline"].is_null() {
            bc["outline"].clone()
        } else {
            json!("000000")
        },
    ));
    let outline = match a.float("outline") {
        Some(o) => o,
        None if has_brand => match bcap.get("outline") {
            None => 2.0,
            Some(v) => crate::brand::number_of(&brand, v, "caption.outline"),
        },
        None => 2.0,
    };
    let position = match nonempty("position") {
        Some(p) => p,
        None if has_brand => match bcap.get("position") {
            None => "bottom".into(),
            Some(Value::String(p)) if POSITIONS.contains(&p.as_str()) => p.clone(),
            Some(v) => unusable(
                &brand,
                "caption.position",
                &format!(
                    "must be one of {}, got {}",
                    POSITIONS.join(", "),
                    crate::compact(v)
                ),
            ),
        },
        None => "bottom".into(),
    };
    let platform = resolve(a.str("platform").as_deref());
    let platform_frame = platform
        .as_deref()
        .and_then(frame_and_safe)
        .is_some_and(|f| f.0.is_some());
    let mut margin = a.int("margin").map(|m| m as i64);
    if margin.is_none() && platform_frame {
        let safe = frame_and_safe(platform.as_deref().unwrap()).unwrap().1;
        let edge = if position.starts_with("top") {
            safe.top
        } else {
            safe.bottom
        };
        let m = ass_units(edge);
        margin = Some(m);
        info(&format!(
            "--platform {}: caption margin {m} ASS units ({:.0}% of the frame height, clear of the app's own UI)",
            platform.as_deref().unwrap(),
            edge * 100.0
        ));
    }
    let margin = margin.unwrap_or(30);
    let ass_arg = nonempty("ass");
    let animate_flag = nonempty("animate");
    let karaoke_flag = a.flag("karaoke");
    if ass_arg.is_some() && (animate_flag.as_deref().is_some_and(|x| x != "none") || karaoke_flag) {
        let asked = match animate_flag.as_deref().filter(|x| *x != "none") {
            Some(an) => format!("--animate {an}"),
            None => "--karaoke".into(),
        };
        let first = asked.split(' ').next().unwrap().to_string();
        die_hint(
            format!(
                "{asked} is drawn by the ASS this tool generates from --srt, --text or --transcribe; --ass burns the file as it is, with the animation and karaoke its own tags give it"
            ),
            format!(
                "drop {first}, or pass the cues as --srt/--text and let this tool write the ASS"
            ),
        );
    }
    let motion = has_brand && mode != "mux";
    let animate = match animate_flag {
        Some(x) => x,
        None if motion => match bcap.get("animate") {
            None => "none".into(),
            Some(Value::String(s)) if !s.is_empty() => s.clone(),
            Some(v) if !truthy(v) => "none".into(),
            Some(v) => text_of(&brand, v, "caption.animate").unwrap_or_default(),
        },
        None => "none".into(),
    };
    let karaoke = karaoke_flag || (motion && bcap.get("karaoke").is_some_and(truthy));
    let karaoke_style = a.str("karaoke_style").unwrap();
    let mux = mode == "mux";
    let word = karaoke && karaoke_style == "word";
    let hears = a.flag("transcribe") || nonempty("script").is_some();
    refuse_unread(
        &a,
        &opts,
        &[
            ("default_track", mux, "with --mode mux"),
            ("track_title", mux, "with --mode mux"),
            ("engine", hears, "with --transcribe"),
            ("model", hears, "with --transcribe"),
            ("spoken_only", nonempty("script").is_some(), "with --script"),
            (
                "write_words",
                nonempty("script").or(nonempty("lyrics")).is_some(),
                "with --script or --lyrics",
            ),
            ("karaoke_style", karaoke, "with --karaoke"),
            ("karaoke_timing", karaoke, "with --karaoke"),
            ("highlight_color", karaoke, "with --karaoke"),
            ("karaoke_scale", word, "with --karaoke --karaoke-style word"),
            (
                "upcoming_color",
                word,
                "with --karaoke --karaoke-style word",
            ),
        ],
    );
    let highlight_color = color_hex(&pick(
        "highlight_color",
        if !bc["primary"].is_null() {
            bc["primary"].clone()
        } else {
            json!("FFD200")
        },
    ));
    let upcoming_color = color_hex(&pick(
        "upcoming_color",
        if !bc["upcoming"].is_null() {
            bc["upcoming"].clone()
        } else {
            json!("B4B4B4")
        },
    ));
    let karaoke_scale = a.float("karaoke_scale").unwrap_or(112.0);
    if karaoke_scale <= 0.0 {
        die("--karaoke-scale must be positive");
    }
    let mut bold = a.flag("bold");
    if has_brand && truthy(&bget("bold")) && !bold {
        bold = true;
    }
    let mut fonts_dir = nonempty("fonts_dir");
    let brand_font_file = brand["font_file"]
        .as_str()
        .filter(|f| !f.is_empty())
        .map(str::to_string);
    if has_brand
        && let Some(ff) = &brand_font_file
        && fonts_dir.is_none()
    {
        if mode != "mux" && input.is_some() {
            crate::text::require_font_file(ff, "the --brand file's font_file");
        }
        fonts_dir = Some(crate::py::path_parent(ff));
    }
    let srt_list = a.list("srt");
    let text_arg = nonempty("text");
    let script = nonempty("script");
    let lyrics = nonempty("lyrics");
    if let Some(l) = &lyrics {
        let other = [
            ("--script", script.is_some()),
            ("--transcribe", a.flag("transcribe")),
            ("--srt", !srt_list.is_empty()),
            ("--text", text_arg.is_some()),
            ("--ass", ass_arg.is_some()),
            ("--split, --part or --merge", parts.is_some()),
        ];
        if let Some((o, _)) = other.iter().find(|o| o.1) {
            die_hint(
                format!("--lyrics {l} is timed by what is sung; {o} brings captions of its own"),
                "ffmpeg-skill caption VIDEO --lyrics FILE.txt --karaoke",
            );
        }
        if let Some(e) = [".srt", ".vtt", ".ass", ".lrc"]
            .iter()
            .find(|e| l.to_lowercase().ends_with(**e))
        {
            die_hint(
                format!("--lyrics {l}: a {e} file has its times already; lyrics are plain text"),
                "give the words alone in a .txt file, a line for each line",
            );
        }
    }
    let transcribe = a.flag("transcribe") || script.is_some() || lyrics.is_some();
    if let Some(s) = &script {
        let other = [
            ("--srt", !srt_list.is_empty()),
            ("--text", text_arg.is_some()),
            ("--ass", ass_arg.is_some()),
            ("--split, --part or --merge", parts.is_some()),
        ];
        if let Some((o, _)) = other.iter().find(|o| o.1) {
            die_hint(
                format!("--script {s} is timed by what is heard; {o} brings captions of its own"),
                "ffmpeg-skill caption VIDEO --script FILE.txt",
            );
        }
        if [".srt", ".vtt", ".ass"]
            .iter()
            .any(|e| s.to_lowercase().ends_with(e))
        {
            die_hint(
                format!(
                    "--script {s}: a subtitle file has its times already; a script is plain text"
                ),
                "give it as --srt or --ass",
            );
        }
    }
    let merging = parts.as_ref().is_some_and(|p| p.merge);
    // the cues this run makes itself, from a text or from what is said, or puts together
    let own_cues = transcribe || text_arg.is_some() || merging;
    // a subtitle file and nothing else
    let alone = own_cues && nonempty("output").is_some_and(|o| o.to_lowercase().ends_with(".srt"));
    if srt_list.is_empty() && ass_arg.is_none() && !own_cues && parts.is_none() {
        die_hint(
            "give one of --srt, --ass, --text or --transcribe",
            "--transcribe writes what is said; --srt WORDS.srt takes captions that are there",
        );
    }
    let behind = match alone {
        true if a.str("captions_only").is_some() => die_hint(
            "--captions-only makes a video, and the output is a subtitle file",
            "drop --captions-only, or name a .mov, .webm or .mp4",
        ),
        true => None,
        false => canvas::asked(&a, mux, nonempty("output").as_deref()),
    };
    if behind.is_some() {
        if input.is_none() {
            die_hint(
                "--captions-only takes the size and the length of its clip from a video, and none is given",
                "ffmpeg-skill caption VIDEO --srt FILE --captions-only transparent",
            );
        }
        if parts.as_ref().is_some_and(|p| !p.merge) {
            die_hint(
                "--split and --part write a part of the work down and draw nothing",
                "drop --captions-only here, and give it with --merge",
            );
        }
    }
    let max_lines = a.int("max_lines").unwrap_or(2) as i64;
    let wrap = a.str("wrap").unwrap();
    if mux {
        if ass_arg.is_some() {
            die(
                "--mode mux takes --srt (or --text/--transcribe), not --ass -- ASS carries burn-only styling with no soft-subtitle equivalent; use --mode burn for an ASS file",
            );
        }
        if animate != "none" || karaoke {
            die("--animate/--karaoke render pixels into the picture and require --mode burn");
        }
        if max_lines != 2 || wrap != "phrase" {
            let asked = if max_lines != 2 {
                format!("--max-lines {max_lines}")
            } else {
                format!("--wrap {wrap}")
            };
            let first = asked.split(' ').next().unwrap().to_string();
            die_with(
                "input",
                format!(
                    "{asked} lays out burned captions; --mode mux adds the cues as they are and the player wraps a soft subtitle at the size it draws it"
                ),
                DieOpts {
                    hint: Some(format!("drop {first}, or use --mode burn")),
                    ..Default::default()
                },
            );
        }
    }

    // signed_time_arg(--offset)
    let offset_raw = a.str("offset").unwrap_or_default();
    let offset = crate::decision::signed_time_arg(&offset_raw, "--offset", None);
    if max_lines < 1 {
        die("--max-lines must be at least 1");
    }
    let min_size = a.int("min_size").map(|m| m as i64);
    if let Some(m) = min_size {
        if m < 1 {
            die_with("input", "--min-size must be at least 1", DieOpts::default());
        }
        if m > size {
            die_with(
                "input",
                format!(
                    "--min-size {m} is larger than --size {size}: the floor cannot be above the size it is a floor for"
                ),
                DieOpts::default(),
            );
        }
    }
    let min_duration = a.float("min_duration").unwrap_or(1.0);
    if min_duration < 0.0 {
        die("--min-duration cannot be negative");
    }
    let gap = a.float("gap").unwrap_or(0.0);
    if gap < 0.0 {
        die(format!("--gap must be 0 or more seconds, got {}", g(gap)));
    }
    let audio_stream = a.int("audio_stream").unwrap_or(0);

    let mut meta = Value::Null;
    if let Some(inp) = &input {
        meta = probe(inp, Role::Input);
        if !truthy(&meta["video"]) {
            if lyrics.is_some() {
                die_hint(
                    "input has no video stream",
                    format!(
                        "put a picture to the song first: ffmpeg-skill edit COVER.jpg@0-{} --audio {} -o song.mp4",
                        meta["duration"].as_f64().unwrap_or(180.0).ceil(),
                        crate::py::shell_quote(inp)
                    ),
                );
            }
            die("input has no video stream");
        }
        let n_audio = meta["audio_streams"].as_array().map(Vec::len).unwrap_or(0) as i128;
        if n_audio > 0 && !(0..n_audio).contains(&audio_stream) {
            die(format!(
                "--audio-stream {audio_stream}: input has {n_audio} audio stream(s), 0..{}",
                n_audio - 1
            ));
        }
        if audio_stream != 0 && n_audio == 0 {
            die("--audio-stream needs an input with audio streams");
        }
        if transcribe && n_audio == 0 {
            die_hint(
                match &lyrics {
                    Some(_) => {
                        format!("--lyrics needs a song to follow, and {inp} has no audio stream")
                    }
                    None => format!(
                        "--transcribe needs speech to transcribe, and {inp} has no audio stream"
                    ),
                },
                "pick the file that carries the sound, or write the cues with --text",
            );
        }
        if !mux && !alone && (parts.is_none() || merging) {
            require_filter(
                if ass_arg.is_some() || animate != "none" || karaoke {
                    "ass"
                } else {
                    "subtitles"
                },
                "burning captions",
            );
        }
    }
    let mut beats = vec![];
    // only the captions this run draws itself move
    if animate == "beat" && ass_arg.is_none() && !alone {
        if word {
            die_hint(
                "--animate beat and --karaoke-style word both change the size of the letters",
                "drop --karaoke-style word: the letters fill with colour and swell with the beat",
            );
        }
        match input.as_deref().filter(|_| truthy(&meta["audio"])) {
            Some(inp) if !st().dry_run => beats = beat::beats(inp, audio_stream),
            Some(_) => {}
            None => die_hint(
                "--animate beat goes by the music, and there is no input with sound",
                "--animate pop needs none",
            ),
        }
    }
    let fps_flag = a.rate("fps").map(|r| r.value);
    let fps_for_tc = fps_flag.or_else(|| {
        if meta.is_null() {
            None
        } else {
            meta["video"]["fps"].as_f64()
        }
    });

    let (mut play_w, mut play_h) = (0i64, 0i64);
    if truthy(&meta["video"]) {
        (play_w, play_h) = display_size(&meta["video"]);
    }
    let mut planned_frame = false;
    if (play_w == 0 || play_h == 0) && platform_frame {
        let (w, h) = frame_and_safe(platform.as_deref().unwrap())
            .unwrap()
            .0
            .unwrap();
        (play_w, play_h) = (w, h);
        planned_frame = true;
        info(&format!(
            "[plan] no geometry to measure yet; fitting the caption size against the --platform {} frame ({play_w}x{play_h})",
            platform.as_deref().unwrap()
        ));
    }
    let fit_size_mode = a.str("fit_size").unwrap();
    let fit_floor = min_size.unwrap_or_else(|| ass_units(MIN_CAPTION_FRACTION));
    let mut fit_stats = Map::new();
    fit_stats.insert("fit_size".into(), json!(fit_size_mode));
    fit_stats.insert("size_requested".into(), json!(size));
    fit_stats.insert(
        "size_used".into(),
        if fit_size_mode == "off" || (fit_size_mode == "auto" && size_explicit) {
            json!(size)
        } else {
            Value::Null
        },
    );
    fit_stats.insert("size_floor".into(), json!(fit_floor));
    fit_stats.insert(
        "size_pct_height".into(),
        json!(crate::round_to(size as f64 * 100.0 / ASS_SCRIPT_HEIGHT, 2)),
    );
    fit_stats.insert("shrunk".into(), json!(0));
    fit_stats.insert("fit_scope".into(), json!(a.str("fit_size_scope").unwrap()));
    fit_stats.insert("fit_exhausted".into(), json!(false));
    let mut caption_stats = Map::new();
    for k in [
        "shifted",
        "wrapped",
        "split",
        "extended",
        "dropped",
        "rebalanced",
    ] {
        caption_stats.insert(k.into(), json!(0));
    }
    caption_stats.insert("wrap".into(), json!(wrap));
    caption_stats.insert("phrase_breaks".into(), json!(0));
    for (k, v) in &fit_stats {
        caption_stats.insert(k.clone(), v.clone());
    }
    let picture_end = if meta.is_null() {
        None
    } else {
        Some(
            own_end(&meta["video"])
                .filter(|e| *e != 0.0)
                .unwrap_or(f64::INFINITY)
                - file_origin(&meta),
        )
    };
    let mut c = Caption {
        mode: mode.clone(),
        audio_stream,
        language: language.clone(),
        offset,
        font,
        fonts_dir,
        size,
        color,
        outline_color,
        outline,
        shadow: a.float("shadow").unwrap_or(0.0),
        bold,
        position,
        margin,
        platform: platform.clone(),
        boxed,
        max_lines,
        fit_size: fit_size_mode,
        fit_size_scope: a.str("fit_size_scope").unwrap(),
        min_duration,
        wrap: wrap.clone(),
        animate,
        beats,
        karaoke,
        karaoke_style,
        highlight_color,
        upcoming_color,
        karaoke_scale,
        karaoke_timing: a.str("karaoke_timing").unwrap(),
        estimated: Default::default(),
        ass: ass_arg.clone(),
        size_explicit,
        fit_floor,
        fit_cue_em: None,
        fit_cue_size: None,
        fit_sizes_out: None,
        word_timings: None,
        sung: None,
        play_w,
        play_h,
        planned_frame,
        fit_unmeasurable: play_w == 0 || play_h == 0,
        fit_stats,
        caption_stats,
        picture_end,
    };

    let mut srt_tracks: Vec<(String, Option<String>)> =
        srt_list.iter().map(|t| split_srt_lang(t)).collect();
    let mut tagged_by_language = false;
    if mux && srt_tracks.len() == 1 && srt_tracks[0].1.is_none() && language.is_some() {
        srt_tracks[0].1 = language.clone();
        tagged_by_language = true;
    }
    if mux && srt_tracks.is_empty() {
        refuse_bad_lang_tag(language.as_deref(), "--language");
    } else {
        crate::text::refuse_bad_lang(language.as_deref(), "--language");
    }
    if !srt_tracks.is_empty() && !mux && srt_tracks.len() > 1 {
        die_with(
            "input",
            "burning renders pixels; only one language can be in the picture -- burn one and mux the rest (ffmpeg-skill caption OUT --mode mux --srt en.srt:en --srt ja.srt:ja)",
            DieOpts::default(),
        );
    }
    let seen_langs: Vec<String> = srt_tracks.iter().filter_map(|t| t.1.clone()).collect();
    for lang in &seen_langs {
        if !lang_token(lang) {
            die_with(
                "input",
                format!(
                    "{}: '{lang}' is not a language code (two or three letters, optionally with a region, e.g. en, ja, pt-BR)",
                    if tagged_by_language {
                        "--language"
                    } else {
                        "--srt"
                    }
                ),
                DieOpts::default(),
            );
        }
    }
    let mut dups: Vec<String> = seen_langs
        .iter()
        .filter(|l| seen_langs.iter().filter(|m| m == l).count() > 1)
        .cloned()
        .collect();
    dups.sort();
    dups.dedup();
    if !dups.is_empty() {
        die_with(
            "input",
            format!(
                "--srt: two tracks tagged '{}' -- a player cannot tell them apart; give each track its own code (and --track-title to name them)",
                dups.join(", ")
            ),
            DieOpts::default(),
        );
    }
    let titles = a.list("track_title");
    if !titles.is_empty() && titles.len() > srt_tracks.len().max(1) {
        die_with(
            "input",
            format!(
                "--track-title given {} times for {} --srt file(s)",
                titles.len(),
                srt_tracks.len()
            ),
            DieOpts::default(),
        );
    }
    let srt_first = srt_tracks.first().map(|t| t.0.clone());
    let missing: Vec<(usize, String)> = srt_tracks
        .iter()
        .enumerate()
        .filter(|(i, (p, _))| *i > 0 && !exists(p))
        .map(|(i, (p, _))| (i, p.clone()))
        .collect();
    if !missing.is_empty() && !st().dry_run {
        let names: Vec<String> = missing.iter().map(|m| m.1.clone()).collect();
        die_with(
            "input",
            format!(
                "{} SRT file(s) not found: {}",
                missing.len(),
                names.join(", ")
            ),
            DieOpts {
                extra: vec![(
                    "problems".into(),
                    json!(
                        missing
                            .iter()
                            .map(|(i, p)| json!({"index": i, "path": p, "reason": "missing"}))
                            .collect::<Vec<_>>()
                    ),
                )],
                ..Default::default()
            },
        );
    }
    if offset != 0.0 && mux {
        for (p, _) in &srt_tracks {
            if exists(p) && !parse_srt(p).iter().any(|(_, e, _)| e + offset > 0.0) {
                die_with(
                    "input",
                    format!(
                        "--offset {} moves every cue of {p} before 0: the track would be empty",
                        plus_g(offset)
                    ),
                    DieOpts::default(),
                );
            }
        }
    }
    let mut srt_path = srt_first.clone();
    let (model, engine) = (nonempty("model"), nonempty("engine"));
    let ask = heard::Ask {
        may_be_silent: false,
        stream: audio_stream,
        language: language.as_deref(),
        model: model.as_deref(),
        engine: engine.as_deref(),
        fillers: false,
        within: None,
        names: &[],
        otherwise: "write the cues by hand with --text",
    };
    let mut merged = None;
    if let (Some(p), Some(inp)) = (&parts, &input) {
        let video = parts::Video {
            path: inp,
            seconds: meta["duration"].as_f64().unwrap_or(0.0),
            sound: truthy(&meta["audio"]),
            stream: audio_stream,
        };
        if !p.merge {
            parts::split(p, &c, &video, srt_first.as_deref(), &ask);
        }
        merged = Some(parts::merge(p, &video));
    }

    let mut claims = Claims { claimed: vec![] };
    let side_inputs = |text: &Option<String>, ass: &Option<String>| -> Vec<String> {
        let mut v: Vec<Option<String>> = vec![
            input.clone(),
            text.clone(),
            ass.clone(),
            brand_path.clone(),
            brand_font_file.clone(),
            script.clone(),
            lyrics.clone(),
            brand["logo"].as_str().map(str::to_string),
        ];
        v.extend(srt_tracks.iter().map(|t| Some(t.0.clone())));
        v.into_iter().flatten().filter(|q| !q.is_empty()).collect()
    };
    let output_flag = nonempty("output");
    let own_name = |i: &str| match &behind {
        Some(b) => default_output_ext(i, "captions", b.ext()),
        None => default_output(i, "captioned"),
    };
    let planned_out = output_flag
        .clone()
        .or_else(|| input.as_ref().map(|i| own_name(i)));
    let write_srt_flag = nonempty("write_srt");
    let write_ass_flag = nonempty("write_ass");
    let write_words = nonempty("write_words");
    let mut up_front: Vec<(String, &str)> = vec![];
    if transcribe && input.is_none() {
        die("--transcribe needs the input video");
    }
    if alone {
        up_front.push((output_flag.clone().unwrap(), "SRT"));
    } else if transcribe || merging {
        up_front.push((
            write_srt_flag.clone().unwrap_or_else(|| {
                format!("{}.srt", splitext_root(planned_out.as_deref().unwrap()))
            }),
            "SRT",
        ));
    } else if let Some(t) = &text_arg {
        let p = match (&write_srt_flag, &input) {
            (Some(w), _) => w.clone(),
            (None, Some(_)) => format!("{}.srt", splitext_root(planned_out.as_deref().unwrap())),
            (None, None) => format!("{}.srt", splitext_root(t)),
        };
        up_front.push((p, "SRT"));
    }
    if let Some(inp) = input.as_ref().filter(|_| !alone) {
        let po = planned_out.clone().unwrap();
        if (c.animate != "none" || c.karaoke) && ass_arg.is_none() {
            up_front.push((
                write_ass_flag
                    .clone()
                    .unwrap_or_else(|| format!("{}.ass", splitext_root(&po))),
                "ASS",
            ));
        }
        if let Some(ass) = &ass_arg
            && offset != 0.0
            && exists(ass)
        {
            up_front.push((format!("{}_offset.ass", splitext_root(&po)), "offset ASS"));
        }
        if same_file(&po, inp) {
            refuse_output_is_input(
                &po,
                std::slice::from_ref(inp),
                "the captioned video would replace the source",
            );
        }
        up_front.push((po, "video"));
    }
    if let Some(all) = &write_words {
        up_front.push((all.clone(), "JSON"));
    }
    claims.claim(&up_front, &side_inputs(&text_arg, &ass_arg));

    let dry = st().dry_run;
    let mut cues: Vec<Cue> = vec![];
    let mut transcription = None;
    let mut script_facts = None;
    if transcribe {
        let inp = input.as_deref().unwrap();
        let path = up_front[0].0.clone();
        if dry {
            if let Some(path) = &script {
                read_script(path, "--script");
            }
            match &lyrics {
                Some(path) => {
                    read_script(path, "--lyrics");
                    crate::lyrics::needed();
                }
                None => drop(heard::listener(&ask)),
            }
            info(&format!(
                "[dry-run] would transcribe {inp} and write {path}"
            ));
        } else if let Some(file) = &lyrics {
            let text = read_script(file, "--lyrics");
            let song = crate::lyrics::follow(inp, c.audio_stream, &text, file);
            if let Some(l) = language_of(&text) {
                c.language.get_or_insert(l.into());
            }
            let lines = sung::cues(&song);
            cues = c.lay_out(&lines).0;
            let room = sung::Room {
                offset,
                gone: sung::gone(&lines, offset),
                least: min_duration,
                until: c.picture_end.unwrap_or(f64::INFINITY),
            };
            c.sung = Some(sung::timed(
                &mut cues,
                c.fit_sizes_out.as_mut(),
                &song,
                room,
            ));
            if cues.is_empty() {
                die_with(
                    "input",
                    format!(
                        "--offset {} moves every line of {file} before 0: none would be left",
                        plus_g(offset)
                    ),
                    DieOpts::default(),
                );
            }
            write_srt(&cues, &path);
            info(&format!("wrote {path} ({} cues)", cues.len()));
            if let Some(all) = &write_words {
                write_sidecar(all, &format!("{}\n", song.all()));
            }
            let facts = song.facts();
            let doubtful = facts["doubtful"].as_array().map_or(0, Vec::len);
            if doubtful > 0 {
                note(format!(
                    "{doubtful} of {} lines may be at a wrong time (lyrics.doubtful names them): look at these before you publish",
                    song.lines.len()
                ));
            }
            transcription = Some(
                json!({"engine": "ffmpeg-skill", "model": crate::lyrics::MODEL,
                "language": c.language, "lyrics": facts}),
            );
        } else {
            let mut heard = heard::words(inp, &ask);
            if let Some(path) = &script {
                script_facts = Some(as_written(
                    path,
                    a.flag("spoken_only"),
                    write_words.as_deref(),
                    &mut heard,
                ));
            }
            let widest = c.max_line_em().filter(|_| !mux).unwrap_or(26.0);
            let made = heard.cues(widest, c.max_lines as usize, width_em);
            c.language.get_or_insert(heard.language.clone());
            let timed = heard.words.iter().flat_map(script::apart).collect();
            c.word_timings = Some(shift_words(timed, offset));
            cues = c.lay_out(&made).0;
            write_srt(&cues, &path);
            info(&format!("wrote {path} ({} cues)", cues.len()));
            transcription = Some(heard.facts());
            if let (Some(t), Some(f)) = (&mut transcription, script_facts.take()) {
                t["script"] = f;
            }
        }
        srt_path = Some(path);
    } else if let Some(m) = &merged {
        let path = up_front[0].0.clone();
        c.language.get_or_insert(m.language.clone());
        cues = c.lay_out(&m.cues).0;
        if !dry {
            write_srt(&cues, &path);
        }
        info(&format!("wrote {path} ({} cues)", cues.len()));
        srt_path = Some(path);
    } else if let Some(t) = &text_arg {
        let video = &meta["video"];
        let parsed = parse_text_cues(
            t,
            a.float("auto_seconds").unwrap_or(3.0),
            gap,
            fps_for_tc,
            video["fps"].as_f64(),
            truthy(&video["variable_frame_rate_suspected"]),
        );
        let (laid, _) = c.lay_out(&parsed);
        cues = laid;
        if cues.is_empty() {
            die_with(
                "input",
                format!(
                    "--offset {} moves every cue of {t} before 0: no cue would be left",
                    plus_g(offset)
                ),
                DieOpts::default(),
            );
        }
        let path = up_front[0].0.clone();
        srt_path = Some(path.clone());
        if !dry {
            write_srt(&cues, &path);
        }
        let tc = match fps_for_tc.filter(|f| *f != 0.0) {
            Some(f) => format!(
                ", {}-{} @ {}fps",
                fmt_smpte_time(cues[0].0, f),
                fmt_smpte_time(cues[cues.len() - 1].1, f),
                g(f)
            ),
            None => String::new(),
        };
        info(&format!("wrote {path} ({} cues{tc})", cues.len()));
    }
    if let Some(path) = srt_path
        .as_deref()
        .filter(|_| own_cues && (alone || input.is_none()))
    {
        // the cues are not drawn on anything
        let mut doc: Vec<(String, Value)> =
            vec![("caption".into(), Value::Object(c.caption_stats.clone()))];
        doc.extend(transcription.map(|t| ("transcription".into(), t)));
        doc.extend(merged.map(|m| ("parts".into(), m.facts)));
        doc.push(("unverified".into(), json!([])));
        emit(path, doc);
        crate::state::leave();
    }
    let Some(inp) = input.clone() else {
        die("input video is required unless you only use --text/--write-srt");
    };
    let output = output_flag.clone().unwrap_or_else(|| own_name(&inp));

    let mut planned_cues: Option<Vec<Cue>> = None;
    let mut side_notes: Vec<String> = vec![];
    let mut ass_counts: Vec<(String, Value)> = vec![];
    let ass_sample_path = ass_arg.clone();
    if let (Some(srt), false) = (&srt_first, own_cues)
        && exists(srt_path.as_deref().unwrap_or(""))
    {
        let parsed = parse_srt(srt_path.as_deref().unwrap());
        let (adjusted, changed) = c.lay_out(&parsed);
        let normalised_only = !changed && !srt_timings_shared_grammar(srt_path.as_deref().unwrap());
        if changed || normalised_only {
            let new_srt = format!("{}_adjusted.srt", splitext_root(&output));
            claims.claim(
                &[(new_srt.clone(), "adjusted SRT")],
                &side_inputs(&text_arg, &c.ass),
            );
            let from = basename(srt_path.as_deref().unwrap());
            if dry {
                info(&format!(
                    "[dry-run] would write {new_srt} ({} cues, adjusted from {from})",
                    adjusted.len()
                ));
            } else {
                write_srt(&adjusted, &new_srt);
                info(&format!(
                    "wrote {new_srt} ({} cues, adjusted from {from})",
                    adjusted.len()
                ));
            }
            srt_path = Some(new_srt.clone());
            planned_cues = Some(adjusted);
            let why = if changed {
                "--offset/--max-lines/--min-duration"
            } else {
                "its timings rewritten as hh:mm:ss,mmm, which ffmpeg reads as this tool does"
            };
            side_notes.push(format!(
                "the {} subtitles are {new_srt}, the adjusted copy of {} this run writes ({why}){}",
                if mux { "muxed" } else { "burned" },
                basename(srt),
                if dry {
                    "; re-run this command without --dry-run to produce it"
                } else {
                    ""
                }
            ));
        }
    }
    if let Some(ass) = &ass_arg
        && offset != 0.0
        && exists(ass)
    {
        let shifted = format!("{}_offset.ass", splitext_root(&output));
        let (text, n, unshifted) = shift_ass_text(&read_ass(ass), offset);
        if dry {
            info(&format!(
                "[dry-run] would write {shifted} ({n} cues shifted by {} s)",
                plus_g(offset)
            ));
        } else {
            write_sidecar(&shifted, &format!("\u{feff}{text}"));
            info(&format!(
                "wrote {shifted} ({n} cues shifted by {} s)",
                plus_g(offset)
            ));
        }
        ass_counts.push(("ass_shifted".into(), json!(n)));
        ass_counts.push(("ass_unshifted".into(), json!(unshifted)));
        if unshifted != 0 {
            warn(
                &format!(
                    "{unshifted} Dialogue line(s) in {ass} have timestamps that could not be read, so they were not shifted by {} s (copied as they were)",
                    plus_g(offset)
                ),
                "ass_lines_unshifted",
                vec![
                    ("path", json!(ass)),
                    ("count", json!(unshifted)),
                    ("offset", json!(offset)),
                ],
            );
        }
        c.ass = Some(shifted.clone());
        side_notes.push(format!(
            "the burned subtitles are {shifted}, the offset copy of {} this run writes{}",
            basename(ass),
            if dry {
                "; re-run this command without --dry-run to produce it"
            } else {
                ""
            }
        ));
    }
    let planned_only = dry && planned_cues.is_some();
    let planned_ass = dry && c.ass.is_some() && c.ass != ass_sample_path;

    if mux {
        let sp = srt_path.clone().unwrap_or_default();
        if sp.is_empty() || (!exists(&sp) && !planned_only && !(dry && own_cues)) {
            die(format!("SRT file {}: {sp}", absent_word(&sp)));
        }
        let codec = mux_subtitle_codec(&output);
        let out_ext = crate::py::path_suffix(&output)
            .to_lowercase()
            .trim_start_matches('.')
            .to_string();
        if out_ext == "webm" {
            let vcodec = meta["video"]["codec"].as_str();
            let streams = meta["audio_streams"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let acodec = if (audio_stream as usize) < streams.len() {
                streams[audio_stream as usize]["codec"]
                    .as_str()
                    .map(str::to_string)
            } else {
                None
            };
            let mut bad: Vec<String> = vec![];
            if let Some(v) = vcodec.filter(|v| !v.is_empty())
                && !["vp8", "vp9", "av1"].contains(&v)
            {
                bad.push(v.to_string());
            }
            if let Some(ac) = acodec.filter(|v| !v.is_empty())
                && !["opus", "vorbis"].contains(&ac.as_str())
            {
                bad.push(ac);
            }
            if !bad.is_empty() {
                die_with(
                    "input",
                    format!(
                        "--mode mux copies the picture and the sound, and a .webm holds only VP8/VP9/AV1 video and Opus/Vorbis audio; {inp} carries {}",
                        bad.join(" and ")
                    ),
                    DieOpts {
                        hint: Some("write .mkv (any codec) or .mp4 instead, or re-encode first with ffmpeg-skill export".into()),
                        ..Default::default()
                    },
                );
            }
        }
        let details = crate::probe::subtitles(&meta);
        let existing_subs = details.len();
        let detail = |i: usize| details.get(i).cloned().unwrap_or(json!({}));
        let existing_codecs: Vec<String> = (0..existing_subs)
            .map(|i| detail(i)["codec"].as_str().unwrap_or("").to_string())
            .collect();
        let mut unheld: Vec<String> = existing_codecs
            .iter()
            .filter(|c| !subtitle_container_holds(c, &out_ext))
            .map(|c| {
                if c.is_empty() {
                    "unknown".into()
                } else {
                    c.clone()
                }
            })
            .collect();
        unheld.sort();
        unheld.dedup();
        if !unheld.is_empty() {
            die_with(
                "input",
                format!(
                    "{inp} already carries a subtitle track ({}) that a .{out_ext} file cannot hold, and --mode mux keeps every existing track",
                    unheld.join(", ")
                ),
                DieOpts {
                    hint: Some("write .mkv, which holds any subtitle codec".into()),
                    ..Default::default()
                },
            );
        }
        let existing_out: Vec<&str> = existing_codecs
            .iter()
            .map(|c| subtitle_codec_for(c, &out_ext))
            .collect();
        let mut added: Vec<(String, Option<String>)> = vec![(
            sp.clone(),
            srt_tracks
                .first()
                .map(|t| t.1.clone())
                .unwrap_or(language.clone()),
        )];
        added.extend(srt_tracks.iter().skip(1).cloned());
        for (path, _) in added.iter().skip(1) {
            if !exists(path) && !dry {
                die(format!("SRT file {}: {path}", absent_word(path)));
            }
        }
        for n in 1..added.len() {
            let (path, lang) = added[n].clone();
            let pending = !exists(&path);
            if pending && offset == 0.0 {
                continue;
            }
            let copy = format!("{}_track{n}.srt", splitext_root(&output));
            if offset != 0.0 {
                claims.claim(
                    &[(copy.clone(), &format!("shifted SRT {n}"))],
                    &side_inputs(&text_arg, &c.ass),
                );
                if !pending && !dry {
                    let moved: Vec<Cue> = parse_srt(&path)
                        .into_iter()
                        .filter(|(_, e, _)| e + offset > 0.0)
                        .map(|(s, e, t)| ((s + offset).max(0.0), e + offset, t))
                        .collect();
                    write_srt(&moved, &copy);
                    info(&format!(
                        "wrote {copy} ({} cues of {} shifted by {} s)",
                        moved.len(),
                        basename(&path),
                        plus_g(offset)
                    ));
                }
                side_notes.push(format!(
                    "subtitle track {n} is {copy}, a copy of {} shifted by --offset {} s like the first track{}",
                    basename(&path),
                    plus_g(offset),
                    if dry {
                        "; re-run this command without --dry-run to produce it"
                    } else {
                        ""
                    }
                ));
                added[n] = (copy, lang);
            } else if !srt_timings_shared_grammar(&path) {
                claims.claim(
                    &[(copy.clone(), &format!("normalised SRT {n}"))],
                    &side_inputs(&text_arg, &c.ass),
                );
                if !dry {
                    write_srt(&parse_srt(&path), &copy);
                    info(&format!(
                        "wrote {copy} (timings of {} rewritten as hh:mm:ss,mmm)",
                        basename(&path)
                    ));
                }
                side_notes.push(format!(
                    "subtitle track {n} is {copy}, a copy of {} with its timings rewritten as hh:mm:ss,mmm, which ffmpeg reads as this tool does",
                    basename(&path)
                ));
                added[n] = (copy, lang);
            }
        }
        if added.len() > 1 && c.caption_stats.get("extended").is_some_and(truthy) {
            side_notes.push(format!(
                "--min-duration lengthened cues of the first --srt only: the other {} added track(s) keep the cue lengths of their own files",
                added.len() - 1
            ));
        }
        let mp4_family = [".mp4", ".m4v", ".mov"]
            .contains(&crate::py::path_suffix(&output).to_lowercase().as_str());
        let mut dropped_titles: Vec<String> = vec![];
        let mut notes = side_notes.clone();
        let mut maps: Vec<String> = vec!["-map".into(), "0:v:0".into()];
        let mut cmd = ffmpeg_base();
        cmd.extend(["-i".into(), inp.clone()]);
        for (path, _) in &added {
            cmd.extend(["-i".into(), path.clone()]);
        }
        let has_audio = truthy(&meta["audio"]);
        if has_audio {
            maps.extend(["-map".into(), format!("0:a:{audio_stream}")]);
        }
        if existing_subs != 0 {
            maps.extend(["-map".into(), "0:s?".into()]);
            maps.extend(carried_stream_maps(Some(&inp), &output, false, true));
        }
        for n in 0..added.len() {
            maps.extend(["-map".into(), format!("{}:0", n + 1)]);
        }
        cmd.extend(maps);
        cmd.extend(["-c:v".into(), "copy".into()]);
        if has_audio {
            cmd.extend(["-c:a".into(), "copy".into()]);
        }
        if mp4_family {
            cmd.extend(["-movflags".into(), "+faststart".into()]);
        }
        for (i, eo) in existing_out.iter().enumerate() {
            cmd.extend([format!("-c:s:{i}"), eo.to_string()]);
        }
        let mut tracks: Vec<Value> = vec![];
        let mut converted: Vec<String> = vec![];
        let default_track = nonempty("default_track");
        let new_default = default_track.as_ref().is_some_and(|d| {
            added.iter().any(|(_, l)| {
                l.as_ref()
                    .is_some_and(|l| !l.is_empty() && l.to_lowercase() == d.to_lowercase())
            })
        });
        for i in 0..existing_subs {
            let d = detail(i);
            let written = if existing_out[i] == "copy" {
                d["codec"].clone()
            } else {
                json!(existing_out[i])
            };
            if existing_out[i] != "copy" {
                converted.push(format!(
                    "{} -> {}",
                    crate::py::py_str(&d["codec"]),
                    existing_out[i]
                ));
            }
            let kept_default = truthy(&d["default"]) && !new_default;
            if new_default && truthy(&d["default"]) {
                cmd.extend([format!("-disposition:s:{i}"), "-default".into()]);
            }
            tracks.push(json!({"index": i, "file": null, "language": d["language"], "title": d["title"], "codec": written,
                "default": kept_default, "cues": null, "kept_from_input": true}));
        }
        for (n, (path, lang)) in added.iter().enumerate() {
            let idx = existing_subs + n;
            cmd.extend([format!("-c:s:{idx}"), codec.into()]);
            let stored = lang
                .as_ref()
                .filter(|l| !l.is_empty())
                .map(|l| container_language(l, &output));
            if let Some(s) = stored.as_ref().filter(|s| !s.is_empty()) {
                cmd.extend([format!("-metadata:s:s:{idx}"), format!("language={s}")]);
            }
            let mut title = track_title_for(lang.as_deref(), titles.get(n).map(String::as_str));
            if let Some(t) = title.clone().filter(|t| !t.is_empty()) {
                if !mp4_family {
                    cmd.extend([format!("-metadata:s:s:{idx}"), format!("title={t}")]);
                } else {
                    dropped_titles.push(t);
                    title = None;
                }
            }
            let is_default = default_track.as_ref().is_some_and(|d| {
                lang.as_ref()
                    .is_some_and(|l| !l.is_empty() && l.to_lowercase() == d.to_lowercase())
            });
            cmd.extend([
                format!("-disposition:s:{idx}"),
                if is_default { "default" } else { "0" }.into(),
            ]);
            let cues_n = if exists(path) { count_srt(path) } else { None };
            tracks.push(json!({"index": idx, "file": path, "language": stored, "title": title, "codec": codec,
                "default": is_default, "cues": cues_n, "kept_from_input": false}));
        }
        if let Some(d) = &default_track
            && !new_default
        {
            die_with(
                "input",
                format!("--default-track {d}: no --srt was tagged with that language"),
                DieOpts::default(),
            );
        }
        if mp4_family && !tracks.is_empty() && !tracks.iter().any(|t| truthy(&t["default"])) {
            tracks[0]["default"] = json!(true);
            let lang = tracks[0]["language"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("track 0")
                .to_string();
            notes.push(format!(
                "an MPEG-4 container always enables its first subtitle track, so {lang} is marked default even though none was asked for; .mkv is the container that can leave every track off"
            ));
        }
        cmd.push(output.clone());
        let total = existing_subs + added.len();
        if total > 2 && mp4_family {
            notes.push(format!(
                "{total} subtitle tracks in an MPEG-4 container: the tracks are all there, but many players only ever show the first -- write to .mkv for a deliverable a viewer can actually switch"
            ));
        }
        if !converted.is_empty() {
            notes.push(format!(
                "the input's own subtitle track(s) were converted to the .{out_ext} container's text format ({}): their text and timing are kept, styling a format cannot carry is not",
                converted.join(", ")
            ));
        }
        if !dropped_titles.is_empty() {
            notes.push(format!(
                "an MPEG-4 container has no per-track title this tool can write back ({} would be dropped), so the tracks are reported with no title; .mkv keeps the names",
                dropped_titles.join(", ")
            ));
        }
        if mp4_family
            && tracks.iter().any(|t| {
                !truthy(&t["kept_from_input"])
                    && t["language"]
                        .as_str()
                        .is_some_and(|l| !l.is_empty() && l.chars().count() != 3)
            })
        {
            notes.push("MPEG-4 stores the language as a three-letter ISO-639-2 code and drops anything else; a code this tool has no conversion for was passed through as given and may not survive".into());
        }
        run_ffmpeg(cmd, true);
        let result = probe(&output, Role::Output);
        if let Some(written) = result["subtitle_streams"].as_array()
            && written.len() == tracks.len()
        {
            for (t, d) in tracks.iter_mut().zip(written) {
                t["language"] = d["language"].clone();
                if truthy(&t["kept_from_input"]) {
                    t["title"] = d["title"].clone();
                }
            }
        }
        info(&format!(
            "wrote {output} ({}, mux, {} subtitle track(s) added, codec {codec})",
            fmt_secs(result["duration"].as_f64()),
            added.len()
        ));
        let mut extra: Vec<(String, Value)> = vec![
            ("tracks".into(), json!(tracks)),
            ("subtitle_tracks".into(), json!(total)),
        ];
        if !notes.is_empty() {
            extra.push(("notes".into(), json!(notes)));
        }
        extra.extend(transcription.map(|t| ("transcription".into(), t)));
        extra.extend(merged.map(|m| ("parts".into(), m.facts)));
        emit(&output, extra);
        return;
    }

    // a font that covers the text, before anything is rendered
    let sample = if let Some(asp) = &ass_sample_path {
        if exists(asp) {
            parse_ass_dialogue(asp)
        } else {
            String::new()
        }
    } else if own_cues {
        cues.iter()
            .map(|c| c.2.clone())
            .collect::<Vec<_>>()
            .join("\n")
    } else if let Some(pc) = &planned_cues {
        pc.iter()
            .map(|c| c.2.clone())
            .collect::<Vec<_>>()
            .join("\n")
    } else if exists(srt_path.as_deref().unwrap_or("")) {
        parse_srt(srt_path.as_deref().unwrap())
            .iter()
            .map(|c| c.2.clone())
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        String::new()
    };
    let (_, script_face) = script_font_for_text(
        &sample,
        &Asked {
            lang: c.language.as_deref(),
            font: Some(&c.font),
            explicit: font_explicit,
            bold: c.bold,
            fonts_dir: c.fonts_dir.as_deref(),
            ..Default::default()
        },
    );
    let font_used = if ass_sample_path.is_some() {
        let dir = script_face.as_ref().map(|f| crate::runner::dirname(&f.0));
        json!({"asked": null, "file": null, "family": null, "how": "ass_styles",
            "fonts_dir": c.fonts_dir.clone().or(dir), "substituted": null})
    } else if script_face.is_some() || c.fonts_dir.is_none() {
        let choice = libass_font_choice(&ass_font_name(&c.font), None, &script_face, c.bold);
        record_font_choice(&choice);
        choice
    } else {
        let fd = c.fonts_dir.clone().unwrap();
        let asked = ass_font_name(&c.font);
        let (face, found) = fonts_dir_face(&fd, &asked, c.bold);
        match found {
            Some(false) => note(format!(
                "font: no outline face in {fd} is named '{asked}'; libass may pick a directory face through a fontconfig alias, so the face is not established"
            )),
            None => note(format!(
                "font: whether {fd} holds a face named '{asked}' could not be read (fc-scan unavailable or incomplete metadata); font_used reports it as asked"
            )),
            Some(true) if face.is_none() => note(format!(
                "font: {fd} holds '{asked}' only in other styles than the one asked ({}, upright); libass picks among those and the installed faces of the family, so font_used names no file (not measured)",
                if c.bold { "bold" } else { "regular" }
            )),
            _ => {}
        }
        let substituted = if face.is_some() {
            json!(false)
        } else {
            Value::Null
        };
        json!({"asked": asked, "file": face, "family": asked, "how": "fonts_dir", "fonts_dir": fd, "substituted": substituted})
    };

    if let Some((file, family)) = script_face {
        c.font = family;
        c.fonts_dir
            .get_or_insert_with(|| crate::runner::dirname(&file));
    }

    // decided once, on the cues the burn will use: libass cannot place a picture, so the text keeps
    // a gap for it and the picture is laid over
    let src_cues: Vec<Cue> = if ass_sample_path.is_some() {
        vec![]
    } else if own_cues {
        cues.clone()
    } else if let Some(pc) = &planned_cues {
        pc.clone()
    } else if exists(srt_path.as_deref().unwrap_or("")) {
        parse_srt(srt_path.as_deref().unwrap())
    } else {
        vec![]
    };
    let braces = ass_sample_path.is_none() && src_cues.iter().any(|c| hidden_braces(&c.2));
    let (mut emoji_cues, mut emoji_plan) = (None, None);
    if src_cues.iter().any(|c| has_emoji(&c.2)) {
        let assets = nonempty("emoji_assets");
        let asked = EmojiAsked {
            mode: a.str("emoji").unwrap(),
            assets: resolve_emoji_assets(assets.as_deref(), has_brand.then_some(&brand)),
            scale: a.float("emoji_scale").unwrap_or(1.0),
            max: a.int("emoji_max").unwrap_or(60),
            em_share: emoji::em_share(font_used["file"].as_str()),
        };
        let (cues, plan) = c.plan_emoji(src_cues, &asked);
        (emoji_cues, emoji_plan) = (Some(cues), plan);
    }
    // a gap for a picture and a line without its emoji are both another text than the file's
    let mut force_ass = emoji_plan
        .as_ref()
        .is_some_and(|p| !p.held.is_empty() || p.mode == "none");
    // any letter of such a script, not the text's main one: a Thai word in a Japanese cue
    let complex = script_in_text(&sample, |s| SHAPING_SCRIPTS.contains(&s)).is_some();
    if transcribe && dry && language.is_none() {
        side_notes.push("the words are not known yet: in Thai, Hindi or another script that needs complex shaping they are burned through a generated ASS with shaping=complex (name the language with --lang and the plan shows it)".into());
    }
    // a plan knows only the language it is told: the scripts' own codes, and Marathi, Nepali,
    // Sanskrit (Devanagari) and Assamese (Bengali)
    let tag = language.as_deref().unwrap_or("").to_lowercase();
    let spoken = tag.split(['-', '_']).next().unwrap_or("");
    let shaped = SHAPING_SCRIPTS.contains(&spoken) || ["mr", "ne", "sa", "as"].contains(&spoken);
    let complex = complex || transcribe && shaped;
    if ass_sample_path.is_none()
        && !force_ass
        && c.animate == "none"
        && !c.karaoke
        && (braces || complex)
    {
        force_ass = true;
        side_notes.push(
            if braces {
                "the cues hold text in braces, which a plain SRT burn does not draw ({...} is an override block to libass), so they were drawn through the generated ASS, braces included"
            } else {
                "the cues are in a script libass shapes only with harfbuzz, which subtitles= does not do, so they were drawn through the generated ASS with shaping=complex"
            }
            .into(),
        );
    }
    let mut generated_ass = false;
    let mut cues_for_ass: Vec<Cue> = vec![];
    let mut written = Written::default();
    if (c.animate != "none" || c.karaoke || force_ass) && ass_sample_path.is_none() {
        cues_for_ass = if let Some(with_gaps) = emoji_cues {
            with_gaps
        } else if own_cues {
            cues.clone()
        } else if let Some(pc) = &planned_cues {
            pc.clone()
        } else {
            parse_srt(srt_path.as_deref().unwrap_or(""))
        };
        if c.karaoke && c.sung.is_none() && c.word_timings.as_ref().is_none_or(|w| w.is_empty()) {
            let src = if srt_first.is_some() && !own_cues {
                srt_first.clone()
            } else {
                srt_path.clone()
            };
            c.word_timings = Some(shift_words(whisper_word_timings(src.as_deref()), offset));
        }
        let ass_path = write_ass_flag
            .clone()
            .unwrap_or_else(|| format!("{}.ass", splitext_root(&output)));
        require_filter("ass", "burning captions"); // before the sidecar is written, not after
        claims.claim(
            &[(ass_path.clone(), "ASS")],
            &side_inputs(&text_arg, &c.ass),
        );
        let (w, h) = display_size(&meta["video"]);
        if !dry {
            let video = truthy(&meta["audio"]).then_some(inp.as_str());
            // each emoji's gap, by its cue
            let mut gaps = vec![None; cues_for_ass.len()];
            for (at, h) in emoji_plan.iter().flat_map(|p| &p.held) {
                gaps[*at] = Some(h.side);
            }
            written = c.write_ass(&cues_for_ass, &gaps, &ass_path, w, h, video);
        }
        // a dry run lays no word out: with no word timings at all every cue will be an estimate
        let guessed = match c.estimated.get() {
            _ if lyrics.is_some() => 0,
            0 if c.word_timings.as_ref().is_none_or(|w| w.is_empty()) => cues_for_ass.len(),
            n => n,
        };
        if c.karaoke && guessed > 0 {
            note(format!(
                "karaoke: the highlight timing of {guessed} of {} cues is an estimate ({}): the transcript has no word timings for them",
                cues_for_ass.len(),
                if c.karaoke_timing == "energy" && truthy(&meta["audio"]) {
                    "shared out by the sound's energy"
                } else {
                    "an even share of the cue for each word"
                }
            ));
        }
        info(&format!(
            "wrote {ass_path} ({} cues, animate={}, karaoke={})",
            cues_for_ass.len(),
            c.animate,
            if c.karaoke { "yes" } else { "no" }
        ));
        c.ass = Some(ass_path);
        generated_ass = true;
    }
    if !generated_ass && c.caption_stats.get("fit_scope") == Some(&json!("cue")) {
        if c.ass.is_some() {
            c.caption_stats.insert("fit_scope".into(), Value::Null);
            side_notes.push("--fit-size-scope cue was not applied: the --ass file sets its own sizes, which this tool does not read or change".into());
        } else {
            c.caption_stats.insert("fit_scope".into(), json!("file"));
            side_notes.push("--fit-size-scope cue applies on the generated-ASS route (--animate, --karaoke, emoji overlays); this burn draws every cue at one size (size_used), so the fit is file-scoped".into());
        }
    }
    if let Some(ass) = &c.ass
        && !generated_ass
        && !exists(ass)
        && !planned_ass
    {
        die(format!("ASS file {}: {ass}", absent_word(ass)));
    }
    let duration = meta["duration"].as_f64();
    let burn_cues: Option<Vec<Cue>> = if generated_ass {
        Some(cues_for_ass.clone())
    } else if c.ass.is_some() && !exists(ass_sample_path.as_deref().unwrap_or("")) {
        None
    } else if let Some(ass) = c.ass.clone() {
        let (parsed, malformed) = if planned_ass {
            let (p, m) = parse_ass_cues(ass_sample_path.as_deref().unwrap());
            (
                p.into_iter()
                    .map(|(s, e, t)| (s + offset, e + offset, t))
                    .collect(),
                m,
            )
        } else {
            parse_ass_cues(&ass)
        };
        ass_counts.push(("ass_malformed".into(), json!(malformed)));
        if malformed != 0 {
            let asp = ass_sample_path.clone().unwrap();
            warn(
                &format!(
                    "{malformed} Dialogue line(s) in {asp} could not be read (too few fields or an unreadable start/end) and are not counted as cues"
                ),
                "ass_lines_malformed",
                vec![("path", json!(asp)), ("count", json!(malformed))],
            );
        }
        if parsed.is_empty() {
            die_with(
                "input",
                format!(
                    "no Dialogue lines found in {} -- nothing would be drawn",
                    ass_sample_path.as_deref().unwrap()
                ),
                DieOpts::default(),
            );
        }
        Some(parsed)
    } else if let Some(pc) = &planned_cues {
        Some(pc.clone())
    } else if own_cues {
        (!cues.is_empty()).then(|| cues.clone())
    } else if exists(srt_path.as_deref().unwrap_or("")) {
        Some(parse_srt(srt_path.as_deref().unwrap()))
    } else {
        None
    };
    if let Some(bc) = burn_cues.as_ref().filter(|b| !b.is_empty()) {
        let (burned, outside) = count_visible_cues(bc, duration);
        if burned == 0 && outside == 0 {
            die_with(
                "input",
                "every cue is blank -- nothing would be drawn",
                DieOpts::default(),
            );
        }
        let d = duration.unwrap_or(0.0);
        if burned == 0 {
            let first = bc
                .iter()
                .filter(|c| cue_text_visible(&c.2))
                .map(|c| c.0)
                .fold(f64::INFINITY, f64::min);
            die_with(
                "input",
                format!(
                    "no cue falls inside the video (0\u{2013}{d:.1} s); first cue starts at {first:.1} s -- check --offset or the cue file"
                ),
                DieOpts::default(),
            );
        }
        if outside != 0 {
            let msg = format!(
                "{outside} cue(s) fall outside the video (0\u{2013}{d:.1} s) and are not drawn"
            );
            warn(
                &msg,
                "cues_outside_video",
                vec![("count", json!(outside)), ("duration", json!(d))],
            );
            side_notes.push(msg);
        }
        c.caption_stats.insert("cues_burned".into(), json!(burned));
        c.caption_stats
            .insert("cues_outside".into(), json!(outside));
    }
    require_filter(
        if c.ass.is_some() { "ass" } else { "subtitles" },
        "burning captions",
    );
    let mut vf = if let Some(ass) = &c.ass {
        // asked for by name: libass's own choice leaves a build's marks where they fall
        let shaping = if complex { ":shaping=complex" } else { "" };
        let mut v = format!("ass=filename={}{shaping}", escape_filter_path(ass));
        if let Some(fd) = &c.fonts_dir {
            v += &format!(":fontsdir={}", escape_filter_path(fd));
        }
        v
    } else {
        let sp = srt_path.clone().unwrap_or_default();
        if sp.is_empty() || (!exists(&sp) && !planned_only && !(dry && own_cues)) {
            die(format!("SRT file {}: {sp}", absent_word(&sp)));
        }
        let mut style = vec![
            format!("FontName={}", ass_font_name(&c.font)),
            format!("FontSize={}", c.size),
            format!("PrimaryColour={}", ass_color(&c.color, 0)),
            format!("OutlineColour={}", ass_color(&c.outline_color, 0)),
            format!("BackColour={}", ass_color(&c.outline_color, 0x80)),
            format!("BorderStyle={}", if c.boxed { 3 } else { 1 }),
            format!("Outline={}", g(c.outline)),
            format!("Shadow={}", g(c.shadow)),
            format!("Bold={}", if c.bold { -1 } else { 0 }),
            format!("Alignment={}", force_style_align(&c.position)),
            format!("MarginV={}", c.margin),
        ];
        let read: Vec<String> = burn_cues
            .iter()
            .flatten()
            .map(|c| strip_markup(&c.2))
            .collect();
        if ass_base_encoding(read.iter().map(String::as_str)) == -1 {
            style.push("Encoding=-1".into());
        }
        let force = style.join(",").replace('\\', "\\\\").replace('\'', "\\'");
        let mut v = format!(
            "subtitles=filename={}:force_style='{force}'",
            escape_filter_path(&sp)
        );
        if let Some(fd) = &c.fonts_dir {
            v += &format!(":fontsdir={}", escape_filter_path(fd));
        }
        v
    };
    let film = meta;
    let canvas = behind.map(|b| {
        let end = c.picture_end.filter(|e| e.is_finite() && *e > 0.0);
        let long = end.unwrap_or_else(|| {
            crate::analysis::input_length(&film, input.as_deref().unwrap_or_default())
        });
        canvas::Canvas::new(b, &film, long)
    });
    let meta = canvas.as_ref().map_or(&film, |k| &k.meta);
    let clear = canvas.as_ref().and_then(|k| k.behind.line());
    if clear.is_some() {
        vf += ":alpha=1";
        vf += canvas.as_ref().map_or("", |k| k.straight());
    } else if generated_ass || c.ass.is_none() {
        let mut colours = vec![c.color.as_str(), c.outline_color.as_str()];
        if c.karaoke {
            colours.extend([c.highlight_color.as_str(), c.upcoming_color.as_str()]);
        }
        vf = drawn_chain(&vf, meta, &colours, "null");
    }
    let sq = square_pixels(&meta["video"]);
    if !sq.is_empty() {
        vf = format!("{sq},{vf}");
        if let Some(n) = square_pixels_note(&meta["video"], "the input") {
            side_notes.push(n);
        }
    }
    let mut cmd = ffmpeg_base();
    match &canvas {
        Some(k) => cmd.extend(k.input()),
        None => cmd.extend(["-i".into(), inp.clone()]),
    }
    let mut held: Vec<Held> = vec![];
    if let Some(p) = &mut emoji_plan {
        for (at, mut h) in p.held.drain(..) {
            h.text = written.set.get(at).cloned().unwrap_or_default();
            held.push(h);
        }
    }
    let layers = emoji::laid(
        &held,
        &Script {
            head: &written.head,
            frame: (c.play_w, c.play_h),
            fonts_dir: c.fonts_dir.as_deref(),
            shaping: complex,
        },
    );
    let (laid, pictures) = emoji::filter_chain(
        &layers,
        &Onto {
            base: "vsub",
            out: "vout",
            first_input: 1,
            to_yuv: &clear.map_or_else(|| rgb_chain_to_bt709(meta, "yuva420p"), |_| String::new()),
            base_chain: &clear.map_or_else(|| layer_base_chain(meta), |_| String::new()),
            overlay_opts: &clear.map_or_else(|| overlay_format(meta), |_| ":format=gbrp".into()),
        },
    );
    let finish = canvas
        .as_ref()
        .map(|k| k.finish())
        .filter(|f| !f.is_empty());
    if laid.is_empty() {
        if let Some(f) = &finish {
            vf += &format!(",{f}");
        }
        cmd.extend([
            "-map".into(),
            "0:v:0".into(),
            "-vf".into(),
            with_cfr(&vf, meta, None),
        ]);
    } else {
        cmd.extend(pictures.into_iter().flatten());
        let mut graph = format!("[0:v]{vf}[vsub];{}", laid.join(";"));
        let out = match &finish {
            Some(f) => {
                graph += &format!(";[vout]{f}[vclear]");
                "[vclear]"
            }
            None => "[vout]",
        };
        cmd.extend([
            "-filter_complex".into(),
            cfr_at_input(&graph, meta, None, "[0:v]", None),
            "-map".into(),
            out.into(),
        ]);
    }
    let has_audio = truthy(&meta["audio"]);
    if has_audio {
        cmd.extend(["-map".into(), format!("0:a:{audio_stream}")]);
    }
    match clear {
        Some(l) => {
            crate::gpu::note_alpha(l.name);
            cmd.extend(l.video_args());
            cmd.extend(crate::alpha::tag_args(meta));
        }
        None => cmd.extend(video_args(meta, crf, &preset)),
    }
    if let Some(k) = &canvas {
        cmd.extend(["-frames:v".into(), k.frames.to_string()]);
    }
    cmd.extend(cfr_args(meta, None));
    if has_audio {
        cmd.extend(kept_audio_args(meta, &output, audio_stream));
    } else {
        cmd.push("-an".into());
    }
    cmd.push(output.clone());
    let unchanged = !c.caption_stats.get("dropped").is_some_and(truthy)
        && !c.caption_stats.get("split").is_some_and(truthy)
        && emoji_plan.as_ref().is_none_or(|p| p.mode != "none")
        && !transcribe;
    c.caption_stats
        .insert("text_unchanged".into(), json!(unchanged));
    if unchanged {
        info(
            "caption text unchanged: the cues were burned exactly as given (line breaks, timing and type size only)",
        );
    }
    let mut cap = c.caption_stats.clone();
    for (k, v) in ass_counts {
        cap.insert(k, v);
    }
    st().recipe_extra
        .insert("caption".into(), Value::Object(cap.clone()));
    run_ffmpeg(cmd.clone(), true);
    let result = probe(&output, Role::Output);
    info(&format!(
        "wrote {output} ({})",
        fmt_secs(result["duration"].as_f64())
    ));
    if let Some(plan) = &emoji_plan {
        side_notes.extend(plan.notes(&a.str("emoji").unwrap()));
    }
    let mut extra: Vec<(String, Value)> = vec![];
    if !side_notes.is_empty() {
        extra.push(("notes".into(), json!(side_notes)));
    }
    extra.push(("caption".into(), Value::Object(cap)));
    extra.push(("font_used".into(), font_used));
    if !dry {
        let times = sample_cues(burn_cues.as_deref().unwrap_or(&[]), duration);
        extra.push((
            "placement".into(),
            measure_placement(&cmd, meta, &result["video"], &times),
        ));
    }
    if let Some(k) = &canvas {
        extra.push(("captions_only".into(), k.facts()));
        k.check(&output, &mut extra);
    }
    if let Some(facts) = transcription {
        extra.push(("transcription".into(), facts));
    }
    if let Some(m) = merged {
        extra.push(("parts".into(), m.facts));
    }
    if let Some(plan) = emoji_plan {
        extra.push((
            "emoji".into(),
            json!({
                "mode": plan.mode,
                "count": plan.count,
                "clusters": plan.clusters,
                "assets": plan.assets,
                "missing": plan.missing,
                "overlays": layers.len(),
            }),
        ));
    }
    emit(&output, extra);
}
