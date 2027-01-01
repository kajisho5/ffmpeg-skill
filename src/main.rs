//! ffmpeg-skill: every tool in one program. `ffmpeg-skill cut in.mp4 --start 5 --end 10`.

// what the head of a match or an if-let holds is held to the end of its body: read it before
#![warn(clippy::significant_drop_in_scrutinee)]

mod again;
mod edit;
mod features;
mod install;
mod make;
mod mcp;
mod prove;
mod setup;
mod update;

use ffskill::tools::{BY_NAME, TOOLS, find};
use std::process::{Command, exit};

/// Listening lets go of large blocks and asks for them again thousands of times: here they are kept.
#[cfg(target_env = "musl")]
#[global_allocator]
static MEMORY: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn overview() -> String {
    let mut out = String::from(
        "ffmpeg-skill edit in.mp4 -o out.mp4 --from 0:10 --to 0:40 --frame 9:16 --lufs -14\n    \
         say what should be different, as much of it as you like: one encode, and the file is checked\n\
         ffmpeg-skill make short talk.mp4\n    \
         somebody talking becomes a vertical clip: ums and pauses out, face in the frame, captions on the words\n\
         ffmpeg-skill review talk.mp4\n    \
         the same by hand, in the browser: strike a word and the picture is cut\n\
         ffmpeg-skill look in.mp4\n    \
         one picture that shows what is in a video\n\
         ffmpeg-skill prove \"ffmpeg -i in.mp4 -vf trim=10:12 out.mp4\"\n    \
         what an ffmpeg command of your own would make, told in a second and without touching a file\n\n\
         `ffmpeg-skill edit --help` lists what edit can change. For one thing in every detail there is a\n\
         tool, each with its own --help; `ffmpeg-skill tools` says what each is for:\n",
    );
    let width = TOOLS.iter().map(|(n, _)| n.len()).max().unwrap_or(0) + 2;
    for row in TOOLS.chunks(76 / width) {
        let line: String = row.iter().map(|(n, _)| format!("{n:width$}")).collect();
        out.push_str(&format!("  {}\n", line.trim_end()));
    }
    out.push_str(
        "\nffmpeg-skill contract --names --json lists native operations and optional CLI providers, contract NAME --json what one takes.\n",
    );
    out.trim_end().to_string()
}

/// `ffmpeg-skill tools`: every tool, and what it is for; with `--json`, all their options as well.
fn tools() {
    let asked = ffskill::args::argv();
    if asked.iter().any(|w| w == "-h" || w == "--help") {
        return println!(
            "ffmpeg-skill tools [--json]\nEvery single tool, and what it is for; with --json, every option of each as well"
        );
    }
    ffskill::args::only("tools", &["--json"]);
    if !asked.is_empty() {
        let call = |tool: &str| {
            let me = std::env::current_exe().ok();
            let help = me.and_then(|me| {
                Command::new(me)
                    .args([BY_NAME, tool, "--help"])
                    .output()
                    .ok()
            });
            let text = help.map_or(String::new(), |h| {
                String::from_utf8_lossy(&h.stdout).into_owned()
            });
            text.lines().next().unwrap_or("").to_string()
        };
        println!("{}", ffskill::usage::contract(call));
        return;
    }
    for (name, _) in TOOLS {
        println!("{name:14}{}", ffskill::usage::about(name));
    }
}

/// Whoever reads the answer may have read enough (`| head -1`): that ends the program, quietly.
fn end_with_the_reader() {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |why| {
        let said = why.payload_as_str().unwrap_or("");
        if said.starts_with("failed printing to std") {
            let gone = ["(os error 32)", "(os error 109)", "(os error 232)"];
            exit(i32::from(!gone.iter().any(|c| said.contains(c))));
        }
        usual(why);
    }));
}

