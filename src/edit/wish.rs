//! What somebody wants to be different about a video, read from the call. A wish has every name that
//! people and models reach for, so a call written from memory works, and a value is read as it is
//! usually written: `1:30`, `720p`, `9:16`, `+6dB`, `2MB`.

use editing::edit::{Old, ranges, time};
use editing::places::Safe;
use editing::places::{FRAMES, Place, place};
use editing::style::Ink;
use ffskill::args::{Opt, Parsed, Ty, Val, common_of, opt, parse_many};
use ffskill::decision::Rate;
use ffskill::state::{DieOpts, die_with};

/// How a picture goes into a frame of another shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    /// It fills the frame and what is over is cut off.
    Crop,
    /// All of it is shown, with black at two sides, or with its own picture blurred there.
    Bars,
    Blur,
    Stretch,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Size {
    Exact(u32, u32),
    /// The shorter side: 720p is 1280x720 lying down and 720x1280 standing.
    Short(u32),
    Width(u32),
    Height(u32),
    Part(f64),
}

/// Where letters stand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    /// At a side of the frame's free space or between two: 0 is left and the top, 1 right and the bottom.
    Side(f64, f64),
    /// Their middle at a point, in parts of the frame.
    Point(f64, f64),
    /// Their upper left corner, in pixels.
    Corner(f64, f64),
}

impl At {
    /// How wide and high a block may be to stay in the picture where it is wanted, in pixels; `least` where next to
    /// nothing is left.
    pub fn room(self, (fw, fh): (f64, f64), edges: &Safe, least: f64) -> (f64, f64) {
        let free = (
            (1.0 - edges.left - edges.right) * fw,
            (1.0 - edges.top - edges.bottom) * fh,
        );
        let (wide, high) = match self {
            At::Side(..) => free,
            At::Point(a, b) => (2.0 * a.min(1.0 - a) * fw, 2.0 * b.min(1.0 - b) * fh),
            At::Corner(a, b) => (fw - a, fh - b),
        };
        (wide.max(least).min(free.0), high.max(least).min(free.1))
    }
    /// The upper left corner of a block, in pixels: its size and the frame's, and what the frame's edges keep free.
    pub fn corner(
        self,
        (wide, tall): (f64, f64),
        (fw, fh): (f64, f64),
        edges: &Safe,
    ) -> (f64, f64) {
        match self {
            // from one side of the free space to the other
            At::Side(a, b) => (
                edges.left * fw + a * ((1.0 - edges.left - edges.right) * fw - wide),
                edges.top * fh + b * ((1.0 - edges.top - edges.bottom) * fh - tall),
            ),
            At::Point(a, b) => (a * fw - wide / 2.0, b * fh - tall / 2.0),
            At::Corner(a, b) if a >= fw || b >= fh => ffskill::state::die_hint(
                format!("--text-at {a},{b} is outside the picture, which is {fw}x{fh}"),
                "--text-at 50%,80%, or bottom-left",
            ),
            At::Corner(a, b) => (a, b),
        }
    }
}

/// What is to stay in view when the picture's shape changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Focus {
    /// In parts of the picture, across and down, where they are said.
    Part(Option<f64>, Option<f64>),
    /// A point of the picture in its pixels.
    Point(f64, f64),
}

/// Where the captions go. Nothing said is the picture.
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    Picture,
    /// A track of the file that whoever watches turns on.
    Track,
    File(String),
}

/// What is seen of the picture for a while, from and to on the clock of what is made.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// As it was said, for the answer.
    pub said: String,
    pub see: See,
    pub from: f64,
    pub to: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum See {
    At(Focus),
    /// The face, wherever it goes.
    Face,
    /// All of it, with bars or what --fit says.
    All,
}

/// Letters somebody wants on the picture, from and to on the clock of what is made.
#[derive(Clone, Debug, PartialEq)]
pub struct Letters {
    pub text: String,
    pub from: f64,
    pub to: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LetterSize {
    Pixels(f64),
    /// Of the picture's height.
    Part(f64),
}

/// One file of the call and the stretches of it to use; none is all of it.
#[derive(Clone, Debug)]
pub struct Input {
    pub path: String,
    pub only: Vec<(f64, f64)>,
}

impl Input {
    fn exists(&self) -> bool {
        std::path::Path::new(&self.path).exists()
    }
}

#[derive(Clone, Debug)]
pub struct Wish {
    pub inputs: Vec<Input>,
    pub output: Option<String>,
    /// Stretches of a single input, resolved against its length later.
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub long: Option<f64>,
    pub last: Option<f64>,
    pub cut: Vec<(f64, f64)>,
    pub no_pauses: bool,
    pub keep_moving: bool,
    /// Stretches that stay whole, silent or not.
    pub protect: Vec<(f64, f64)>,
    pub no_ums: bool,
    /// The silence at both ends goes.
    pub trim: bool,
    /// Seconds in which one piece melts into the next.
    pub crossfade: f64,
    pub speed: f64,
    pub size: Option<Size>,
    pub shape: Option<(u32, u32)>,
    pub fit: Option<Fit>,
    pub centre: bool,
    pub focus: Option<Focus>,
    pub views: Vec<View>,
    pub speaker_plan: Option<String>,
    /// Clockwise, in degrees: 0, 90, 180 or 270.
    pub turn: u32,
    pub mirror: (bool, bool),
    pub fps: Option<Rate>,
    pub gray: bool,
    /// Added to the brightness (0 is as it was), and times the contrast and the colour (1 is).
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub captions: Option<String>,
    pub caption_source: bool,
    pub caption_clock_explicit: bool,
    /// More files of captions: each becomes a track of its own.
    pub more_captions: Vec<String>,
    pub captions_to: Vec<To>,
    /// Subtitles that are in the picture already.
    pub old_captions: Old,
    pub title: Option<String>,
    pub letters: Vec<Letters>,
    pub letters_at: Option<At>,
    pub letters_ink: Ink,
    pub letters_size: Option<LetterSize>,
    /// The title and the letters go from top to bottom.
    pub downwards: bool,
    pub logo: Option<String>,
    /// What a green or blue screen is replaced with.
    pub behind: Option<String>,
    pub logo_at: String,
    /// How wide the logo is, as a part of the frame's width.
    pub logo_size: Option<f64>,
    pub fade: (f64, f64),
    pub mute: bool,
    pub gain: f64,
    /// Louder or quieter by so many dB for a while, on the clock of what is made.
    pub gains: Vec<(f64, f64, f64)>,
    pub lufs: Option<f64>,
    pub audio: Option<String>,
    pub music: Option<String>,
    /// Hum and steady noise go.
    pub clean: bool,
    /// Seconds the sound comes later; earlier below 0.
    pub delay: f64,
    /// Where each begins, on the clock of what is made, and its name.
    pub chapters: Vec<(f64, String)>,
    /// The file they were read from.
    pub chapters_file: Option<String>,
    pub tags: Vec<(String, String)>,
    pub no_tags: bool,
    pub place: Option<&'static Place>,
    pub most_bytes: Option<f64>,
    pub at: Option<f64>,
    pub crf: Option<i64>,
    pub preset: Option<String>,
    /// A smaller file, by a lower quality that is still good.
    pub smaller: bool,
    /// What to make when no output is named.
    pub ext: Option<String>,
}

impl Wish {
    /// The captions are drawn into the picture.
    pub fn burned(&self) -> bool {
        self.captions.is_some()
            && (self.captions_to.is_empty() || self.captions_to.contains(&To::Picture))
    }
    /// The captions are a track of the file.
    pub fn tracked(&self) -> bool {
        self.captions.is_some() && self.captions_to.contains(&To::Track)
    }
    /// The colours change, all of them alike.
    pub fn lit(&self) -> bool {
        (self.brightness, self.contrast, self.saturation) != (0.0, 1.0, 1.0)
    }
}

pub const TOOL: &str = "edit";

/// What follows a wish's name: nothing, a value, or one each time it is said.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Takes {
    No,
    One,
    Many,
}
use Takes::{Many, No, One};

