//! A command line as somebody wrote it: which ffmpeg runs are in it, and of each the files that go in, the
//! files that come out and what is said about them.

/// `-c:v libx264`: the name without its dash, and the value where it takes one.
#[derive(Clone, Debug, PartialEq)]
pub struct Opt {
    pub name: String,
    pub value: Option<String>,
}

impl Opt {
    /// The name without the stream it is for.
    pub fn base(&self) -> &str {
        self.name.split(':').next().unwrap_or("")
    }

    /// v, a or s when it is for one kind of stream only.
    pub fn kind(&self) -> Option<char> {
        let of = self.name.split(':').nth(1)?.chars().next()?;
        "vVas".contains(of).then(|| of.to_ascii_lowercase())
    }

    pub fn value(&self) -> &str {
        self.value.as_deref().unwrap_or("")
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct File {
    pub path: String,
    pub opts: Vec<Opt>,
}

impl File {
    /// The last one said counts.
    pub fn get(&self, base: &str) -> Option<&str> {
        let one = self.opts.iter().rev().find(|o| o.base() == base)?;
        Some(one.value())
    }

    pub fn has(&self, base: &str) -> bool {
        self.opts.iter().any(|o| o.base() == base)
    }
}

/// One run of ffmpeg, or of this program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Command {
    /// The words behind `ffmpeg-skill`; nothing for ffmpeg itself.
    pub own: Vec<String>,
    pub all: Vec<Opt>,
    pub inputs: Vec<File>,
    pub outputs: Vec<File>,
}

/// Options that stand alone. All others take the next word.
#[rustfmt::skip]
const ALONE: &[&str] = &[
    "y", "n", "stats", "hide_banner", "stdin", "vn", "an", "sn", "dn", "shortest", "copyts", "start_at_zero", "re",
    "accurate_seek", "ignore_unknown", "copy_unknown", "xerror", "benchmark", "benchmark_all", "dump", "hex",
    "bitexact", "autorotate", "autoscale", "find_stream_info", "report", "vstats", "psnr", "qphist", "deinterlace",
    "intra", "auto_conversion_filters", "debug_ts", "fix_sub_duration", "fix_sub_duration_heartbeat", "recast_media",
    "print_graphs", "copyinkf", "apad_none",
];

/// Options about the whole run, wherever they stand.
#[rustfmt::skip]
const OF_ALL: &[&str] = &[
    "filter_complex", "lavfi", "filter_complex_script", "y", "n", "hide_banner", "loglevel", "v", "stats", "progress",
    "stdin", "report", "benchmark", "benchmark_all", "copyts", "start_at_zero", "vsync", "init_hw_device",
    "filter_hw_device", "filter_threads", "filter_complex_threads", "abort_on", "max_error_rate", "xerror", "cpuflags",
    "stats_period", "auto_conversion_filters", "dump", "hex", "debug_ts", "vstats", "vstats_file", "copytb",
    "frame_drop_threshold", "dts_delta_threshold", "dts_error_threshold", "print_graphs", "print_graphs_file",
];

fn alone(base: &str) -> bool {
    let plain = base.strip_prefix("no").unwrap_or(base);
    ALONE.contains(&base) || ALONE.contains(&plain)
}

/// What a line holds: words, and what stands between two programs.
#[derive(Clone, Debug, PartialEq)]
enum Piece {
    Word(String),
    Between(String),
}

/// A line as a shell reads it, without running anything.
fn pieces(line: &str) -> Result<Vec<Piece>, String> {
    let mut out = vec![];
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut it = line.chars().peekable();
    let end = |word: &mut Option<String>, out: &mut Vec<Piece>| {
        out.extend(word.take().map(Piece::Word));
    };
    while let Some(c) = it.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None | Some('"'), '$' | '`') if it.peek().is_some_and(|n| !n.is_whitespace()) => {
                let name: String = it.clone().take_while(|c| c.is_alphanumeric()).collect();
                return Err(format!(
                    "{c}{name} is not known here: write out what it stands for"
                ));
            }
            // at the end of a line it says that the next one belongs to it, on every system
            (None | Some('"'), '\\') if matches!(it.peek(), Some('\n' | '\r')) => {
                it.next_if_eq(&'\r');
                it.next_if_eq(&'\n');
            }
            // a Windows path is no escape
            (None | Some('"'), '\\') if cfg!(windows) && it.peek() != Some(&'"') => {
                word.get_or_insert_default().push(c)
            }
            (None, '\\') => match it.next() {
                None => {}
                Some(c) => word.get_or_insert_default().push(c),
            },
            (Some('"'), '\\') => match it.next() {
                Some(c @ ('"' | '\\' | '$' | '`')) => word.get_or_insert_default().push(c),
                Some(c) => word.get_or_insert_default().extend(['\\', c]),
                None => {}
            },
            (None, '#') if word.is_none() => while it.next_if(|c| *c != '\n').is_some() {},
            (None, '\n' | ';') => {
                end(&mut word, &mut out);
                out.push(Piece::Between(";".into()));
            }
            (None, '&' | '|') => {
                end(&mut word, &mut out);
                let twice = it.next_if_eq(&c).is_some();
                out.push(Piece::Between(if twice {
                    format!("{c}{c}")
                } else {
                    c.to_string()
                }));
            }
            (None, '>' | '<') => {
                // where messages go does not matter here: 2>&1, 2> /dev/null, &> log.txt
                if word
                    .as_ref()
                    .is_some_and(|w| w.chars().all(|c| c.is_ascii_digit()))
                {
                    word = None;
                }
                end(&mut word, &mut out);
                it.next_if_eq(&c);
                it.next_if_eq(&'&');
                while it.next_if(|c| *c == ' ').is_some() {}
                while it
                    .next_if(|c| !c.is_whitespace() && !";|&".contains(*c))
                    .is_some()
                {}
            }
            (None, c) if c.is_whitespace() => end(&mut word, &mut out),
            _ => word.get_or_insert_default().push(c),
        }
    }
    end(&mut word, &mut out);
    match quote {
        Some(q) => Err(format!("a quote is still open at the end: {q}")),
        None => Ok(out),
    }
}

