//! What `--help` prints: what a command is for in one line, how it is called, and what every option
//! does. The one line is written here once; the list of tools, the README and the MCP server say it
//! from here.

use crate::args::{Opt, Ty, Val};
use crate::py::g;
use serde_json::{Value, json};

#[rustfmt::skip]
pub const ABOUT: &[(&str, &str)] = &[
    ("edit", "Say what should be different in a video or a sound: one encode, and the file is checked"),
    ("make short", "Somebody talking becomes a vertical clip: ums and pauses out, face in the frame, captions on the words"),
    ("review", "The same by hand, in the browser: strike a word and the picture is cut"),
    ("setup", "Put the program and its skill where your agents find them, and get FFmpeg; `setup speech`: the model that hears words"),
    ("update", "The newest version in the place of this one, program and instructions together; --rollback goes back, --auto on does it once a day"),
    ("doctor", "What works on this machine, and what to run for what does not"),
    ("mcp", "The same for an app without a shell: an MCP server on stdin and stdout"),
    ("audio", "Clean up a voice, lay music under it, change level, fades, pan and channels"),
    ("background", "A clip of one colour or a gradient, also see-through"),
    ("batch", "The same steps for every file of a folder; what is made is not made again, by any run"),
    ("broll", "Show another clip for a while, and come back; the first one's timeline stays"),
    ("caption", "Captions from SRT, ASS, text or speech, burned in or a track; agents can share the work"),
    ("check", "Does a file meet a place's rules, or yours: length, shape, size, loudness"),
    ("color", "Exposure, contrast, white balance, curves, LUTs, HDR to SDR, wrong colour tags"),
    ("crop", "Keep one rectangle of the picture: `fit --rect` under a name of its own"),
    ("cropdetect", "Find black bars, and the rectangle without them"),
    ("cut", "Keep one stretch or several, without encoding where it can; by time, beat or word"),
    ("deinterlace", "Make interlaced footage progressive"),
    ("denoise", "Less noise and grain in the picture"),
    ("export", "A file for delivery: a place's settings, a codec, or a size it may not pass"),
    ("fit", "Another size, shape or length: crop, bars, blur, zoom, turn"),
    ("freeze", "Hold one frame for some seconds"),
    ("graphics", "Titles, name tags, chapters, countdowns and progress bars, drawn and animated"),
    ("grid", "Several clips side by side in one picture"),
    ("insert", "A still picture as a clip, with a slow zoom or drift"),
    ("join", "Clips one after the other, with transitions; sizes, rates and sound are matched"),
    ("look", "One picture that shows what is in a video, or in a part of it"),
    ("loop", "Repeat a clip so many times or to a length, back and forth, or without a seam"),
    ("loudness", "Set the loudness in two passes (EBU R128), or only measure it"),
    ("metadata", "Chapters, title, artist and other tags; nothing is encoded"),
    ("multicam", "Line up several cameras by their sound and cut between them"),
    ("overlay", "Lay a logo, a text or another video on the picture; green screen"),
    ("pad", "Black and silence before or after a clip"),
    ("probe", "What a file is: length, size, rate, codecs, colour, keyframes"),
    ("proxy", "A small copy to work with"),
    ("redact", "Hide faces, words or a rectangle"),
    ("render", "A whole edit, written down in one project file"),
    ("report", "A page about a delivery: before and after, loudness, checks, commands"),
    ("reverse", "Play backwards, the sound too"),
    ("scenes", "Find cuts, loud moments, speech and beats, and suggest highlights"),
    ("sequence", "Numbered pictures become a video"),
    ("silence", "Take silences and filler words out, or only list them"),
    ("speedramp", "Different speeds along one clip"),
    ("sphere", "A flat view out of a 360° video"),
    ("stabilize", "Steady a shaky picture"),
    ("straighten", "Turn a tilted picture by any angle"),
    ("sync", "Line up two recordings by their sound"),
    ("verify", "Run the tools on your own footage and see what passes"),
    ("waveform", "The sound as a moving picture: wave or spectrum"),
];

