//! `prove`: what a command would make, before it touches a file. The command is run on doubles: films whose
//! pictures say which picture they are and whose sound says which second it is. What comes out tells which
//! second of which file is seen and heard when, whatever the command does to them.

mod command;
mod graph;
mod read;
mod run;
mod say;
mod stand;
mod tried;

use command::{Command, File};
use ffskill::runner::{Output, make_temp_dir, remove_temp_dir, run_quiet};
use ffskill::state::st;
use serde_json::{Value, json};
use stand::Stands;
use std::collections::BTreeMap;

const HELP: &str = "\
ffmpeg-skill prove [--json] COMMAND

What an ffmpeg command would make, before it is run: which second of which file is seen and heard when, how
large and how long it gets, whether the sound stays with the picture. The command runs on doubles that stand
in for your files, mostly in a second or two; nothing is read or written but them.

  ffmpeg-skill prove \"ffmpeg -ss 10 -i in.mp4 -t 5 -c copy out.mp4\"
  ffmpeg-skill prove \"ffmpeg -i a.mp4 -t 5 p1.mp4 && ffmpeg -i p1.mp4 -vf hflip out.mp4\"
  ffmpeg-skill prove ffmpeg -i in.mp4 -vf trim=10:12 out.mp4     (words as they are, without quotes)

  --json   the same as a document

What goes by the content (silenceremove, select by scene, chromakey) and how it looks (colours, sharpness,
quality) cannot be seen on a double: it is named, and the rest is proven. How fine it sees is tried each time: what came
out is spoilt on purpose, and the answer says from which shift on that would have been noticed.";

pub fn main() {
    let words = ffskill::args::argv();
    let own = words.iter().take_while(|w| w.starts_with("--")).count();
    let (own, words) = words.split_at(own);
    // behind a whole command in one word it can only be this program's
    let behind = words.len() == 2 && words[1] == "--json" && words[0].contains(char::is_whitespace);
    let words = if behind { &words[..1] } else { words };
    if words.is_empty() || own.iter().any(|w| w == "--help") || words[0] == "-h" {
        println!("{HELP}");
        std::process::exit(if own.is_empty() && words.is_empty() {
            2
        } else {
            0
        });
    }
    if let Some(w) = own.iter().find(|w| !["--json", "--"].contains(&w.as_str())) {
        ffskill::args::refused(
            &format!("prove has no {w}"),
            &["options of the command stand behind the word ffmpeg".into()],
            None,
        );
    }
    st().json = behind || own.iter().any(|w| w == "--json");
    let (runs, others) = command::commands(words)
        .unwrap_or_else(|why| ffskill::args::refused(&why, &[], Some("command_unreadable")));
    let dir = make_temp_dir("prove-");
    let began = std::time::Instant::now();
    let proven = prove(&runs, &dir);
    let seconds = began.elapsed().as_secs_f64();
    remove_temp_dir(&dir);
    let Proven { told, left_out } = proven.unwrap_or_else(|why| {
        ffskill::args::refused(&why, &[], Some("not_provable"));
    });
    let mut left_out = left_out;
    left_out.extend(others.iter().map(|o| format!("not run: {o}")));
    let ok = told.iter().all(Result::is_ok);
    if st().json {
        let all: Vec<Value> = told
            .iter()
            .map(|t| match t {
                Ok(t) => t.json.clone(),
                Err(why) => json!({"error": why}),
            })
            .collect();
        let doc = json!({
            "status": if ok { "ok" } else { "error" },
            "outputs": all,
            "not_shown": left_out,
            "proven_in_seconds": (seconds * 10.0).round() / 10.0,
        });
        println!("{doc:#}");
    } else {
        for t in &told {
            match t {
                Ok(t) => {
                    println!("{}", t.head);
                    let wide = t.lines.iter().map(|l| l.0.len()).max().unwrap_or(0);
                    for (when, what) in &t.lines {
                        println!("  {when:wide$}  {what}");
                    }
                    for m in &t.mind {
                        println!("  ! {m}");
                    }
                    if let Some(l) = &t.noticed {
                        println!("  would have been noticed: {l}");
                    }
                    if let Some(l) = &t.missed {
                        println!("  ! would not have been noticed here: {l}");
                    }
                }
                Err(why) => println!("ffmpeg refuses it: {why}"),
            }
        }
        for l in &left_out {
            println!("not shown: {l}");
        }
        if ok {
            println!("proven on doubles in {seconds:.1} s; no file was touched");
        }
    }
    if !ok {
        std::process::exit(1);
    }
}

