//! `setup speech` fetches a speech model once, `setup lyrics` what follows a song; `doctor` says in a few lines what works on this machine
//! and what to run for what does not.

// opens and names files with the system's own means: a lock, a log, the program itself put in place
#![allow(clippy::disallowed_methods)]

use crate::make::listen;
use ffskill::args::{Ty, Val, apply_common, common_of, opt, parse_optional_input, refused};
use ffskill::py::sha256_hex;
use ffskill::runner::{ffmpeg_encoders, ffmpeg_filters, ffmpeg_version, require_tool};
use ffskill::state::{die, die_hint, st};
use senses::letters::Letters;
use serde_json::json;
use std::path::Path;
use std::process::{Command, Stdio};

struct Model {
    name: &'static str,
    megabytes: u32,
    /// Where it is published, at one revision, so it is the same for everybody.
    from: &'static str,
    /// Its files: where each lies there, its size, and its SHA-256.
    files: &'static [(&'static str, u64, &'static str)],
}

#[rustfmt::skip]
const MODELS: &[Model] = &[
    Model {
        name: "small",
        megabytes: 250,
        from: "https://huggingface.co/onnx-community/whisper-small_timestamped/resolve/65caa70f294b46e1c33ff820aae6b16d048ab818",
        files: &[
            ("config.json", 2227, "457854d452f17661e197d74aee12b8e74fb75ba30ebfaa7426d0d61ea1e08a18"),
            ("generation_config.json", 3893, "f538b28220c6a6d6f1af1458d4141cacb4ef4963df3de98a19490440c412ddf0"),
            ("vocab.json", 1036584, "50d6a919f0a0601d56a04eb583c780d18553aa388254ba3158eb6a00f13e2c1a"),
            ("onnx/encoder_model_quantized.onnx", 92240498, "9f5635b596e6084045c7426ca6f6f99db8ce606ea895397c3b4a3c0aa3f9b070"),
            ("onnx/decoder_model_merged_quantized.onnx", 156795750, "c831996a6d5a535cf17447b0d7ecc36da6b72696e6fb906852ba6136b9199abb"),
        ],
    },
    Model {
        name: "base",
        megabytes: 78,
        from: "https://huggingface.co/onnx-community/whisper-base_timestamped/resolve/608c49e61301901684bc36cac8f74b95ff6b5a8e",
        files: &[
            ("config.json", 2243, "f4d0608f7d918166da7edb3e188de5ef1bfe70d9802e785d271fd88111e9cf4b"),
            ("generation_config.json", 3832, "61070cf8de25b1e9256e8e102ded49d8d24a8369ed36ef84fdf21549e68125a0"),
            ("vocab.json", 1036584, "50d6a919f0a0601d56a04eb583c780d18553aa388254ba3158eb6a00f13e2c1a"),
            ("onnx/encoder_model_quantized.onnx", 23159167, "2714484ebe1bae7c1646e8eadb768bb9d415cf11763466d21f23039a29c62e6f"),
            ("onnx/decoder_model_merged_quantized.onnx", 53712708, "cf9a8d5bcddc0917a0078135b484cedcaf44f28909cd91910abd29dced9171db"),
        ],
    },
];

/// What takes the voice out of a song, and what follows it letter by letter.
#[rustfmt::skip]
const LYRICS: &[Model] = &[
    Model {
        name: "spleeter 2stems",
        megabytes: 79,
        from: "https://huggingface.co/csukuangfj/sherpa-onnx-spleeter-2stems/resolve/7001ba316a615cacddb3f9ef3ec416661a277e26",
        files: &[
            ("vocals.onnx", 39318336, "bdc16ab6bf6117ddd4842c19e80e40e2be188fc555295064d424616b0224ac97"),
            ("accompaniment.onnx", 39318343, "671ace17acd3720674a2bc14de32ac6292453dec20d9eb0ba4255d4ad8e3d8c0"),
        ],
    },
    Model {
        name: "omnilingual asr ctc 300m",
        megabytes: 366,
        from: "https://huggingface.co/csukuangfj/sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-int8-2025-11-12/resolve/6abf1ece20cd2308bdb7d13cd78ec1c44fa4c094",
        files: &[
            ("tokens.txt", 86423, "a7a044c52cb29cbe8b0dc1953e92cefd4ca16b0ed968177b6beab21f9a7d0b31"),
            ("model.int8.onnx", 365352120, "e7c4e54ee4c4c47829cc6667d5d00ed8ea7bef1dcfeef0fce766f77752a2726c"),
        ],
    },
];