/// What the environment can set, for whoever sets up a machine once and not each call.
#[rustfmt::skip]
pub const SETTINGS: &[(&str, &str)] = &[
    ("FFMPEG_SKILL_ROOTS", "Folders, with `:` between them (`;` on Windows): everything read or written has to lie in one of them"),
    ("FFMPEG_SKILL_SANDBOX", "`on` unless set: on Linux, where the machine can do it (`ffmpeg-skill doctor` says so) and without `--hw`, FFmpeg sees only the files of its own run, and no network. `off` leaves that out, `require` starts no FFmpeg that is not shut in"),
    ("FFMPEG_SKILL_READ_ONLY", "`1`: `probe`, `check` and `cropdetect` write no file at all"),
    ("FFMPEG_SKILL_TIMEOUT", "Seconds one FFmpeg run may take: 1800 unless set, `0` for no limit"),
    ("FFMPEG_SKILL_HW", "`1`: the single tools encode on the graphics card, as with `--hw`"),
    ("FFMPEG_SKILL_ENCODE", "How the single tools encode: `codec=h264,quality=18,preset=medium,hw=0`; with `locked`, no call may ask for something else"),
    ("FFMPEG_SKILL_EMOJI_ASSETS", "A folder of emoji pictures (`1f389.png`) for `caption` and `graphics`, in place of the system's"),
    ("FFMPEG_SKILL_CACHE", "Where is kept what was heard and seen in a clip; `off` keeps nothing"),
    ("FFMPEG_SKILL_EXTENSIONS", "Absolute folder of trusted compatibility providers for the CLI"),
    ("FFMPEG_SKILL_ENGINE", "Path to the current binary set by the CLI when starting a compatibility provider"),
    ("FFMPEG_SKILL_WORKERS", "Absolute folder of trusted local inference workers, one executable per domain"),
    ("FFMPEG_SKILL_MODEL_PYTHON", "Absolute Python interpreter for optional model packages when no worker folder is configured"),
    ("FFMPEG_SKILL_HYPERFRAMES_CLI", "Absolute path to a trusted hyperframes.mjs entry point for rendering"),
    ("FFMPEG_SKILL_MODELS", "Where the speech models lie"),
    ("FFMPEG_SKILL_LISTENER", "Another program that listens in place of the model ffmpeg-skill brings, as its command line: `whisper-cli -m small.bin -ojf -of {out} -l {language:auto} -f {wav}` ([more](docs/listeners.md))"),
    ("FFMPEG_SKILL_RELEASES", "Where `update` gets a new version from, in place of GitHub: an `https://` or `file://` address of a copy laid out the same way"),
    ("FFMPEG_SKILL_USAGE_LOG", "`1`, or a file of your own: a line for each run, which `doctor --usage` counts. Nothing is recorded unless it is set"),
];

/// What a command is for, in one line.
pub fn about(name: &str) -> &'static str {
    ABOUT.iter().find(|(n, _)| *n == name).map_or("", |a| a.1)
}

/// Options every tool has, said once and short, in place of a line each.
#[rustfmt::skip]
const EVERYWHERE: &[(&str, &str)] = &[
    ("overwrite", "--overwrite (replace a file that is there)"),
    ("dry_run", "--dry-run (say what would be done)"),
    ("json", "--json (the whole answer as JSON)"),
    ("json_brief", "--json-brief (the answer in few words)"),
    ("fast", "--fast (quick and rough, to look at)"),
    ("quality", "--quality N (lower is better and bigger)"),
    ("codec", "--codec h264, hevc, av1 or prores"),
    ("hw", "--hw (encode on the graphics card)"),
    ("no_hw", "--no-hw"),
    ("timeout", "--timeout SECONDS (for one FFmpeg run)"),
    ("progress", "--progress"),
    ("plan", "--plan FILE (write down what would be done)"),
];

const WIDE: usize = 100;

/// `text` over several lines no wider than WIDE, every line after `indent` spaces but the first.
fn wrapped(text: &str, indent: usize) -> String {
    let mut out = String::new();
    let mut at = indent;
    for w in text.split_whitespace() {
        let n = w.chars().count();
        if at > indent && at + 1 + n > WIDE {
            out.push('\n');
            out.push_str(&" ".repeat(indent));
            at = indent;
        } else if at > indent {
            out.push(' ');
            at += 1;
        }
        out.push_str(w);
        at += n;
    }
    out
}

/// Text options that are read as a time, at the file's own rate.
const READ_AS_TIME: [&str; 7] = [
    "start",
    "end",
    "at",
    "compare_at",
    "duration",
    "offset",
    "crossfade",
];

/// What stands after an option's name.
fn value(o: &Opt) -> String {
    if o.ty == Ty::Flag {
        return String::new();
    }
    let v = match &o.choices {
        Some(c) => c.join("|"),
        None => match o.ty {
            Ty::Int | Ty::Float | Ty::Fps => "N".into(),
            Ty::Seconds => "TIME".into(),
            Ty::Str | Ty::Append if READ_AS_TIME.contains(&o.dest) => "TIME".into(),
            _ => "X".into(),
        },
    };
    match o.ty {
        Ty::Optional(_) => format!(" [{v}]"),
        _ => format!(" {v}"),
    }
}

/// argparse's `%(default)s` and `%%`, filled in.
fn filled(text: &str, o: &Opt) -> String {
    let d = match &o.default {
        Val::None => "None".into(),
        Val::Bool(b) => b.to_string(),
        Val::Str(s) => s.clone(),
        Val::Int(i) => i.to_string(),
        Val::Float(f) => g(*f),
        Val::Rate(r) => g(r.value),
        Val::List(l) => l.join(","),
    };
    text.replace("%(default)s", &d)
        .replace("%(default)g", &d)
        .replace("%%", "%")
        // every rate there is; it is read here, and tells a caller nothing
        .replace(" (0.0005..1000000)", "")
}