/// The runs of ffmpeg in what was asked, and the other programs in it, which are not run.
pub fn commands(words: &[String]) -> Result<(Vec<Command>, Vec<String>), String> {
    let all = match words {
        [one] if one.contains(char::is_whitespace) => pieces(one)?,
        many => many.iter().cloned().map(Piece::Word).collect(),
    };
    let (mut runs, mut others) = (vec![], vec![]);
    for part in all.split(|p| matches!(p, Piece::Between(_))) {
        let words: Vec<String> = part
            .iter()
            .filter_map(|p| match p {
                Piece::Word(w) => Some(w.clone()),
                Piece::Between(_) => None,
            })
            .collect();
        let program = |w: &String| {
            let name = w.rsplit(['/', '\\']).next().unwrap_or(w).to_lowercase();
            name.trim_end_matches(".exe").to_string()
        };
        let is = |w: &String| matches!(program(w).as_str(), "ffmpeg" | "ffmpeg-skill");
        // time ffmpeg, nice -n 19 ffmpeg, FOO=1 ffmpeg, npx ffmpeg-skill
        match words.iter().take(4).position(is) {
            Some(at) if program(&words[at]) == "ffmpeg-skill" => runs.push(ours(&words[at + 1..])?),
            Some(at) => runs.push(read(&words[at + 1..])?),
            None if words.is_empty() => {}
            None => others.push(words.join(" ")),
        }
    }
    if runs.is_empty() {
        return Err("there is no ffmpeg in it".into());
    }
    Ok((runs, others))
}

/// A call of this program: every word that names a file goes in, and what stands behind -o comes out.
fn ours(words: &[String]) -> Result<Command, String> {
    let mut c = Command {
        own: words.to_vec(),
        ..Command::default()
    };
    for (i, w) in words.iter().enumerate() {
        let before = i.checked_sub(1).map_or("", |b| words[b].as_str());
        if matches!(before, "-o" | "--output") {
            c.outputs.push(File {
                path: w.clone(),
                ..File::default()
            });
            continue;
        }
        // in.mp4@5-12: a stretch of it
        let path = w.split('@').next().unwrap_or(w);
        let path = if std::path::Path::new(w).is_file() {
            w
        } else {
            path
        };
        let words_only = [
            ".srt", ".vtt", ".ass", ".txt", ".json", ".ttf", ".otf", ".cube",
        ];
        let small = path.to_lowercase();
        if std::path::Path::new(path).is_file() && !words_only.iter().any(|e| small.ends_with(e)) {
            c.inputs.push(File {
                path: path.to_string(),
                ..File::default()
            });
        }
    }
    match (c.inputs.is_empty(), c.outputs.is_empty()) {
        (true, _) => Err("no file of the call is there".into()),
        (_, true) => Err("say with -o what the call writes".into()),
        _ => Ok(c),
    }
}