const CORNERS: [&str; 5] = [
    "top-left",
    "top-right",
    "bottom-left",
    "bottom-right",
    "center",
];

/// Every wish: its names, the key it is kept under, whether a value follows, and what `--help` says.
#[rustfmt::skip]
pub const WISHES: &[(&[&str], &str, Takes, &str)] = &[
    (&["-o", "--output", "--out"], "output", One, "the file to write; its extension says what it is (listed below)"),
    (&["--from", "--start", "--ss", "-ss", "--begin"], "from", One, "where to begin: 12.5, 1:30"),
    (&["--to", "--end", "-to"], "to", One, "where to end"),
    (&["--duration", "--seconds", "--length", "-t"], "long", One, "how long it may be, from the beginning"),
    (&["--first"], "first", One, "only the first seconds"),
    (&["--last"], "last", One, "only the last seconds"),
    (&["--only", "--keep"], "only", One, "only these stretches, one after the other: 1:00-1:20,2:30-2:45"),
    (&["--cut", "--remove"], "cut", One, "without these stretches: 12-15,40-41.5"),
    (&["--no-pauses", "--cut-pauses", "--remove-pauses", "--no-silence", "--remove-silence", "--cut-silence"], "no_pauses", No, "take the pauses in the talking out"),
    (&["--keep-moving"], "keep_moving", No, "with --no-pauses: leave those in which the picture changes, as after a click on a screen recording"),
    (&["--protect"], "protect", One, "with --no-pauses, --no-ums or --trim: these stretches stay whole, silent or not, as a screen that hangs: 0:12-0:20"),
    (&["--no-ums", "--cut-ums", "--remove-ums", "--no-fillers", "--remove-fillers", "--no-filler-words"], "no_ums", No, "take every um and uh in the talking out (needs setup speech)"),
    (&["--trim", "--trim-silence", "--trim-ends"], "trim", No, "take the silence at the beginning and at the end off"),
    (&["--crossfade", "--cross-fade", "--xfade", "--dissolve"], "crossfade", One, "each piece melts into the next for so many seconds, its sound too"),
    (&["--speed", "--tempo"], "speed", One, "2 plays twice as fast, 0.5 half as fast; voices keep their pitch"),
    (&["--size", "--scale", "--resize", "--resolution", "-s"], "size", One, "1280x720, 720p, 50%"),
    (&["--width"], "width", One, "this wide, as high as its shape makes it"),
    (&["--height"], "height", One, "this high, as wide as its shape makes it"),
    (&["--frame", "--aspect", "--ratio", "--shape", "--crop"], "frame", One, "another shape: 9:16, 1:1, 4:5, 16:9, vertical, square. The frame follows a face where there is one"),
    (&["--fit"], "fit", One, "what happens to a picture of another shape: crop, bars, blur, stretch"),
    (&["--bars", "--letterbox", "--pad"], "bars", No, "show all of it, with black bars"),
    (&["--center", "--centre", "--centred", "--centered"], "centre", No, "crop the middle, whoever is where"),
    (&["--speaker-plan"], "speaker_plan", One, "JSON turns and approved positions for --frame. Preview with --dry-run --json. Timed --focus overrides the plan. The speaker alias for face focus alone does not listen"),
    (&["--focus", "--look-at", "--crop-at", "--gravity", "--anchor"], "focus", One, "what stays in view when the shape changes: left, right, top, bottom, 30%, or a point of the picture: 350,360; for a while: right@4 (from there on), all@4-6. As often as you like"),
    (&["--rotate", "--turn"], "turn", One, "90 (clockwise), 180, 270, left, right"),
    (&["--flip", "--mirror"], "flip", One, "h: left and right change places; v: upside down"),
    (&["--fps", "--rate", "--framerate", "-r"], "fps", One, "frames per second: 24, 29.97, 30000/1001"),
    (&["--grayscale", "--greyscale", "--gray", "--grey", "--bw", "--black-and-white"], "gray", No, "black and white"),
    (&["--brightness"], "brightness", One, "+10% is a little brighter, -10% darker"),
    (&["--contrast"], "contrast", One, "+10% is a little stronger, -10% weaker"),
    (&["--saturation"], "saturation", One, "+20% is more colour, -20% less"),
    (&["--captions", "--subtitles", "--subs", "--srt", "--burn-subtitles"], "captions", One, "write the words of this .srt or .vtt on the picture; auto: listen and write what is said. Several, each a track to choose: --captions en.srt --captions ja.srt --captions-to track"),
    (&["--caption-clock"], "caption_clock", One, "external captions use source (full inputs in order, before editing) or output seconds. Default: source for one input, output for several"),
    (&["--captions-to", "--subtitles-to", "--subs-to"], "captions_to", One, "where they go instead: a file (talk.srt, talk.vtt), or track: whoever watches can turn them on"),
    (&["--old-captions", "--old-subtitles", "--burned-in", "--hardsubs"], "old_captions", One, "subtitles that are in the picture already: cut leaves them out of the frame (done when it is cropped and new ones are written), keep leaves them in"),
    (&["--title"], "title", One, "a line over the first seconds"),
    (&["--text", "--add-text"], "letters", Many, "letters on the picture: \"ANNA\", or for a while: \"ANNA@1-4\". As often as you like"),
    (&["--text-at", "--text-position"], "letters_at", One, "top, bottom, left, right, center, bottom-left ..., or 50%,80%; unsaid: at the bottom, off faces and captions"),
    (&["--text-color", "--text-colour"], "letters_ink", One, "white (default), yellow, red, #FFD60A; the captions too"),
    (&["--text-size", "--font-size"], "letters_size", One, "48 (pixels) or 6% (of the height)"),
    (&["--text-vertical", "--vertical-text", "--tategaki"], "downwards", No, "write --title and --text from top to bottom, as Japanese is on a sign; captions stay as they are"),
    (&["--logo", "--watermark", "--overlay"], "logo", One, "a picture laid into a corner"),
    (&["--logo-at", "--position", "--corner"], "logo_at", One, "top-left, top-right (default), bottom-left, bottom-right, center"),
    (&["--logo-size", "--logo-width", "--logo-scale"], "logo_size", One, "how wide the logo is: 15% of the picture's width. --size is for the whole video"),
    (&["--behind", "--background", "--replace-background", "--green-screen", "--greenscreen", "--chromakey", "--chroma-key"], "behind", One, "a photo or a video in place of the green or blue screen somebody stands before"),
    (&["--fade"], "fade", One, "seconds of fading in from black and out to black, sound too"),
    (&["--fade-in"], "fade_in", One, "only at the beginning"),
    (&["--fade-out"], "fade_out", One, "only at the end"),
    (&["--mute", "--no-audio", "--no-sound", "--remove-audio", "--remove-sound", "--silent", "-an"], "mute", No, "without sound"),
    (&["--gain", "--louder"], "gain", One, "louder by so many dB (quieter with -): 6, -3dB; for a while: -6@1:30-1:40. As often as you like"),
    (&["--volume"], "volume", One, "times as loud: 2, 50%, or in dB: 6dB"),
    (&["--lufs", "--loudness"], "lufs", One, "the loudness to deliver: -14 for the apps, -16 for a podcast, -23 for TV"),
    (&["--normalize", "--normalise"], "normalize", No, "the loudness the apps play at (-14 LUFS)"),
    (&["--audio", "--replace-audio", "--sound"], "audio", One, "this file's sound instead of its own"),
    (&["--music", "--background-music", "--add-audio"], "music", One, "this music under it, quieter while somebody speaks"),
    (&["--clean", "--clean-audio", "--clean-sound", "--clean-voice", "--remove-noise", "--remove-hum", "--denoise-audio"], "clean", No, "take hum and steady noise out of the sound"),
    (&["--sound-delay", "--audio-delay", "--audio-offset"], "delay", One, "the sound so many seconds later, or earlier: 0.2, -0.2"),
    (&["--for", "--platform"], "place", One, "where it goes: reels, shorts, tiktok, x, linkedin, youtube. Sets frame, loudness and the longest it may be"),
    (&["--max-mb", "--max-size", "--under", "--target-size", "--size-limit"], "most_mb", One, "no bigger than this: 10, 900KB"),
    (&["--smaller", "--compress"], "smaller", No, "as small as it gets before it shows: every video is tried at several strengths first"),
    (&["--as", "--format"], "ext", One, "what to make when there is no -o: one of the same extensions"),
    (&["--at", "--time"], "at", One, "for a picture: the moment to take"),
    (&["--chapters"], "chapters", One, "\"0:00 Intro, 0:20 Talk\", or a file with one on each line"),
    (&["--tag", "--metadata", "-metadata"], "tags", Many, "what the file says about itself: \"artist=Anna\". As often as you like"),
    (&["--no-tags", "--no-metadata", "--strip-metadata", "--remove-metadata"], "no_tags", No, "without all of that: title, place, camera, chapters"),
    (&["--crf", "--quality"], "crf", One, "0 to 51, lower is better and bigger (default 18)"),
    (&["--preset"], "preset", One, "the encoder's own: ultrafast to veryslow (default veryfast)"),
];