/// For curl: a connection that takes half a minute to come, or brings nothing for a whole one, has ended.
const STUCK: [&str; 6] = [
    "--connect-timeout",
    "30",
    "--speed-limit",
    "1",
    "--speed-time",
    "60",
];

/// Fetch `url` into `file` with what the system has; what went wrong, otherwise.
pub fn fetch(url: &str, file: &Path) -> Result<(), String> {
    use std::io::IsTerminal;
    let to = file.to_string_lossy().into_owned();
    let show = std::io::stderr().is_terminal();
    let bar = if show { "--progress-bar" } else { "-sS" };
    let quiet = if show { "--show-progress" } else { "-nv" };
    let shell = format!(
        "$ProgressPreference='SilentlyContinue'; Invoke-WebRequest -TimeoutSec 3600 -Uri '{url}' -OutFile '{}'",
        to.replace('\'', "''") // O'Brien has a home folder too
    );
    let ways: [(&str, Vec<&str>); 3] = [
        (
            "curl",
            [&["-fL", "--retry", "3"], &STUCK[..], &[bar, "-o", &to, url]].concat(),
        ),
        ("wget", vec!["-q", quiet, "-T", "60", "-O", &to, url]),
        ("powershell", vec!["-NoProfile", "-Command", &shell]),
    ];
    let mut why = String::from("neither curl nor wget is here");
    for (program, args) in ways {
        let ran = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(if show {
                Stdio::inherit()
            } else {
                Stdio::piped()
            })
            .output();
        match ran {
            Ok(r) if r.status.success() => return Ok(()),
            Ok(r) if show => why = format!("{program} ended with {}", r.status),
            Ok(r) => why = format!("{program}: {}", String::from_utf8_lossy(&r.stderr).trim()),
            Err(_) => {}
        }
    }
    Err(why)
}

pub fn setup() {
    const TOOL: &str = "setup";
    let flag =
        |name: &'static str, dest, help| opt(&[name], dest, Ty::Flag, help, Val::Bool(false));
    let mut opts = vec![
        flag(
            "--claude",
            "claude",
            "for Claude Code (default: every agent that is here)",
        ),
        flag("--cursor", "cursor", "for Cursor"),
        flag(
            "--codex",
            "codex",
            "for Codex; this and the next four read one folder, ~/.agents/skills",
        ),
        flag("--gemini", "gemini", "for Gemini CLI"),
        flag("--copilot", "copilot", "for GitHub Copilot"),
        flag("--opencode", "opencode", "for OpenCode"),
        flag("--muse", "muse", "for Muse Code"),
        flag("--all", "all", "for all of them"),
        flag(
            "--project",
            "project",
            "only for the project in this folder (.claude/skills)",
        ),
        opt(
            &["--dir"],
            "dir",
            Ty::Str,
            "into this folder of skills",
            Val::None,
        ),
        flag(
            "--no-ffmpeg",
            "no_ffmpeg",
            "do not install FFmpeg when it is missing",
        ),
        flag(
            "--uninstall",
            "uninstall",
            "remove installed files, keeping custom model directories",
        ),
        opt(
            &["--model"],
            "model",
            Ty::Str,
            "with `setup speech`: small (250 MB, hears better) or base (78 MB, quicker)",
            Val::Str("small".into()),
        ),
    ];
    opts.extend(common_of(&["dry_run", "json"], 18));
    let mut a = parse_optional_input(TOOL, &opts);
    apply_common(TOOL, &opts, &mut a);
    if a.input.is_empty() {
        return crate::install::run(&a);
    }
    if a.input == "lyrics" {
        if ffskill::args::given_flags().contains("--model") {
            refused(
                "--model chooses a speech model; setup lyrics fetches one set of models",
                &["ffmpeg-skill setup lyrics".into()],
                None,
            );
        }
        let folder = ffskill::lyrics::folder();
        return get(LYRICS, &folder, "what follows the words of a song");
    }
    if a.input != "speech" {
        refused(
            &format!("setup does not know {:?}", a.input),
            &["ffmpeg-skill setup sets everything up, ffmpeg-skill setup speech fetches the speech model, ffmpeg-skill setup lyrics what follows the words of a song".into()],
            None,
        );
    }
    let name = a.str("model").unwrap_or_default();
    let Some(m) = MODELS.iter().position(|m| m.name == name) else {
        die_hint(
            format!("there is no speech model {name:?} to fetch"),
            "--model small or --model base",
        );
    };
    let folder = listen::models().join(format!("whisper-{name}"));
    get(&MODELS[m..=m], &folder, &format!("whisper {name}"));
}