struct Proven {
    told: Vec<Result<say::Told, String>>,
    left_out: Vec<String>,
}

fn prove(runs: &[Command], dir: &str) -> Result<Proven, String> {
    // files that a run makes are no doubles: the next run reads what was made
    let mut made_here: Vec<String> = vec![];
    let mut files: Vec<File> = vec![];
    let mut later: Vec<String> = vec![];
    for r in runs {
        for f in &r.inputs {
            let named: Vec<File> = match f.get("f") {
                Some("concat") => {
                    ffskill::bounds::refuse_input_outside(&f.path);
                    let all = run::listed(f)?;
                    let one = |(path, _)| File { path, opts: vec![] };
                    all.into_iter().map(one).collect()
                }
                _ => vec![f.clone()],
            };
            for n in named {
                if made_here.contains(&run::same(&n.path)) {
                    later.push(run::same(&n.path));
                    continue;
                }
                if n.get("f") != Some("lavfi") {
                    if let Some(parts) = n.path.strip_prefix("concat:")
                        && let Some(one) = parts.split('|').find(|p| {
                            let end = p.rsplit('.').next().unwrap_or("").to_lowercase();
                            ["mp4", "m4a", "m4v", "mov"].contains(&end.as_str())
                        })
                    {
                        return Err(format!(
                            "concat: puts the bytes of files behind each other, and of files like {one} only the first \
                             plays: name them in a list (-f concat -i list.txt), or join them with the filter concat"
                        ));
                    }
                    if ffskill::runner::looks_like_url(&n.path) || n.path == "-" {
                        return Err(format!("{} is no file: only files have doubles", n.path));
                    }
                    ffskill::bounds::refuse_input_outside(&n.path);
                }
                files.push(n);
            }
        }
        made_here.extend(r.outputs.iter().map(|o| run::same(&o.path)));
    }
    let read: Vec<&File> = files.iter().collect();
    let ours = runs.iter().any(|r| !r.own.is_empty());
    let mut stands = Stands::new(&read, dir, ours)?;
    for f in runs.iter().flat_map(|r| &r.inputs) {
        if f.get("f") == Some("concat")
            && let Ok(parts) = run::listed(f)
        {
            let cut = parts.iter().filter(|p| p.1.contains("point"));
            cut.for_each(|(path, _)| stands.weave(path));
        }
    }
    let mut left_out: Vec<String> = stands
        .all
        .iter()
        .filter(|s| s.itself && s.size.0 > 0)
        .map(|s| format!("{} is see-through in places: it goes in itself", s.name))
        .collect();
    let mut made = BTreeMap::new();
    let mut told = vec![];
    for (n, c) in runs.iter().enumerate() {
        let b = match c.own.is_empty() {
            true => run::build(c, &stands, &made, &later, dir, n)?,
            false => run::ours(c, &stands, dir, n)?,
        };
        left_out.extend(b.told);
        // once on doubles that say when, and at the same time on doubles that say where
        let where_ = elsewhere(&b.words, &stands, dir);
        let go = |words: Vec<String>, name: &str| match c.own.is_empty() {
            true => run_quiet(words),
            false => ourselves(&words, &format!("{dir}/{name}")),
        };
        let log = std::thread::scope(|s| {
            let places = s.spawn(|| go(where_, "seen2"));
            let log = go(b.words, "seen1");
            let _ = places.join();
            log
        });
        if log.code != 0 {
            told.push(Err(refusal(&log, &stands, dir)));
            break;
        }
        for (k, m) in b.made.iter().enumerate() {
            made.insert(run::same(&m.path), m.file.clone());
            let nothing = ["-", "/dev/null", "NUL"].contains(&m.path.as_str());
            // a first pass writes nothing, and a file the next run reads is told with that one
            if nothing && runs.len() > 1 || later.contains(&run::same(&m.path)) {
                continue;
            }
            let size = match m.whole {
                true => read::whole_size(&m.file),
                false => read::size(&log.stderr, &m.scaler),
            };
            let seen = read::read(&m.file, &m.path, &stands);
            let middles: Vec<f64> = seen.seen.iter().map(|r| (r.from + r.to) / 2.0).collect();
            let shapes = match m.copied || seen.pictures == 0 {
                true => vec![],
                false => read::shapes(&twin(&m.file), &stands, &middles),
            };
            let one = say::one(c, k, m, (size, &seen, &shapes), &stands, &left_out);
            let tried = match one.json["ends"].as_bool() {
                Some(true) => tried::tried(&m.file, &seen, &stands, dir),
                _ => None,
            };
            told.push(Ok(one.with(tried)));
        }
    }
    left_out.sort();
    left_out.dedup();
    Ok(Proven { told, left_out })
}