/// What an option does.
fn said(tool: &str, o: &Opt) -> String {
    let known = o.names.iter().find_map(|n| crate::helps::help(tool, n));
    let text = filled(known.unwrap_or(o.help), o);
    let (None, Some(_), Val::Str(d)) = (known, &o.choices, &o.default) else {
        return text;
    };
    let gap = if text.is_empty() { "" } else { "; " };
    format!("{text}{gap}default: {d}")
}

/// One option for a program that calls the tool.
fn described(tool: &str, o: &Opt) -> Value {
    let takes = match o.ty {
        Ty::Flag => "nothing",
        _ if o.choices.is_some() => "one of",
        Ty::Int => "whole number",
        Ty::Float => "number",
        Ty::Fps => "rate",
        Ty::Seconds => "time",
        _ if READ_AS_TIME.contains(&o.dest) => "time",
        _ => "text",
    };
    let mut d = json!({"names": o.names, "takes": takes, "help": said(tool, o)});
    if let Some(c) = &o.choices {
        d["choices"] = json!(c);
    }
    if o.ty != Ty::Flag && !matches!(o.default, Val::None) {
        d["default"] = o.default.json();
    }
    if o.ty == Ty::Append {
        d["repeatable"] = json!(true);
    }
    d
}

/// Every tool with its options, for a program that calls them (`ffmpeg-skill tools --json`). `call` gives
/// the first line of a tool's help.
pub fn contract(call: impl Fn(&str) -> String) -> Value {
    let one = |tool: &str| {
        let own = crate::tools::options(tool);
        let hidden = |o: &&Opt| o.names.iter().any(|n| crate::old::hidden(tool, n));
        let shown = own.iter().filter(|o| !hidden(o));
        let options: Vec<Value> = shown.map(|o| described(tool, o)).collect();
        let mut one =
            json!({"name": tool, "about": about(tool), "call": call(tool), "options": options});
        // another name for a tool that is counted already
        if tool == "crop" {
            one["same_as"] = json!("fit");
        }
        one
    };
    let tools: Vec<Value> = crate::tools::TOOLS.iter().map(|t| one(t.0)).collect();
    let settings: serde_json::Map<String, Value> = SETTINGS
        .iter()
        .map(|(n, s)| (n.to_string(), json!(s)))
        .collect();
    json!({"status": "completed", "version": crate::VERSION, "time": crate::args::TIMES, "tools": tools, "settings": settings})
}

/// The whole of a command's `--help`. `files` is what it takes besides options: "INPUT", "INPUT...".
pub fn help(tool: &str, opts: &[Opt], files: &str, required: &[&str]) -> String {
    let mut call = format!("ffmpeg-skill {tool}");
    if !files.is_empty() {
        call += &format!(" {files}");
    }
    for o in opts.iter().filter(|o| required.contains(&o.dest)) {
        call += &format!(" {}{}", o.names[0], value(o));
    }
    if opts.iter().any(|o| o.dest == "output") {
        call += " -o OUTPUT";
    }
    let mut out = format!("{call} [options]\n{}\n\n", about(tool));
    for o in opts {
        let left_out = o.names.iter().any(|n| crate::old::hidden(tool, n));
        if left_out || EVERYWHERE.iter().any(|(d, _)| *d == o.dest) {
            continue;
        }
        let head = format!("  {}{}", o.names.join(", "), value(o));
        let text = wrapped(&said(tool, o), 22);
        if text.is_empty() {
            out += &format!("{head}\n");
        } else if head.chars().count() > 20 {
            out += &format!("{head}\n{:22}{text}\n", "");
        } else {
            out += &format!("{head:22}{text}\n");
        }
    }
    if out.contains(" TIME\n") || out.contains(" TIME ") {
        out += &format!("\nTIME: {}\n", crate::args::TIMES);
    }
    let also: Vec<&str> = EVERYWHERE
        .iter()
        .filter(|(d, _)| {
            let own = opts.iter().find(|o| o.dest == *d);
            own.is_some_and(|o| !o.names.iter().any(|n| crate::old::hidden(tool, n)))
        })
        .map(|(_, t)| *t)
        .collect();
    if !also.is_empty() {
        out += &format!(
            "\n{}\n",
            wrapped(&format!("As everywhere: {}", also.join(", ")), 0)
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_says_what_it_is_for_in_one_line() {
        for (name, _) in crate::tools::TOOLS {
            let a = about(name);
            assert!(!a.is_empty(), "{name} has no line");
            assert!(a.chars().count() <= 90, "{name}: {a}");
        }
        for (i, (n, _)) in ABOUT.iter().enumerate() {
            assert!(ABOUT[..i].iter().all(|(m, _)| m != n), "{n} twice");
        }
    }

    #[test]
    fn a_long_text_keeps_its_column() {
        let t = wrapped(&"word ".repeat(40), 22);
        assert!(
            t.lines()
                .skip(1)
                .all(|l| l.starts_with(&" ".repeat(22)) && l.len() <= WIDE)
        );
    }
}