/// What every tool takes and an edit has a use for.
const SHARED: [&str; 6] = [
    "overwrite",
    "dry_run",
    "json",
    "json_brief",
    "timeout",
    "progress",
];

fn options() -> Vec<Opt> {
    let mut o: Vec<Opt> = WISHES
        .iter()
        .map(|(names, dest, takes, help)| match takes {
            No => opt(names, dest, Ty::Flag, help, Val::Bool(false)),
            One => opt(names, dest, Ty::Str, help, Val::None),
            Many => opt(names, dest, Ty::Append, help, Val::None),
        })
        .collect();
    o.extend(common_of(&SHARED, 18));
    o
}

/// `edit --help`, by hand: the wishes with every name they answer to.
pub fn help() -> String {
    let mut t = String::from(
        "usage: ffmpeg-skill edit INPUT... -o OUTPUT [wishes]\n\n\
         Any number of wishes, done in one encode. Several inputs are joined in their order; INPUT@5-12 is\n\
         a stretch of one. What nothing is said about stays as it is.\n\n",
    );
    for (names, _, takes, help) in WISHES {
        let first = format!("{}{}", names[0], if *takes == No { "" } else { " X" });
        t.push_str(&format!("  {first:18} {help}\n"));
    }
    t.push_str("  --overwrite        replace a file that is there\n  --dry-run          say what would be done\n  --json             the answer as JSON\n");
    t.push_str(&format!("\nOUTPUT is one of: {}\n", super::out::known()));
    t.push_str(
        "Of several sound tracks a change that keeps the source's sound keeps only the first, and `notes` says so: `probe` shows them.\n\
         A copy of a video, as for another container or for tags, keeps them all.\n\
         Subtitles stay where the output can hold them and nothing is cut or sped up; `notes` says which do not.\n",
    );
    t
}

/// A path that may carry stretches: `talk.mp4@1:00-1:20,2:00-2:10`.
fn input(word: &str) -> Input {
    if !std::path::Path::new(word).exists()
        && let Some((path, part)) = word.rsplit_once('@')
        && let Some(only) = stretches(part)
    {
        return Input {
            path: path.into(),
            only,
        };
    }
    Input {
        path: word.into(),
        only: vec![],
    }
}