fn read(words: &[String]) -> Result<Command, String> {
    let mut c = Command::default();
    let mut said: Vec<Opt> = vec![];
    let mut it = words.iter();
    while let Some(w) = it.next() {
        let name = w.strip_prefix('-').filter(|n| !n.is_empty());
        let Some(name) = name else {
            c.outputs.push(File {
                path: w.clone(),
                opts: std::mem::take(&mut said),
            });
            continue;
        };
        // -/filter_complex FILE: what the file says
        let (name, from_file) = match name.strip_prefix('/') {
            Some(n) => (n, true),
            None => (name, false),
        };
        let base = name.split(':').next().unwrap_or("");
        let value = match alone(base) {
            true => None,
            false => {
                let next = it.next();
                Some(next.ok_or(format!("nothing is said after {w}"))?.clone())
            }
        };
        if base == "i" {
            c.inputs.push(File {
                path: value.unwrap_or_default(),
                opts: std::mem::take(&mut said),
            });
            continue;
        }
        let script = from_file || matches!(base, "filter_complex_script" | "filter_script");
        let opt = Opt {
            name: if script {
                format!("/{}", name.replace("_script", ""))
            } else {
                name.to_string()
            },
            value,
        };
        if OF_ALL.contains(&base.strip_prefix("no").unwrap_or(base)) || OF_ALL.contains(&base) {
            c.all.push(opt);
        } else {
            said.push(opt);
        }
    }
    if c.outputs.is_empty() {
        return Err("the command writes nothing: there is no file at its end".into());
    }
    if !said.is_empty() {
        let last = &said[0].name;
        return Err(format!(
            "-{last} stands behind the last file, where ffmpeg does not look at it"
        ));
    }
    Ok(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(line: &str) -> Command {
        commands(&[line.to_string()]).unwrap().0.remove(0)
    }

    #[test]
    fn a_command_is_what_goes_in_and_what_comes_out() {
        let c = one(
            "ffmpeg -y -hide_banner -ss 10 -i 'my film.mp4' -i logo.png -filter_complex \
             \"[0:v][1:v]overlay=10:10[v]\" -map '[v]' -map 0:a -c:v libx264 -an out.mp4 2>&1",
        );
        assert_eq!(c.inputs.len(), 2);
        assert_eq!(c.inputs[0].path, "my film.mp4");
        assert_eq!(c.inputs[0].get("ss"), Some("10"));
        let g = c.all.iter().find(|o| o.name == "filter_complex").unwrap();
        assert_eq!(g.value(), "[0:v][1:v]overlay=10:10[v]");
        let o = &c.outputs[0];
        assert_eq!((o.path.as_str(), o.get("c")), ("out.mp4", Some("libx264")));
        assert_eq!(o.opts[2].kind(), Some('v'));
        assert!(o.has("an") && !o.has("y"));
    }

    #[test]
    fn several_runs_and_lines_are_taken_apart() {
        let line = "cd clips && ffmpeg -i a.mp4 -t 5 p1.mp4; # first\nffmpeg -i a.mp4 \\\n  -ss 5 p2.mp4 2>/dev/null | cat";
        let (runs, others) = commands(&[line.to_string()]).unwrap();
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[1].outputs[0].path, "p2.mp4");
        assert_eq!(others, ["cd clips", "cat"]);
        // as words, as a shell hands them over
        let words = ["ffmpeg", "-i", "a b.mp4", "-vf", "scale=2:2", "o.mp4"].map(String::from);
        assert_eq!(commands(&words).unwrap().0[0].inputs[0].path, "a b.mp4");
    }

    #[test]
    fn what_cannot_be_read_is_said() {
        let why = |line: &str| commands(&[line.to_string()]).unwrap_err();
        assert!(why("ffmpeg -i $IN o.mp4").contains("$IN is not known here"));
        assert!(why("ffmpeg -i 'a.mp4 o.mp4").contains("quote"));
        assert!(why("ffmpeg -i a.mp4 -vf").contains("nothing is said after -vf"));
        assert!(why("ffmpeg -i a.mp4 o.mp4 -crf 18").contains("behind the last file"));
        assert!(why("convert a.png b.png").contains("no ffmpeg"));
        assert!(why("ffmpeg -i a.mp4 -c copy").contains("writes nothing"));
    }
}