/// This program once more, for one call: what it keeps of what it saw is thrown away with the doubles.
fn ourselves(words: &[String], cache: &str) -> Output {
    for folder in words.iter().filter_map(|w| Some(w.rsplit_once('/')?.0)) {
        if folder.contains("/where") {
            let _ = std::fs::create_dir_all(folder);
        }
    }
    let [_, name, rest @ ..] = words else {
        return Output::default();
    };
    let env = [("FFMPEG_SKILL_CACHE", cache.to_string())];
    let (code, stdout, stderr) = ffskill::runner::run_tool_env(name, rest, &env);
    let said = |l: &str| match l.strip_prefix("error: ") {
        Some(l) => format!("[error] {l}"),
        None => l.to_string(),
    };
    Output {
        code: code.into(),
        stdout,
        stderr: stderr.lines().map(said).collect::<Vec<_>>().join("\n"),
        ..Output::default()
    }
}

/// The file of the other run that belongs to this one.
fn twin(file: &str) -> String {
    match file.rsplit_once("/out") {
        Some((dir, rest)) => format!("{dir}/where{rest}"),
        None => file.into(),
    }
}

/// The same command on the doubles that say where.
fn elsewhere(words: &[String], s: &Stands, dir: &str) -> Vec<String> {
    let one = |w: &str| {
        // in.mp4@5-12 is a stretch of it
        let own = s.all.iter().filter(|o| !o.itself).find_map(|o| {
            let rest = w.strip_prefix(&o.file)?;
            let places = &o.places.as_ref()?.0;
            (rest.is_empty() || rest.starts_with('@')).then(|| format!("{places}{rest}"))
        });
        match own {
            Some(p) => p,
            None if w.starts_with(&format!("{dir}/out")) => twin(w),
            None => w.to_string(),
        }
    };
    let list = format!("{dir}/list");
    let all = words.iter().map(|w| {
        if !w.starts_with(&list) {
            return one(w);
        }
        let to = w.replacen("/list", "/names", 1);
        let text = std::fs::read_to_string(w).unwrap_or_default();
        let lines = text.lines().map(|l| {
            let name = l.strip_prefix("file '").and_then(|l| l.strip_suffix('\''));
            name.map_or(l.to_string(), |n| format!("file '{}'", one(n)))
        });
        let _ = ffskill::files::own(&to, lines.collect::<Vec<_>>().join("\n"));
        to
    });
    all.collect()
}

/// Why ffmpeg would not do it, with the names the files really have.
fn refusal(log: &Output, s: &Stands, dir: &str) -> String {
    let mut lines: Vec<String> = vec![];
    for l in log.stderr.lines() {
        let Some((_, said)) = l
            .split_once("[error] ")
            .or_else(|| l.split_once("[fatal] "))
        else {
            continue;
        };
        let mut said = said.to_string();
        for one in s.all.iter().filter(|o| !o.itself) {
            said = said.replace(&one.file, &one.name);
        }
        // what the proof put into the command is nobody's mistake
        let said = said
            .replace(&format!("{dir}/"), "")
            .replace(":flags=neighbor", "");
        let said = match said.split_once(",scale@proof") {
            Some((mine, rest)) => {
                let end = "format=yuv444p";
                let after = rest.find(end).map_or("", |i| &rest[i + end.len()..]);
                match after.split_once(" around: ") {
                    Some((quote, _)) => format!("{mine}{quote}"),
                    None => format!("{mine}{after}"),
                }
            }
            None => said,
        };
        if !lines.contains(&said) {
            lines.push(said);
        }
    }
    lines.truncate(4);
    match lines.is_empty() {
        true => "it ended without saying why".into(),
        false => lines.join("\n  "),
    }
}