/// Names people try for a tool that is called something else, and the call that does it.
#[rustfmt::skip]
const MEANT: &[(&[&str], &str)] = &[
    (&["blur", "blur-area", "pixelate", "mosaic", "censor", "hide"], "redact IN -o OUT --x 0 --y 0 --width 300 --height 80"),
    (&["faces", "hide-faces", "blur-faces", "blur-face", "anonymize", "anonymise"], "redact IN -o OUT --faces"),
    (&["bleep", "beep", "mute-words", "censor-words"], "redact IN -o OUT --words \"A NAME, ANOTHER\""),
    (&["slowmo", "slow-motion", "slowmotion", "slow"], "speedramp IN -o OUT --speed 0.5 --start 4 --end 6"),
    (&["timelapse", "time-lapse", "hyperlapse"], "edit IN -o OUT --speed 8 (photos instead of a video: sequence --dir PHOTOS --pattern \"*.jpg\" -o OUT --fps 24)"),
    (&["pip", "picture-in-picture", "facecam"], "overlay MAIN -o OUT --video SMALL --position bottom-right --scale-percent 25"),
    (&["chromakey", "greenscreen", "green-screen", "key"], "edit IN -o OUT --behind PHOTO_OR_VIDEO"),
    (&["short", "shorts", "reel", "reels"], "make short IN -o OUT --for shorts"),
    (&["fix", "correct", "replace-word"], "make short IN -o OUT --fix \"HEARD=RIGHT\""),
    (&["sample-rate", "samplerate", "ar"], "audio IN -o OUT --sample-rate 48000"),
    (&["details", "verbose"], "look IN (it shows what is in the picture; edit says all it did with --json)"),
    (&["transparent", "captions-only"], "caption IN --srt WORDS.srt --captions-only -o OUT.mov"),
    (&["repeat"], "loop IN -o OUT --times 3"),
    (&["backwards", "rewind"], "reverse IN -o OUT"),
    (&["steady", "stabilise", "deshake", "stabilization"], "stabilize IN -o OUT"),
    (&["transcribe", "transcript"], "edit IN -o OUT.txt"),
    (&["info", "inspect"], "check IN"),
    (&["upgrade", "self-update", "selfupdate"], "update"),
    (&["split-screen", "side-by-side", "collage", "stack", "hstack", "xstack"], "grid A B C D -o OUT --cols 2 --rows 2"),
    (&["split", "segment", "segments", "chunks", "every"], "edit IN -o part1.mp4 --from 0:00 --to 1:00 (one call for each part)"),
    (&["slideshow", "photos"], "edit a.jpg@0-3 b.jpg@0-3 -o OUT.mp4 --crossfade 0.5"),
    (&["remove-bars", "no-bars", "crop-bars", "crop-black", "black-bars", "auto-crop", "autocrop"], "cropdetect IN (it writes out the call that takes them off)"),
    (&["audio-track", "audio-stream"], "audio IN -o OUT --audio-stream 1 (0 is the first)"),
];

/// What only some work needs to know: the pages SKILL.md names, from the program, so that it is there wherever the
/// program is.
#[rustfmt::skip]
const GUIDES: &[(&str, &str, &str)] = &[
    ("takes", "choose between several takes together with the person, and cut by a plan", include_str!("guides/takes.md")),
    ("agents", "a long video or a folder: several agents at the same time", include_str!("guides/agents.md")),
];

fn guide() {
    let words = ffskill::args::argv();
    let asked = words.first().map(String::as_str);
    if let Some(g) = GUIDES.iter().find(|g| Some(g.0) == asked) {
        print!("{}", g.2);
        return;
    }
    let list = GUIDES
        .iter()
        .map(|g| format!("ffmpeg-skill guide {}: {}", g.0, g.1));
    let list: Vec<String> = list.collect();
    match asked {
        None | Some("-h" | "--help") => println!("{}", list.join("\n")),
        Some(other) => ffskill::args::refused(&format!("there is no guide {other:?}"), &list, None),
    }
}