/// `3-8`, and `3-` for all from there on; `-3` is the first three seconds.
fn stretches(part: &str) -> Option<Vec<(f64, f64)>> {
    let t = part.trim();
    let open = |c| t.strip_suffix(c).filter(|a| !a.contains(','));
    if let Some(from) = open('-').or_else(|| open('–')).and_then(time) {
        return Some(vec![(from, f64::INFINITY)]);
    }
    let first = t.strip_prefix(['-', '–']).and_then(time);
    if let Some(to) = first.filter(|to| *to > 0.0) {
        return Some(vec![(0.0, to)]);
    }
    ranges(part).ok()
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// A number with a unit that may be left out; the unit's letters in small.
fn measured(text: &str) -> Option<(f64, String)> {
    let t = text.trim();
    let end = t
        .char_indices()
        .find(|(_, c)| !(c.is_ascii_digit() || ".+-".contains(*c)))
        .map_or(t.len(), |(i, _)| i);
    let unit = t[end..].trim().to_lowercase();
    Some((number(&t[..end])?, unit))
}

fn size(text: &str) -> Option<Size> {
    let t = text.trim().to_lowercase();
    if t == "4k" || t == "uhd" {
        return Some(Size::Short(2160));
    }
    if let Some((w, h)) = t.split_once(['x', ':', '×', '*']) {
        let (w, h): (i64, i64) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
        return match (w, h) {
            (w, h) if w > 0 && h > 0 => Some(Size::Exact(w as u32, h as u32)),
            // ffmpeg's own way to say "whatever its shape makes it"
            (w, h) if w > 0 && h < 0 => Some(Size::Width(w as u32)),
            (w, h) if h > 0 && w < 0 => Some(Size::Height(h as u32)),
            _ => None,
        };
    }
    match measured(&t)? {
        (n, u) if u == "p" && n >= 16.0 => Some(Size::Short(n as u32)),
        (n, u) if u == "%" && n > 0.0 => Some(Size::Part(n / 100.0)),
        (n, u) if u.is_empty() && (0.01..=8.0).contains(&n) => Some(Size::Part(n)),
        (n, u) if u.is_empty() && n >= 16.0 => Some(Size::Short(n as u32)),
        _ => None,
    }
}

fn shape(text: &str) -> Option<(u32, u32)> {
    let named = match text.trim().to_lowercase().as_str() {
        "vertical" | "portrait" | "upright" => (9, 16),
        "square" => (1, 1),
        "horizontal" | "landscape" | "wide" | "widescreen" => (16, 9),
        t => {
            let (w, h) = t.split_once([':', '/', 'x'])?;
            let (w, h) = (number(w)?, number(h)?);
            if !(w > 0.0 && h > 0.0 && w <= 10000.0 && h <= 10000.0) {
                return None;
            }
            let whole = |v: f64| (v * 100.0).round() as u32;
            (whole(w), whole(h))
        }
    };
    let (mut a, mut b) = named;
    while b > 0 {
        (a, b) = (b, a % b);
    }
    Some((named.0 / a.max(1), named.1 / a.max(1)))
}

fn turn(text: &str) -> Option<u32> {
    match text.trim().to_lowercase().as_str() {
        "right" | "clockwise" | "cw" => Some(90),
        "left" | "counterclockwise" | "ccw" => Some(270),
        t => {
            let n = number(t.trim_end_matches(['°', 'd', 'e', 'g']))?;
            (n % 90.0 == 0.0).then(|| n.rem_euclid(360.0) as u32)
        }
    }
}

/// Two values written `a,b` or `axb`, each with its unit.
fn pair(text: &str) -> Option<[(f64, String); 2]> {
    // the x of 640x360, and not the one of 20px 20px
    let by = |i: usize| (&text[..i], &text[i + 1..]);
    let times = || {
        text.match_indices('x')
            .find(|(i, _)| !text[..*i].ends_with('p'))
    };
    let (a, b) = text
        .split_once(',')
        .or_else(|| times().map(|(i, _)| by(i)))
        .or_else(|| text.split_once(' '))?;
    let both = [measured(a)?, measured(b)?];
    both.iter().all(|(_, u)| known(u)).then_some(both)
}

fn known(unit: &str) -> bool {
    matches!(unit, "" | "px" | "%")
}

/// Sides by name, as parts: `left`, `bottom`, `top-right`.
fn sides(text: &str) -> Option<(Option<f64>, Option<f64>)> {
    let (mut across, mut down) = (None, None);
    for w in text.split(['-', '_', ' ']).filter(|w| !w.is_empty()) {
        match w {
            "left" => across = Some(0.0),
            "right" => across = Some(1.0),
            "top" | "upper" => down = Some(0.0),
            "bottom" | "lower" => down = Some(1.0),
            "center" | "centre" | "middle" => {}
            _ => return None,
        }
    }
    Some((across, down))
}

pub(super) fn focus(text: &str) -> Option<Focus> {
    let t = text.trim().to_lowercase();
    if let Some((x, y)) = sides(&t) {
        // the middle is a place as well
        return Some(match (x, y) {
            (None, None) => Focus::Part(Some(0.5), Some(0.5)),
            _ => Focus::Part(x, y),
        });
    }
    let part = |v: f64| (0.0..=1.0).contains(&v).then_some(Some(v));
    match pair(&t) {
        Some([(x, a), (y, b)]) if a == "%" && b == "%" => {
            Some(Focus::Part(part(x / 100.0)?, part(y / 100.0)?))
        }
        Some([(x, a), (y, b)]) if a == "%" || b == "%" || x < 0.0 || y < 0.0 => None,
        Some([(x, _), (y, _)]) if x <= 1.0 && y <= 1.0 => Some(Focus::Part(Some(x), Some(y))),
        Some([(x, _), (y, _)]) => Some(Focus::Point(x, y)),
        None => match measured(&t)? {
            (v, u) if u == "%" => Some(Focus::Part(part(v / 100.0)?, part(v / 100.0)?)),
            (v, u) if v < 0.0 || !known(&u) => None,
            (v, _) if v <= 1.0 => Some(Focus::Part(Some(v), Some(v))),
            (v, _) => Some(Focus::Point(v, v)),
        },
    }
}

fn letters_at(text: &str) -> Option<At> {
    let t = text.trim().to_lowercase();
    if t == "lower-third" || t == "lower third" {
        return Some(At::Side(0.0, 1.0));
    }
    if let Some((x, y)) = sides(&t) {
        return Some(At::Side(x.unwrap_or(0.5), y.unwrap_or(0.5)));
    }
    match pair(&t)? {
        [(x, a), (y, b)] if a == "%" && b == "%" => {
            let inside = |v: f64| (0.0..=100.0).contains(&v);
            (inside(x) && inside(y)).then_some(At::Point(x / 100.0, y / 100.0))
        }
        [(x, a), (y, b)] if a == "%" || b == "%" || x < 0.0 || y < 0.0 => None,
        [(x, _), (y, _)] if x <= 1.0 && y <= 1.0 => Some(At::Point(x, y)),
        [(x, _), (y, _)] => Some(At::Corner(x, y)),
    }
}

/// `right@4` (from there on), `all@4-6`, `face@1-2,5-6`; None where no time is said.
fn views(text: &str) -> Option<Option<Vec<View>>> {
    let (said, when) = text.rsplit_once('@')?;
    let see = match said.trim().to_lowercase().as_str() {
        "all" | "whole" | "wide" | "full" | "everything" => Some(See::All),
        "face" | "speaker" | "auto" => Some(See::Face),
        t => focus(t).map(See::At),
    };
    let from = time(when.trim_end_matches('-')).map(|t| vec![(t, None)]);
    let spans = || {
        Some(
            ranges(when)
                .ok()?
                .iter()
                .map(|r| (r.0, Some(r.1)))
                .collect(),
        )
    };
    let view = |(from, to)| {
        Some(View {
            said: said.trim().into(),
            see: see?,
            from,
            to,
        })
    };
    Some(
        from.or_else(spans)
            .and_then(|all: Vec<_>| all.into_iter().map(view).collect()),
    )
}

/// `ANNA`, `ANNA@1-4`, `ANNA@3` (from there on). An @ that no time follows is a letter like the others.
fn letters(text: &str) -> Letters {
    if let Some((said, when)) = text.rsplit_once('@')
        && !said.trim().is_empty()
    {
        let from = time(when.trim_end_matches('-')).map(|t| (t, None));
        let span = ranges(when)
            .ok()
            .filter(|r| r.len() == 1)
            .map(|r| (r[0].0, Some(r[0].1)));
        if let Some((from, to)) = span.or(from) {
            return Letters {
                text: said.trim().into(),
                from,
                to,
            };
        }
    }
    Letters {
        text: text.trim().into(),
        from: 0.0,
        to: None,
    }
}

/// How much more (0.1 is a tenth) somebody wants of what is 1 as it is: `+10%`, `110%`, `1.1`, `-10%`.
fn more(text: &str) -> Option<f64> {
    let (n, unit) = measured(text)?;
    let signed = text.trim().starts_with(['+', '-']);
    let v = match unit.as_str() {
        "%" => n / 100.0,
        "" | "x" => n,
        _ => return None,
    };
    // 10% without a sign is a tenth more; 90% and 0.9 are what is left
    let less = if unit == "%" { 0.5 } else { 0.0 };
    let more = if signed || v < less { v } else { v - 1.0 };
    (-1.0..=2.0).contains(&more).then_some(more)
}

/// `0:00 Intro, 0:20 Talk`: a time before a name or after it, parted by commas or lines. A piece
/// without a time belongs to the name before it.
fn chapters(text: &str) -> Option<Vec<(f64, String)>> {
    let colons = text.contains(':');
    let mark = |w: &str| {
        let w = w
            .trim_matches(|c: char| "[]()".contains(c))
            .trim_end_matches(':');
        if colons && !w.contains(':') {
            return None;
        }
        time(w)
    };
    let mut out: Vec<(f64, String)> = vec![];
    // where lines or semicolons part them, a comma is part of a name
    let parted = ['\n', ';'].into_iter().find(|c| text.contains(*c));
    let pieces = text.split(parted.unwrap_or(',')).map(str::trim);
    for p in pieces.filter(|p| !p.is_empty()) {
        let front = p.split_once([' ', '=', '\t']).unwrap_or((p, ""));
        let back = p.rsplit_once([' ', '=', '@']).unwrap_or(("", p));
        let (at, name) = match (mark(front.0), mark(back.1)) {
            (Some(t), _) => (t, front.1),
            (None, Some(t)) => (t, back.0),
            (None, None) => {
                let last = &mut out.last_mut()?.1;
                last.push_str(", ");
                last.push_str(p);
                continue;
            }
        };
        let name = name
            .trim()
            .trim_start_matches(['-', '–', '—', ':', '=', '|']);
        let n = out.len() + 1;
        out.push((
            at,
            match name.trim() {
                "" => format!("Chapter {n}"),
                name => name.into(),
            },
        ));
    }
    (!out.is_empty()).then_some(out)
}

/// `artist=Anna`, with the names people use for the ones files have.
fn tag(text: &str) -> Option<(String, String)> {
    let (k, v) = text.split_once('=')?;
    let k = k.trim().to_lowercase().replace([' ', '-'], "_");
    let k = match k.as_str() {
        "author" | "by" => "artist",
        "year" => "date",
        k => k,
    };
    let named = !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    named.then(|| (k.to_string(), v.trim().to_string()))
}

/// A call that is written wrong: nothing was tried, and the exit code says so.
fn misread(msg: impl Into<String>, hint: impl Into<String>) -> ! {
    let hint = Some(hint.into()).filter(|h| !h.is_empty());
    let more = DieOpts {
        hint,
        code: Some(2),
        ..Default::default()
    };
    die_with("input", msg, more)
}

/// An option that is no wish: said with the one that was meant, before anything is done.
fn unknown(opts: &[Opt]) {
    let names: Vec<&str> = opts.iter().flat_map(|o| o.names.iter().copied()).collect();
    for word in ffskill::args::argv() {
        let bare = word.split('=').next().unwrap_or(&word);
        if bare == "--" {
            break;
        }
        // --star for --start is understood
        let known = |n: &&str| *n == bare || (bare.len() > 3 && n.starts_with(bare));
        if !bare.starts_with("--") || names.iter().any(known) {
            continue;
        }
        let tool = bare.trim_start_matches('-').replace('_', "-");
        let own = crate::find(&tool).map(|_| format!("{tool} --help"));
        let meant = crate::MEANT.iter().find(|m| m.0.contains(&tool.as_str()));
        if let Some(call) = meant.map(|m| m.1.to_string()).or(own) {
            ffskill::args::refused(
                &format!("edit has no {bare}, but there is a call for it"),
                &[format!("ffmpeg-skill {call}")],
                None,
            );
        }
        let longs: Vec<&str> = names
            .iter()
            .copied()
            .filter(|n| n.starts_with("--"))
            .collect();
        let near = editing::near::close_match(bare, &longs);
        let meant = near.map_or(String::new(), |n| format!("; did you mean {n}?"));
        ffskill::args::refused(
            &format!("edit has no {bare}{meant}"),
            &["ffmpeg-skill edit --help lists every wish".into()],
            None,
        );
    }
}

/// The call as wishes. What cannot be read is named with an example of how it is written.
pub fn read() -> Wish {
    let opts = options();
    unknown(&opts);
    let mut a = parse_many(TOOL, &opts, "input", &[]);
    ffskill::args::apply_common(TOOL, &opts, &mut a);
    let mut words: Vec<String> = a.inputs.clone();
    fn names(k: &str) -> &str {
        WISHES.iter().find(|w| w.1 == k).map_or(k, |w| w.0[0])
    }
    // said twice: stretches add up, and of anything else only the caller knows which one is meant
    let text = |k: &str| {
        let Some(all) = a.again.get(k) else {
            return a.str(k).filter(|v| !v.trim().is_empty());
        };
        if ["cut", "only", "protect", "captions_to", "flip", "chapters"].contains(&k) {
            return Some(all.join(","));
        }
        misread(
            format!(
                "{} is said {} times: {}",
                names(k),
                all.len(),
                all.join(" | ")
            ),
            if k == "title" {
                "one --title; more on the picture is --text, as often as you like"
            } else {
                "say it once"
            },
        )
    };
    let every = |k: &str| {
        let one = || a.str(k).into_iter().collect::<Vec<_>>();
        let mut all = a.again.get(k).cloned().unwrap_or_else(one);
        all.retain(|v| !v.trim().is_empty());
        all
    };
    for (one, other) in [
        ("size", "width"),
        ("size", "height"),
        ("long", "first"),
        ("lufs", "normalize"),
    ] {
        if a.given.contains(&one) && a.given.contains(&other) {
            misread(
                format!(
                    "{} and {} both say the same thing",
                    names(one),
                    names(other)
                ),
                "one of them is enough",
            );
        }
    }
    let mut output = text("output");
    if output.is_none() && words.len() > 1 {
        // `edit in.mp4 out.mp4`, as ffmpeg takes it; two files that are there could mean either
        if words.last().is_some_and(|w| input(w).exists())
            && !(a.flag("overwrite") && words.len() == 2)
        {
            let mut argv = ["ffmpeg-skill", "edit", "-o", "OUTPUT", "--"]
                .map(str::to_owned)
                .to_vec();
            argv.extend(words.iter().cloned());
            let example = if ffskill::os::WINDOWS {
                let inputs = words
                    .iter()
                    .map(|w| ffskill::os::powershell_literal(w))
                    .collect::<Vec<_>>();
                format!(
                    "PowerShell: ffmpeg-skill edit -o OUTPUT -- {}",
                    inputs.join(" ")
                )
            } else {
                ffskill::py::cmdline(&argv)
            };
            die_with(
                "input",
                "which file is to be written?",
                DieOpts {
                    code: Some(2),
                    hint: Some(example),
                    details: Some(serde_json::json!({"argv":argv})),
                    ..Default::default()
                },
            );
        }
        output = words.pop();
    }
    // a verb alone, and nothing else that changes the file: a copy would pass for the work
    // a file of text is what was heard, and a picture is the moment that is named
    let named = output.clone().or_else(|| {
        a.str("ext")
            .map(|e| format!("x.{}", e.trim_start_matches('.')))
    });
    let made = match named.as_deref().map(super::out::kind) {
        Some(Some(super::Kind::Words)) => true,
        Some(Some(super::Kind::Still)) | None => a.given.contains(&"at"),
        _ => false,
    };
    if let Some(verb) = super::VERB.get()
        && let Some((_, like)) = super::OPEN.iter().find(|o| o.0.contains(&verb.as_str()))
        && a.given
            .iter()
            .all(|k| super::HOW.contains(k) || SHARED.contains(k))
        && words.len() < 2
        && words.iter().all(|w| input(w).only.is_empty())
        && !made
    {
        misread(
            format!("{verb} does not say how: nothing would change"),
            format!("ffmpeg-skill {verb} IN.mp4 {like} -o OUT.mp4"),
        );
    }
    let wrong = |k: &str, v: &str, like: &str| -> ! {
        misread(
            format!("{} {v:?} cannot be read", names(k)),
            format!("{} {like}", names(k)),
        )
    };
    let moment =
        |k: &str| text(k).map(|v| time(&v).unwrap_or_else(|| wrong(k, &v, "12.5 or 1:30")));
    let spans = |k: &str| {
        text(k).map_or(vec![], |v| {
            ranges(&v).unwrap_or_else(|x| {
                misread(
                    format!("{} {x}", names(k)),
                    format!("{} 1:00-1:20,2:30-2:45", names(k)),
                )
            })
        })
    };
    let whole = |k: &str| {
        text(k).map(|v| match v.trim().parse::<u32>() {
            Ok(n) if (2..=16384).contains(&n) => n,
            _ => wrong(k, &v, "1280"),
        })
    };
    let positive = |k: &str, like: &str| {
        text(k).map(|v| match number(v.trim().trim_end_matches(['s', 'x'])) {
            Some(n) if n >= 0.0 => n,
            _ => wrong(k, &v, like),
        })
    };
    let mut inputs: Vec<Input> = words.iter().map(|w| input(w)).collect();
    let only = spans("only");
    if !only.is_empty() {
        match &mut inputs[..] {
            [one] if one.only.is_empty() => one.only = only,
            _ => misread(
                "--only is for one input",
                "with several, say it with each: a.mp4@5-12 b.mp4@0-3",
            ),
        }
    }
    let place = text("place").map(|v| {
        let v = v.to_lowercase();
        let v = match v.as_str() {
            "reel" | "instagram" => "reels",
            "short" | "youtube-shorts" => "shorts",
            "twitter" => "x",
            other => other,
        };
        place(v)
            .unwrap_or_else(|| {
                misread(
                    format!("there are no rules of a place called {v:?} here"),
                    "--for reels, shorts, tiktok, x, linkedin or youtube. For any other place leave --for out and say what it asks for: --max-mb 10, --frame 9:16, --duration 60",
                )
            })
    });
    let fit = match (
        text("fit").map(|f| f.to_lowercase()).as_deref(),
        a.flag("bars"),
    ) {
        (Some("crop" | "fill" | "cover"), _) => Some(Fit::Crop),
        (Some("bars" | "pad" | "letterbox" | "contain"), _) | (None, true) => Some(Fit::Bars),
        (Some("blur"), _) => Some(Fit::Blur),
        (Some("stretch"), _) => Some(Fit::Stretch),
        (Some(other), _) => wrong("fit", other, "crop, bars, blur or stretch"),
        (None, false) => None,
    };
    let size = text("size")
        .map(|v| size(&v).unwrap_or_else(|| wrong("size", &v, "1280x720, 720p or 50%")))
        .or_else(|| match (whole("width"), whole("height")) {
            (Some(w), Some(h)) => Some(Size::Exact(w, h)),
            (Some(w), None) => Some(Size::Width(w)),
            (None, Some(h)) => Some(Size::Height(h)),
            _ => None,
        });
    let decibels = |k: &str, v: &str, plain_is_db: bool, for_a_while: bool| match measured(v) {
        Some((n, u)) if u == "db" || (u.is_empty() && plain_is_db) => n,
        Some((0.0, _)) if for_a_while => -120.0,
        Some((n, u)) if n > 0.0 && (u.is_empty() || u == "x") => 20.0 * n.log10(),
        Some((n, u)) if n > 0.0 && u == "%" => 20.0 * (n / 100.0).log10(),
        _ => wrong(
            k,
            v,
            if plain_is_db {
                "6 or -3dB, or for a while: -6@1:30-1:40"
            } else {
                "2, 50% or 6dB, or for a while: 50%@1:30-1:40"
            },
        ),
    };
    let (mut gain, mut gains) = (None, vec![]);
    for (k, plain_is_db) in [("gain", true), ("volume", false)] {
        for v in every(k) {
            if let Some((by, when)) = v.split_once('@') {
                let spans = ranges(when).unwrap_or_else(|_| {
                    wrong(
                        k,
                        &v,
                        if plain_is_db {
                            "-6@1:30-1:40"
                        } else {
                            "50%@1:30-1:40"
                        },
                    )
                });
                let by = decibels(k, by, plain_is_db, true);
                gains.extend(spans.iter().map(|s| (by, s.0, s.1)));
            } else if gain.replace(decibels(k, &v, plain_is_db, false)).is_some() {
                misread(
                    "how loud is said twice",
                    "once for all of it, and for a while as often as you like: --gain 3 --gain -6@1:30-1:40",
                );
            }
        }
    }
    let (mut looks, mut seen) = (every("focus"), vec![]);
    looks.retain(|v| match views(v) {
        Some(some) => {
            let like = "right@4, all@4-6 or 350,360@2-3";
            seen.extend(some.unwrap_or_else(|| wrong("focus", v, like)));
            false
        }
        None => true,
    });
    if looks.len() > 1 {
        misread(
            format!(
                "--focus is said {} times: {}",
                looks.len(),
                looks.join(" | ")
            ),
            "once for all of it, and for a while as often as you like: --focus left --focus right@4-6",
        );
    }
    // what is listened for comes first, so that it is listened for once
    let mut captions = every("captions");
    captions.sort_by_key(|c| c != "auto");
    let more_captions = captions.split_off(captions.len().min(1));
    let mirror = text("flip").map_or((false, false), |v| match v.to_lowercase().as_str() {
        "h" | "horizontal" | "horizontally" | "x" => (true, false),
        "v" | "vertical" | "vertically" | "y" => (false, true),
        "both" | "hv" | "h,v" | "v,h" => (true, true),
        _ => wrong("flip", &v, "h or v"),
    });
    let fades = positive("fade", "1");
    let by = |k: &str| text(k).map(|v| more(&v).unwrap_or_else(|| wrong(k, &v, "+10% or -10%")));
    let captions_to: Vec<To> = text("captions_to").map_or(vec![], |v| {
        v.split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(|p| match p.to_lowercase().as_str() {
                "picture" | "burn" | "burned" | "video" => To::Picture,
                "track" | "soft" | "stream" | "file" => To::Track,
                _ if matches!(super::out::ext(p).as_str(), "srt" | "vtt" | "txt") => {
                    To::File(p.into())
                }
                _ => wrong("captions_to", p, "talk.srt, talk.vtt or track"),
            })
            .collect()
    });
    let mut chapters_file = None;
    let chapters = text("chapters").map_or(vec![], |v| {
        let said = if std::path::Path::new(&v).is_file() {
            chapters_file = Some(v.clone());
            ffskill::analysis::read_text_or_die(&v, "--chapters")
        } else {
            v.clone()
        };
        chapters(&said).unwrap_or_else(|| wrong("chapters", &v, "\"0:00 Intro, 0:20 Talk\""))
    });
    // a file of words is what is said, and so is one that only the captions go to
    let words_only = output
        .as_deref()
        .and_then(super::out::kind)
        .is_some_and(|k| k == super::out::Kind::Words);
    let logo_at = text("logo_at").map_or("top-right".to_string(), |v| {
        let v = v
            .to_lowercase()
            .replace([' ', '_'], "-")
            .replace("centre", "center");
        if CORNERS.contains(&v.as_str()) {
            v
        } else {
            wrong("logo_at", &v, "top-right")
        }
    });
    let logo_size = text("logo_size").map(|v| {
        let part = v.trim().strip_suffix('%').and_then(number);
        part.filter(|p| (1.0..=100.0).contains(p)).map_or_else(
            || wrong("logo_size", &v, "15% (of the picture's width)"),
            |p| p / 100.0,
        )
    });
    if logo_size.is_none()
        && text("logo").is_some()
        && text("size").is_some_and(|s| s.contains('%'))
    {
        ffskill::state::note(
            "--size makes the whole video smaller; how large the logo is says --logo-size 10%",
        );
    }
    if logo_size.is_some() && text("logo").is_none() {
        misread(
            "--logo-size needs --logo",
            "--logo logo.png --logo-size 15%",
        );
    }
    let caption_clock_arg = text("caption_clock");
    let caption_clock_explicit = caption_clock_arg.is_some();
    let caption_source = caption_clock_arg.map_or(inputs.len() == 1, |v| {
        if captions.iter().chain(&more_captions).all(|c| c == "auto") {
            misread(
                "--caption-clock needs an external file",
                "--captions words.srt",
            );
        }
        match v.as_str() {
            "source" => true,
            "output" => false,
            _ => wrong("caption_clock", &v, "source or output"),
        }
    });
    if a.flag("keep_moving") && !a.flag("no_pauses") {
        ffskill::state::die_hint(
            "--keep-moving says which pauses stay, and no pause is taken out here",
            "pass --no-pauses as well",
        );
    }
    if text("protect").is_some() && !["no_pauses", "no_ums", "trim"].iter().any(|k| a.flag(k)) {
        ffskill::state::die_hint(
            "--protect says what stays where silence or ums are taken out, and nothing is taken out here",
            "pass --no-pauses as well; to use only a stretch of the video: --only 0:12-0:20",
        );
    }
    if a.flag("downwards") && text("title").is_none() && a.list("letters").is_empty() {
        ffskill::state::die_hint(
            "--text-vertical says how --title and --text are written, and there is neither",
            "--title \"苦くならないコーヒー\" --text-vertical",
        );
    }
    let w = Wish {
        inputs,
        output,
        from: moment("from"),
        to: moment("to"),
        long: moment("long").or_else(|| moment("first")),
        last: moment("last"),
        cut: spans("cut"),
        no_pauses: a.flag("no_pauses"),
        keep_moving: a.flag("keep_moving"),
        protect: spans("protect"),
        no_ums: a.flag("no_ums"),
        trim: a.flag("trim"),
        crossfade: positive("crossfade", "1").unwrap_or(0.0),
        speed: text("speed").map_or(1.0, |v| match measured(&v) {
            Some((n, u)) if (0.05..=100.0).contains(&n) && (u.is_empty() || u == "x") => n,
            Some((n, u)) if (5.0..=10000.0).contains(&n) && u == "%" => n / 100.0,
            _ => wrong("speed", &v, "2 or 0.5"),
        }),
        size,
        shape: text("frame")
            .map(|v| shape(&v).unwrap_or_else(|| wrong("frame", &v, "9:16, 1:1 or 16:9"))),
        fit,
        centre: a.flag("centre"),
        focus: looks
            .pop()
            .filter(|v| !["face", "speaker", "auto"].contains(&v.to_lowercase().as_str()))
            .map(|v| focus(&v).unwrap_or_else(|| wrong("focus", &v, "left, 30% or 350,360"))),
        views: seen,
        speaker_plan: text("speaker_plan"),
        turn: text("turn").map_or(0, |v| {
            turn(&v).unwrap_or_else(|| wrong("turn", &v, "90, 180 or 270"))
        }),
        mirror,
        fps: text("fps").map(|v| {
            ffskill::decision::fps_value(&v)
                .unwrap_or_else(|_| wrong("fps", &v, "24, 29.97 or 30000/1001"))
        }),
        gray: a.flag("gray"),
        brightness: by("brightness").unwrap_or(0.0),
        contrast: 1.0 + by("contrast").unwrap_or(0.0),
        saturation: 1.0 + by("saturation").unwrap_or(0.0),
        captions: captions
            .pop()
            .or_else(|| (words_only || !captions_to.is_empty()).then(|| "auto".into())),
        caption_source,
        caption_clock_explicit,
        more_captions,
        captions_to,
        old_captions: text("old_captions").map_or(Old::Auto, |v| match v.to_lowercase().as_str() {
            "remove" | "off" | "out" | "crop" => Old::Cut,
            v => Old::named(v).unwrap_or_else(|| wrong("old_captions", v, "cut or keep")),
        }),
        title: text("title"),
        letters: a
            .list("letters")
            .iter()
            .filter(|t| !t.trim().is_empty())
            .map(|t| letters(t))
            .collect(),
        letters_at: text("letters_at").map(|v| {
            letters_at(&v).unwrap_or_else(|| wrong("letters_at", &v, "bottom-left or 50%,80%"))
        }),
        letters_ink: text("letters_ink").map_or(Ink::WHITE, |v| {
            Ink::read(&v).unwrap_or_else(|| wrong("letters_ink", &v, "yellow or #FFD60A"))
        }),
        letters_size: text("letters_size").map(|v| match measured(&v) {
            Some((n, u)) if u == "%" && (1.0..=60.0).contains(&n) => LetterSize::Part(n / 100.0),
            Some((n, u))
                if ["", "px", "pt"].contains(&u.as_str()) && (6.0..=2000.0).contains(&n) =>
            {
                LetterSize::Pixels(n)
            }
            _ => wrong("letters_size", &v, "48 or 6%"),
        }),
        downwards: a.flag("downwards"),
        logo: text("logo"),
        behind: text("behind"),
        logo_at,
        logo_size,
        fade: (
            positive("fade_in", "1").or(fades).unwrap_or(0.0),
            positive("fade_out", "1").or(fades).unwrap_or(0.0),
        ),
        mute: a.flag("mute"),
        gain: gain.unwrap_or(0.0),
        gains,
        lufs: text("lufs")
            .map(|v| match measured(&v) {
                Some((n, _)) if (-40.0..=-5.0).contains(&n) => n,
                _ => wrong("lufs", &v, "-14"),
            })
            .or_else(|| a.flag("normalize").then_some(-14.0)),
        audio: text("audio"),
        music: text("music"),
        clean: a.flag("clean"),
        delay: text("delay").map_or(0.0, |v| match measured(&v) {
            Some((n, u)) if u.is_empty() || u == "s" => n,
            Some((n, u)) if u == "ms" => n / 1000.0,
            _ => wrong("delay", &v, "0.2 or -0.2"),
        }),
        chapters,
        chapters_file,
        tags: a
            .list("tags")
            .iter()
            .map(|t| tag(t).unwrap_or_else(|| wrong("tags", t, "artist=Anna")))
            .collect(),
        no_tags: a.flag("no_tags"),
        place,
        most_bytes: text("most_mb").map(|v| match measured(&v) {
            Some((n, u)) if n > 0.0 => {
                n * match u.as_str() {
                    "" | "m" | "mb" => 1e6,
                    "k" | "kb" => 1e3,
                    "g" | "gb" => 1e9,
                    "mib" => 1048576.0,
                    "kib" => 1024.0,
                    _ => wrong("most_mb", &v, "10 or 900KB"),
                }
            }
            _ => wrong("most_mb", &v, "10 or 900KB"),
        }),
        at: moment("at"),
        crf: text("crf").map(|v| match v.trim().parse() {
            Ok(n) if (0..=63).contains(&n) => n,
            _ => wrong("crf", &v, "18"),
        }),
        preset: text("preset"),
        smaller: a.flag("smaller"),
        ext: text("ext").map(|e| e.trim_start_matches('.').to_lowercase()),
    };
    check(&w, &a);
    w
}

/// Wishes that contradict each other: said so, not guessed.
fn check(w: &Wish, a: &Parsed) {
    let given = |k: &str| a.given.contains(&k);
    if w.inputs.is_empty() {
        misread(
            "there is no input",
            "ffmpeg-skill edit in.mp4 -o out.mp4 --from 2 --to 6",
        );
    }
    let by_time = ["from", "to", "long", "first", "last", "cut"];
    if w.inputs.len() > 1
        && let Some(k) = by_time.iter().find(|k| given(k))
    {
        misread(
            format!("--{k} is for one input, and there are {}", w.inputs.len()),
            "say it with each: a.mp4@5-12 b.mp4@0-3",
        );
    }
    if w.inputs.len() > 1 && given("protect") {
        misread(
            format!(
                "--protect is for one input, and there are {}",
                w.inputs.len()
            ),
            "take the pauses out of that one first, then join it with the others",
        );
    }
    if w.last.is_some() && (w.from.is_some() || w.to.is_some() || w.long.is_some()) {
        misread(
            "--last counts from the end: it does not go with --from, --to or --duration",
            "",
        );
    }
    if w.to.is_some() && w.long.is_some() {
        misread("--to and --duration both say where it ends", "");
    }
    let only = w.inputs.iter().any(|i| !i.only.is_empty());
    if only && (w.from.is_some() || w.to.is_some()) {
        misread(
            "the stretches of an input are named, and --from and --to name another",
            "say it as one of them: --only 1:05-1:20. --first 10 and --last 10 count within the stretches",
        );
    }
    if w.at.is_some() {
        let times = [
            (only, "a stretch of the input"),
            (w.from.is_some(), "--from"),
            (w.to.is_some(), "--to"),
            (w.long.is_some(), "--duration"),
            (w.last.is_some(), "--last"),
            (!w.cut.is_empty(), "--cut"),
        ];
        if let Some((_, other)) = times.iter().find(|t| t.0) {
            misread(
                format!("--at is a moment of the input as it is: it does not go with {other}"),
                "say the moment alone: --at 12.5",
            );
        }
    }
    if let (Some(f), Some(t)) = (w.from, w.to)
        && t <= f
    {
        misread(format!("--to {t} is not after --from {f}"), "");
    }
    let heard = w.audio.is_some()
        || w.music.is_some()
        || w.lufs.is_some()
        || w.gain != 0.0
        || !w.gains.is_empty();
    if !w.more_captions.is_empty() && w.captions_to != [To::Track] {
        misread(
            format!("--captions is said {} times", w.more_captions.len() + 1),
            "with --captions-to track each becomes a track to choose; on the picture there is room for one",
        );
    }
    if w.mute && (heard || w.clean || w.delay != 0.0) {
        misread(
            "--mute takes the sound away: it does not go with a wish about the sound",
            "",
        );
    }
    if w.centre && w.focus.is_some() {
        misread("--center and --focus both say where to look", "");
    }
    if let Some(l) = w.letters.iter().find(|l| l.to.is_some_and(|t| t <= l.from)) {
        misread(
            format!("--text {:?} ends before it begins", l.text),
            "--text \"ANNA@1-4\"",
        );
    }
    if let Some(p) = w.chapters.windows(2).find(|p| p[1].0 <= p[0].0) {
        misread(
            format!("--chapters: {:?} does not begin after {:?}", p[1].1, p[0].1),
            "--chapters \"0:00 Intro, 0:20 Talk\"",
        );
    }
    if let Some(f) = &w.fps
        && !(1.0..=240.0).contains(&f.value)
    {
        misread("--fps is from 1 to 240", "");
    }
}

/// The frame a shape is usually delivered in.
pub fn usual(shape: (u32, u32)) -> Option<(u32, u32)> {
    FRAMES
        .iter()
        .find(|f| f.0 == format!("{}:{}", shape.0, shape.1))
        .map(|f| f.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_read_as_people_write_them() {
        assert_eq!(size("1280x720"), Some(Size::Exact(1280, 720)));
        assert_eq!(size("720p"), Some(Size::Short(720)));
        assert_eq!(size("1280:-2"), Some(Size::Width(1280)));
        assert_eq!(size("50%"), Some(Size::Part(0.5)));
        assert_eq!(size("4K"), Some(Size::Short(2160)));
        assert_eq!(size("big"), None);
        assert_eq!(shape("vertical"), Some((9, 16)));
        assert_eq!(shape("1080x1920"), Some((9, 16)));
        assert_eq!(shape("2.39:1"), Some((239, 100)));
        assert_eq!(shape("0:1"), None);
        assert_eq!(turn("-90"), Some(270));
        assert_eq!(turn("right"), Some(90));
        assert_eq!(turn("45"), None);
        assert_eq!(measured("+6 dB"), Some((6.0, "db".into())));
        assert_eq!(focus("left"), Some(Focus::Part(Some(0.0), None)));
        assert_eq!(focus("top-right"), Some(Focus::Part(Some(1.0), Some(0.0))));
        assert_eq!(focus("30%"), Some(Focus::Part(Some(0.3), Some(0.3))));
        assert_eq!(focus("350,360"), Some(Focus::Point(350.0, 360.0)));
        assert_eq!(focus("anna"), None);
        let v = |t: &str| {
            let all = views(t).expect("a time")?;
            Some(
                all.iter()
                    .map(|v| (v.see, v.from, v.to))
                    .collect::<Vec<_>>(),
            )
        };
        let right = See::At(Focus::Part(Some(1.0), None));
        assert_eq!(v("right@4"), Some(vec![(right, 4.0, None)]));
        assert_eq!(v("right@4-"), v("right@0:04"));
        assert_eq!(
            v("all@1-2,1:00-1:01"),
            Some(vec![
                (See::All, 1.0, Some(2.0)),
                (See::All, 60.0, Some(61.0))
            ])
        );
        assert_eq!(
            v("350,360@2-3"),
            Some(vec![(See::At(Focus::Point(350.0, 360.0)), 2.0, Some(3.0))])
        );
        assert_eq!(v("Face@3"), Some(vec![(See::Face, 3.0, None)]));
        assert_eq!((v("anna@3"), v("left@soon")), (None, None));
        assert_eq!(views("left"), None);
        assert_eq!(letters_at("bottom"), Some(At::Side(0.5, 1.0)));
        assert_eq!(letters_at("50%, 80%"), Some(At::Point(0.5, 0.8)));
        assert_eq!(letters_at("100,200"), Some(At::Corner(100.0, 200.0)));
        assert_eq!(Ink::read("Yellow"), Ink::read("ffd60a"));
        assert_eq!(Ink::read("plaid"), None);
        for (text, by) in [
            ("+10%", 0.1),
            ("10%", 0.1),
            ("110%", 0.1),
            ("1.1", 0.1),
            ("-10%", -0.1),
            ("0.9", -0.1),
            ("90%", -0.1),
            ("50%", -0.5),
        ] {
            assert!((more(text).unwrap() - by).abs() < 1e-9, "{text}");
        }
        assert_eq!(more("loud"), None);
        assert_eq!(
            tag("Author = Anna=B"),
            Some(("artist".into(), "Anna=B".into()))
        );
        assert_eq!(tag("Anna"), None);
    }

    #[test]
    fn letters_say_when_they_are_there() {
        let l = |t: &str| {
            let l = letters(t);
            (l.text, l.from, l.to)
        };
        assert_eq!(l("ANNA@1-4"), ("ANNA".into(), 1.0, Some(4.0)));
        assert_eq!(l("ANNA@0:03"), ("ANNA".into(), 3.0, None));
        assert_eq!(l("mail@anna.jp"), ("mail@anna.jp".into(), 0.0, None));
    }

    #[test]
    fn chapters_are_read_as_people_write_them() {
        let names = |t: &str| {
            let c = chapters(t).unwrap();
            c.iter()
                .map(|c| format!("{} {}", c.0, c.1))
                .collect::<Vec<_>>()
        };
        let want = ["0 Intro", "20 Talk, with Anna", "3661 End"];
        assert_eq!(names("0:00 Intro, 0:20 Talk, with Anna, 1:01:01 End"), want);
        assert_eq!(
            names("00:00 - Intro\n[0:20] Talk, with Anna\n1:01:01=End"),
            want
        );
        assert_eq!(
            names("Intro 0:00; Talk, with Anna (0:20); End@1:01:01"),
            want
        );
        assert_eq!(names("0 Intro, 20 Talk"), ["0 Intro", "20 Talk"]);
        assert_eq!(names("0:00, 0:20 3 things"), ["0 Chapter 1", "20 3 things"]);
        assert_eq!(chapters("Intro, Talk"), None);
        assert_eq!(measured("900KB"), Some((900.0, "kb".into())));
    }

    #[test]
    fn no_name_belongs_to_two_wishes() {
        let mut all: Vec<&str> = WISHES.iter().flat_map(|w| w.0.iter().copied()).collect();
        all.extend(common_of(&SHARED, 18).iter().flat_map(|o| o.names.clone()));
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n);
    }
}