/// Fetch the files of `models` into `folder`, each once. `what`: the name they have together.
fn get(models: &[Model], folder: &Path, what: &str) {
    let own = |f: &str| folder.join(f.rsplit('/').next().unwrap_or(f));
    let right = |p: &Path, size: u64, sum: &str| {
        std::fs::metadata(p).is_ok_and(|x| x.len() == size)
            && std::fs::read(p).is_ok_and(|b| sha256_hex(&b) == sum)
    };
    if st().dry_run {
        let megabytes: u32 = models.iter().map(|m| m.megabytes).sum();
        println!("would fetch {megabytes} MB into {}", folder.display());
        return;
    }
    if let Err(e) = std::fs::create_dir_all(folder) {
        die(format!("{} cannot be made: {e}", folder.display()));
    }
    let mut fetched = 0;
    for (m, (file, size, sum)) in models
        .iter()
        .flat_map(|m| m.files.iter().map(move |f| (m, f)))
    {
        let to = own(file);
        if right(&to, *size, sum) {
            continue;
        }
        let part = to.with_extension(format!("{}.part", std::process::id()));
        if let Err(e) = fetch(&format!("{}/{file}", m.from), &part) {
            let _ = std::fs::remove_file(&part);
            die_hint(
                format!("{file} could not be fetched: {e}"),
                format!(
                    "or put the files of {} into {} by hand",
                    m.from,
                    folder.display()
                ),
            );
        }
        if !right(&part, *size, sum) {
            let _ = std::fs::remove_file(&part);
            die(format!(
                "{file} did not arrive as it was published: nothing was kept of it"
            ));
        }
        if let Err(e) = std::fs::rename(&part, &to) {
            die(format!("{} cannot be written: {e}", to.display()));
        }
        fetched += size;
    }
    if st().json {
        println!(
            "{}",
            json!({"status": "completed", "model": what, "folder": folder, "fetched_bytes": fetched})
        );
    } else {
        println!(
            "{what} is ready{}",
            if fetched == 0 { ", as it was" } else { "" }
        );
    }
}

/// `doctor` on a machine that has no FFmpeg, or half of one: what is missing, and what gets it.
fn without_ffmpeg(missing: &[&str]) -> ! {
    let way = crate::install::way_to_ffmpeg();
    if st().json {
        println!(
            "{}",
            json!({"status": "completed", "ready": false, "version": env!("CARGO_PKG_VERSION"), "ffmpeg": null, "missing": missing,
                   "run": way.is_ok().then_some("ffmpeg-skill setup"), "which_runs": way.as_ref().ok(), "why_not": way.as_ref().err()})
        );
    } else {
        let none = format!(
            "not ready: there is no {} on this machine",
            missing.join(" and no ")
        );
        match way {
            Ok(command) => println!("{none} -> ffmpeg-skill setup\nit runs: {command}"),
            Err(why) => println!("{none}\n{why}"),
        }
    }
    std::process::exit(1);
}