fn main() {
    end_with_the_reader();
    let mut words = vec![];
    for (i, w) in std::env::args_os().enumerate() {
        match w.into_string() {
            Ok(w) => words.push(w),
            Err(w) => {
                eprintln!("error: argument {i} is not UTF-8: {}", w.to_string_lossy());
                exit(2);
            }
        }
    }
    let program = if words.is_empty() {
        String::new()
    } else {
        words.remove(0)
    };
    // the program under a tool's own name: a link, or a copy
    let own = ffskill::os::path_stem(&program);
    let step = words.first().is_some_and(|w| w == BY_NAME); // of a run that is there already
    let name = if step {
        words.remove(0);
        ffskill::runner::take_over();
        (!words.is_empty()).then(|| words.remove(0))
    } else if find(&own).is_some() {
        Some(own)
    } else {
        (!words.is_empty()).then(|| words.remove(0))
    };
    let Some(name) = name else {
        eprintln!("{}", overview());
        exit(2);
    };
    if matches!(name.as_str(), "-h" | "--help" | "help") {
        println!("{}", overview());
        return;
    }
    if matches!(name.as_str(), "-V" | "--version" | "version") {
        println!("ffmpeg-skill {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let own = |n: &str| match n {
        "edit" => Some(edit::main as fn()),
        "make" => Some(make::main as fn()),
        "review" => Some(make::page::main as fn()),
        "prove" => Some(prove::main as fn()),
        "record" => Some(make::record::main as fn()),
        "setup" => Some(setup::setup as fn()),
        "doctor" => Some(setup::doctor as fn()),
        "update" => Some(update::main as fn()),
        "tools" => Some(tools as fn()),
        "mcp" => Some(mcp::main as fn()),
        "guide" => Some(guide as fn()),
        _ => None,
    };
    // `ffmpeg-skill trim in.mp4 ...`: a wish said as a verb
    let name = match edit::verb(&name).filter(|_| find(&name).is_none()) {
        Some(more) => {
            words.extend(more.iter().map(|s| s.to_string()));
            "edit".to_string()
        }
        None => name,
    };
    let Some(start) = own(&name)
        .or_else(|| find(&name))
        .or_else(|| features::find(&name))
    else {
        let near = ffskill::brand::close_match(
            &name,
            &TOOLS
                .iter()
                .map(|(n, _)| *n)
                .chain([
                    "edit", "make", "review", "record", "prove", "setup", "update", "doctor",
                    "tools", "mcp", "guide",
                ])
                .collect::<Vec<_>>(),
        );
        ffskill::args::set_call(&name, words);
        if let Some((_, call)) = MEANT.iter().find(|m| m.0.contains(&name.as_str())) {
            ffskill::args::refused(
                &format!("there is no tool {name:?}"),
                &[format!("write: ffmpeg-skill {call}")],
                None,
            );
        }
        let near = near.map_or(String::new(), |n| format!("; did you mean {n}?"));
        ffskill::args::refused(
            &format!("there is no tool {name:?}{near}"),
            &["ffmpeg-skill alone shows what there is".into()],
            None,
        );
    };
    ffskill::args::set_call(&name, words);
    // what works with files does not see the program change under it; a server that stays open starts one that does
    let works = !["setup", "update", "doctor", "tools", "guide", "mcp"].contains(&name.as_str());
    let _here = works.then(update::in_use);
    if !step && (works || name == "mcp") {
        update::by_itself(works);
    }
    let run = || {
        if matches!(name.as_str(), "edit" | "make") {
            again::begin(&name, &ffskill::args::argv());
        }
        start();
        ffskill::planfile::at_end();
    };
    if let Err(why) = std::panic::catch_unwind(run) {
        let said = why
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| why.downcast_ref::<&str>().copied());
        ffskill::state::defect(said.unwrap_or("it stopped without a word"));
    }
    ffskill::record::end(None, None);
    // `edit` and `make` come back here instead of leaving: what stood by in case they failed goes now
    ffskill::state::remove_temp_dirs();
}