pub fn doctor() {
    const TOOL: &str = "doctor";
    let mut opts = vec![opt(
        &["--usage"],
        "usage",
        Ty::Flag,
        "count what FFMPEG_SKILL_USAGE_LOG recorded, as JSON (nothing is recorded until it is set)",
        Val::Bool(false),
    )];
    opts.extend(common_of(&["json"], 18));
    let mut a = parse_optional_input(TOOL, &opts);
    apply_common(TOOL, &opts, &mut a);
    if a.flag("usage") {
        return println!("{:#}", ffskill::record::counted());
    }
    let parts = ffskill::runner::parts();
    let missing: Vec<&str> = parts
        .iter()
        .filter(|p| p.path.is_none())
        .map(|p| p.name)
        .collect();
    // the old one first, as `setup` does: it installs nothing beside it
    if let Some(p) = parts.iter().find(|p| p.too_old) {
        ffskill::runner::refuse_old(p.name, p.version);
    }
    if !missing.is_empty() {
        without_ffmpeg(&missing);
    }
    // two builds on one PATH: each says its own
    let of = |p: &ffskill::runner::Part| format!("{}.{}", p.version.0, p.version.1);
    let (own, probe) = (of(&parts[0]), of(&parts[1]));
    let (ffmpeg, _) = (require_tool("ffmpeg"), require_tool("ffprobe"));
    let (major, minor) = ffmpeg_version();
    let release = st().ffmpeg_version.is_some_and(|v| v.1);
    let untested = ffskill::runner::untested((major, minor), release);
    let (encoders, filters) = (ffmpeg_encoders(), ffmpeg_filters());
    let lacks = |all: &std::collections::HashSet<String>, wanted: &[(&str, &str)]| -> Vec<String> {
        wanted
            .iter()
            .filter(|(n, _)| !all.contains(*n))
            .map(|(n, what)| format!("{n} ({what})"))
            .collect()
    };
    let mut missing = lacks(
        &encoders,
        &[
            ("libx264", "mp4"),
            ("aac", "its sound"),
            ("libmp3lame", "mp3"),
            ("libvpx-vp9", "webm"),
            ("libopus", "webm's sound"),
        ],
    );
    missing.extend(lacks(
        &filters,
        &[
            ("overlay", "captions and logos"),
            ("zscale", "HDR"),
            ("scdet", "finding cuts"),
            ("paletteuse", "gif"),
        ],
    ));
    let model = listen::model(None).map(|m| m.0);
    let mut letters = Letters::new("ja", &[]);
    let style = editing::style::Style::caption(40.0);
    let scripts = [
        ("Japanese", "日本語"),
        ("Chinese", "简体字"),
        ("Korean", "한국어"),
        ("Arabic", "العربية"),
        ("Hindi", "हिन्दी"),
        ("Thai", "ภาษาไทย"),
    ];
    let without: Vec<&str> = scripts
        .iter()
        .filter(|(_, t)| !letters.line(&[t], &style).missing.is_empty())
        .map(|s| s.0)
        .collect();
    let (skilled, older) = crate::install::installed();
    let version = env!("CARGO_PKG_VERSION");
    let needed =
        ["libx264", "aac"].iter().all(|e| encoders.contains(*e)) && filters.contains("overlay");
    let open = ffskill::sandbox::open_here();
    if st().json {
        println!(
            "{}",
            json!({"status": "completed", "ready": needed, "version": version, "skill": skilled, "skill_of_another_version": older, "sandbox": open.is_none(), "no_sandbox_because": open, "ffmpeg": own, "ffmpeg_path": ffmpeg, "ffprobe": probe, "missing": missing, "speech": model, "lyrics": ffskill::lyrics::ready(), "no_font_for": without})
        );
    } else {
        println!(
            "{}",
            if needed {
                format!("ready: ffmpeg-skill {version}")
            } else {
                "not ready: this ffmpeg lacks what an mp4 needs".into()
            }
        );
        println!(
            "ffmpeg {own}, {ffmpeg}{}{}",
            if own == probe {
                String::new()
            } else {
                format!("; ffprobe is of another build, {probe}")
            },
            if missing.is_empty() {
                String::new()
            } else {
                format!("; without {}", missing.join(", "))
            }
        );
        if let Some((_, why)) = &untested {
            println!("it is {why}");
        }
        println!(
            "sandbox: {}",
            open.map_or(
                "FFmpeg sees only the files of its own run, and no network".into(),
                |why| format!("none, FFmpeg runs as any program does ({why})")
            )
        );
        println!("{}", model.map_or("speech: no model yet, so no captions from what is said -> ffmpeg-skill setup speech".into(), |m| format!("speech: {m}")));
        if ffskill::lyrics::ready() {
            println!("lyrics: ready to follow a song");
        }
        if !without.is_empty() {
            println!("letters: no font for {}", without.join(", "));
        }
        match (skilled.is_empty(), older.is_empty()) {
            (true, true) => println!("skill: no agent has it yet -> ffmpeg-skill setup"),
            (false, _) => println!("skill: {}", skilled.join(", ")),
            _ => {}
        }
        if !older.is_empty() {
            println!(
                "skill: {} has another version's -> ffmpeg-skill setup",
                older.join(", ")
            );
        }
    }
    if !needed {
        std::process::exit(1);
    }
}
