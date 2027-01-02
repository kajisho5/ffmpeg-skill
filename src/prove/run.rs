//! The command as it is run for the proof: the doubles go in, and of what comes out only what is needed to
//! read it is kept. Everything that says what is where and when stays as it was written.

use super::command::{Command, File, Opt};
use super::graph::{self, Filter, Graph};
use super::read::{HIGH, WIDE};
use super::stand::Stands;
use std::collections::BTreeMap;

/// Options of an input that move something, or that it cannot be read without.
#[rustfmt::skip]
const INTO: &[&str] = &[
    "ss", "sseof", "t", "to", "itsoffset", "itsscale", "stream_loop", "r", "framerate", "loop", "ignore_loop",
    "start_number", "pattern_type", "accurate_seek", "noaccurate_seek", "seek_timestamp", "autorotate", "noautorotate",
    "display_rotation", "display_hflip", "display_vflip", "an", "vn", "apply_cropping", "copyts",
];
/// ... and those a made-up source needs.
const MADE_UP: &[&str] = &[
    "f",
    "video_size",
    "s",
    "pix_fmt",
    "pixel_format",
    "ar",
    "ac",
    "sample_rate",
    "channels",
];
/// Options of an output that say what is in it and when.
#[rustfmt::skip]
const OUT_OF: &[&str] = &[
    "ss", "t", "to", "frames", "vframes", "aframes", "r", "fpsmax", "fps_mode", "shortest", "shortest_buf_duration",
    "apad", "async", "avoid_negative_ts", "output_ts_offset", "enc_time_base", "copyinkf", "copypriorss", "autoscale",
    "noautoscale", "an", "vn", "bitexact", "display_rotation",
];
/// Options that do not change what comes out when: nobody has to be told that they were left out.
#[rustfmt::skip]
const ELSE: &[&str] = &[
    "crf", "preset", "tune", "profile", "level", "b", "ab", "vb", "maxrate", "minrate", "bufsize", "g", "keyint_min",
    "sc_threshold", "bf", "refs", "pix_fmt", "movflags", "metadata", "map_metadata", "map_chapters", "q", "qscale", "qp",
    "cq", "rc", "x264-params", "x264opts", "x265-params", "svtav1-params", "aom-params", "cpu-used", "row-mt", "tile-columns",
    "tiles", "tag", "vtag", "atag", "threads", "color_primaries", "color_trc", "colorspace", "color_range", "strict",
    "brand", "disposition", "id3v2_version", "write_id3v1", "write_xing", "compression_level", "ar", "ac", "channel_layout",
    "ch_layout", "sample_fmt", "aac_coder", "cutoff", "field_order", "flags", "flags2", "fflags", "hwaccel",
    "hwaccel_device", "hwaccel_output_format", "vaapi_device", "extra_hw_frames", "f", "force_key_frames", "coder",
    "trellis", "me_method", "subq", "me_range", "qmin", "qmax", "qcomp", "qdiff", "deadline", "lag-in-frames",
    "auto-alt-ref", "quality", "speed", "usage", "global_quality", "allow_sw", "realtime", "c", "codec", "vcodec", "acodec",
    "scodec", "vf", "af", "filter", "map", "s", "aspect", "sn", "dn", "pass", "passlogfile", "max_muxing_queue_size",
    "video_track_timescale", "use_editlist", "thread_queue_size", "probesize", "analyzeduration", "re", "readrate", "loop",
    "plays", "final_delay", "sws_flags", "psy-rd", "aq-mode", "aq-strength", "rc-lookahead", "open_gop", "closed_gop",
    "vbr", "application", "frame_duration", "update", "start_number", "stats", "muxdelay", "muxpreload", "safe",
    "discard", "guess_layout_max", "dcodec", "bits_per_raw_sample", "lossless", "write_tmcd", "timecode", "itsoffset",
];

/// One file of the proof.
pub struct Made {
    /// As it is called in the command.
    pub path: String,
    pub file: String,
    /// It was written as large as it is, because its pictures were copied or a later run reads it.
    pub whole: bool,
    pub copied: bool,
    /// The name of the scaler that says how large it was.
    pub scaler: String,
    /// The proof stops it here: it has no end of its own.
    pub cap: Option<f64>,
}

pub struct Built {
    pub words: Vec<String>,
    pub made: Vec<Made>,
    /// What the proof cannot show.
    pub told: Vec<String>,
}

pub fn same(path: &str) -> String {
    path.strip_prefix("./").unwrap_or(path).to_string()
}

/// Files a list for `-f concat` names, and what else it says about them.
pub fn listed(list: &File) -> Result<Vec<(String, String)>, String> {
    let text = std::fs::read_to_string(&list.path).map_err(|_| {
        format!(
            "{} is not there yet: write the list first, then the command can be proven",
            list.path
        )
    })?;
    let folder = std::path::Path::new(&list.path).parent();
    let mut out: Vec<(String, String)> = vec![];
    for l in text.lines().map(str::trim) {
        let (what, rest) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
        match what {
            "file" => {
                let name = graph::plain(rest);
                let path = match folder {
                    Some(f)
                        if !f.as_os_str().is_empty()
                            && std::path::Path::new(&name).is_relative() =>
                    {
                        f.join(&name).to_string_lossy().into_owned()
                    }
                    _ => name,
                };
                out.push((path, String::new()));
            }
            "inpoint" | "outpoint" | "duration" => {
                if let Some(o) = out.last_mut() {
                    o.1 += &format!("{l}\n");
                }
            }
            _ => {}
        }
    }
    match out.is_empty() {
        true => Err(format!("{} names no file", list.path)),
        false => Ok(out),
    }
}

/// What is said for one kind of stream, whichever way it is written.
fn said<'a>(f: &'a File, kind: char, short: &str, long: &[&str]) -> Option<&'a Opt> {
    f.opts.iter().rev().find(|o| {
        let base = o.base();
        base == short || long.contains(&base) && o.kind().is_none_or(|k| k == kind)
    })
}

fn copied(f: &File, kind: char) -> bool {
    let short = format!("{kind}codec");
    said(f, kind, &short, &["c", "codec"]).is_some_and(|o| o.value() == "copy")
}

/// The words of a filter option; a file that holds them is read.
fn filters(o: &Opt) -> Result<Graph, String> {
    let text = match o.name.starts_with('/') {
        true => {
            let from = o.value();
            ffskill::bounds::refuse_input_outside(from);
            std::fs::read_to_string(from).map_err(|e| format!("{from}: {e}"))?
        }
        false => o.value().to_string(),
    };
    let g = graph::read(&text)?;
    for file in g.all().flat_map(Filter::reads) {
        ffskill::bounds::refuse_input_outside(&file);
        ffskill::sandbox::reads(&file);
    }
    for folder in g.all().filter_map(Filter::letters) {
        ffskill::sandbox::reads(&folder);
    }
    Ok(g)
}

/// `0:3` with the number the stream has in the double; None where it is not in it.
fn renumbered(spec: &str, inputs: &[Option<usize>], s: &Stands) -> Option<String> {
    let (sign, rest) = match spec.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", spec),
    };
    let asked = rest.trim_end_matches('?');
    let mut parts = asked.split(':');
    let file: usize = parts.next()?.parse().ok()?;
    let Some(which) = parts.next() else {
        return Some(spec.into());
    };
    let known = inputs.get(file).copied().flatten().map(|i| &s.all[i]);
    match (which.parse::<usize>(), known) {
        (Ok(n), Some(d)) if !d.itself => {
            let there = d.streams.get(&n)?;
            Some(format!("{sign}{file}:{there}"))
        }
        // subtitles, data and attachments are in no double
        (Err(_), _) if which.starts_with(['s', 'd', 't', 'm']) => None,
        _ => Some(spec.into()),
    }
}

struct Names<'a> {
    stands: &'a Stands,
    made: &'a BTreeMap<String, String>,
}

impl Names<'_> {
    /// Which double, or None for a file an earlier run made.
    fn which(&self, path: &str) -> Option<usize> {
        self.stands.by_path.get(path).copied()
    }

    fn file(&self, path: &str) -> String {
        match (self.made.get(&same(path)), self.which(path)) {
            (Some(f), _) => f.clone(),
            (None, Some(i)) => self.stands.all[i].file.clone(),
            _ => path.into(),
        }
    }
}

/// Wishes about colours and quality: a double would lose its numbers by them.
const OUR_LOOKS: [(&str, bool); 9] = [
    ("--brightness", true),
    ("--contrast", true),
    ("--saturation", true),
    ("--exposure", true),
    ("--lut", true),
    ("--grayscale", false),
    ("--smaller", false),
    ("--max-mb", true),
    ("--crf", true),
];
/// ... and those that go by what is seen or heard.
const OUR_CONTENT: [(&str, &str); 6] = [
    ("--no-pauses", "said"),
    ("--no-ums", "said"),
    ("--trim", "heard"),
    ("--clean", "heard"),
    ("--focus", "seen"),
    ("--sentences", "said"),
];

/// A call of this program on the doubles: the files go in by other names, what it writes stays here.
pub fn ours(c: &Command, stands: &Stands, dir: &str, nth: usize) -> Result<Built, String> {
    let mut told = vec![];
    let mut value = false;
    let to = format!("{dir}/out{nth}");
    std::fs::create_dir_all(&to).map_err(|e| format!("{to}: {e}"))?;
    let me = ffskill::os::own_program();
    let mut words = vec![me.to_string_lossy().into_owned()];
    let mut files = vec![];
    for (i, w) in c.own.iter().enumerate() {
        if std::mem::take(&mut value) {
            continue;
        }
        let name = w.split('=').next().unwrap_or(w);
        if let Some((_, takes)) = OUR_LOOKS.iter().find(|l| l.0 == name) {
            value = *takes && !w.contains('=');
            told.push(format!("{name}: how it looks"));
            continue;
        }
        if let Some((_, how)) = OUR_CONTENT.iter().find(|l| l.0 == name) {
            told.push(format!("{name} goes by what is {how}"));
        }
        let before = i.checked_sub(1).map_or("", |b| c.own[b].as_str());
        if matches!(before, "-o" | "--output") {
            let name = w.rsplit(['/', '\\']).next().unwrap_or(w);
            let file = format!("{to}/{name}");
            words.push(file.clone());
            files.push(Made {
                path: w.clone(),
                file,
                whole: true,
                copied: false,
                scaler: String::new(),
                cap: None,
            });
            continue;
        }
        let known = c
            .inputs
            .iter()
            .map(|f| &f.path)
            .filter(|p| w.starts_with(p.as_str()));
        let known = known.max_by_key(|p| p.len()).and_then(|p| {
            let rest = &w[p.len()..];
            let i = *stands.by_path.get(p)?;
            (rest.is_empty() || rest.starts_with('@')).then_some((i, rest))
        });
        words.push(match known {
            Some((i, rest)) => format!("{}{rest}", stands.all[i].file),
            None => w.clone(),
        });
    }
    Ok(Built {
        words,
        made: files,
        told,
    })
}

/// The command for the proof. `made`: what earlier runs left, by its name in the command; `later`: what
/// later ones read.
pub fn build(
    c: &Command,
    stands: &Stands,
    made: &BTreeMap<String, String>,
    later: &[String],
    dir: &str,
    nth: usize,
) -> Result<Built, String> {
    let names = Names { stands, made };
    let mut told: Vec<String> = vec![];
    let mut words = vec![ffskill::runner::require_tool("ffmpeg")];
    let first = "-hide_banner -nostdin -y -loglevel level+verbose";
    words.extend(first.split(' ').map(String::from));
    for o in &c.all {
        match o.base() {
            "copyts" | "start_at_zero" => words.push(format!("-{}", o.name)),
            "vsync" => words.extend(["-vsync".into(), o.value().into()]),
            _ => {}
        }
    }
    let unknown = |o: &Opt, told: &mut Vec<String>| {
        let base = o.base().trim_start_matches('/');
        let plain = base.strip_prefix("no").unwrap_or(base);
        if !ELSE.contains(&base) && !ELSE.contains(&plain) {
            told.push(format!("-{} is not looked at", o.name));
        }
    };
    let mut inputs: Vec<Option<usize>> = vec![];
    for (k, f) in c.inputs.iter().enumerate() {
        let list = f.get("f") == Some("concat");
        let which = names.which(&f.path);
        let itself = which.is_some_and(|i| stands.all[i].itself);
        for o in &f.opts {
            let base = o.base();
            if base == "loop" && made.contains_key(&same(&f.path)) {
                // a picture an earlier run made is a film here
                words.extend(["-stream_loop", "-1"].map(String::from));
            } else if INTO.contains(&base) || (itself && MADE_UP.contains(&base)) {
                words.push(format!("-{}", o.name));
                words.extend(o.value.clone());
            } else if !list {
                unknown(o, &mut told);
            }
        }
        let path = if list {
            let own = format!("{dir}/list{nth}_{k}.txt");
            let mut text = String::new();
            for (file, more) in listed(f)? {
                text += &format!(
                    "file '{}'\n{more}",
                    names.file(&file).replace('\'', r"'\''")
                );
            }
            ffskill::files::own(&own, text).map_err(|e| format!("{own}: {e}"))?;
            words.extend(["-f", "concat", "-safe", "0"].map(String::from));
            own
        } else if itself && f.get("f") == Some("lavfi") {
            let mut g = graph::read(&f.path)?;
            told.extend(g.for_doubles()?);
            g.to_string()
        } else {
            names.file(&f.path)
        };
        // a % in a name is a letter to this program's runner, and a number here
        if itself && f.path.contains('%') && !f.has("pattern_type") && !f.has("f") {
            words.extend(["-pattern_type", "sequence"].map(String::from));
        }
        words.extend(["-i".into(), path]);
        inputs.push(which.filter(|_| !list));
    }
    let mut whole: Option<Graph> = None;
    if let Some(o) = c
        .all
        .iter()
        .rev()
        .find(|o| matches!(o.base().trim_start_matches('/'), "filter_complex" | "lavfi"))
    {
        let mut g = filters(o)?;
        told.extend(g.for_doubles()?);
        for f in g.chains.iter_mut().flatten() {
            for l in f.from.iter_mut().filter(|l| l.contains(':')) {
                match renumbered(l, &inputs, stands) {
                    Some(n) => *l = n,
                    None => {
                        return Err(format!(
                            "[{l}] is no picture and no sound: it cannot be proven"
                        ));
                    }
                }
            }
        }
        whole = Some(g);
    }
    let cap = 60.0 + 4.0 * stands.seconds;
    let mut out: Vec<String> = vec![];
    let mut files = vec![];
    for (k, f) in c.outputs.iter().enumerate() {
        let (video, sound) = (copied(f, 'v'), copied(f, 'a'));
        let kept = video || later.contains(&same(&f.path));
        let ext = match f
            .get("f")
            .unwrap_or(f.path.rsplit('.').next().unwrap_or(""))
        {
            // it takes the times as they come, as these do
            "mkv" | "webm" | "matroska" | "ts" | "mpegts" | "gif" | "flv" | "nut" | "null"
            | "webp" | "apng" => "mkv",
            _ => "mov",
        };
        let one = Made {
            path: f.path.clone(),
            file: format!("{dir}/out{nth}_{k}.{ext}"),
            whole: kept,
            copied: video,
            scaler: format!("proof{nth}x{k}"),
            cap: (!f.has("t") && !f.has("to")).then_some(cap),
        };
        let look = [
            Filter::new(
                &format!("scale@{}", one.scaler),
                &format!("{WIDE}:{HIGH}:flags=neighbor"),
            ),
            Filter::new("format", "yuv444p"),
        ];
        let size = f.get("s").filter(|_| !video);
        let shaped = size.map(|s| Filter::new("scale", &s.replace('x', ":")));
        let more: Vec<Filter> = shaped
            .into_iter()
            .chain(look.into_iter().filter(|_| !kept))
            .collect();
        let maps: Vec<&str> = f
            .opts
            .iter()
            .filter(|o| o.base() == "map")
            .map(Opt::value)
            .collect();
        for m in &maps {
            if m.starts_with('[') {
                out.extend(["-map".into(), m.to_string()]);
                continue;
            }
            match renumbered(m, &inputs, stands) {
                Some(n) => out.extend(["-map".into(), n]),
                None if m.starts_with('-') || m.contains('?') => {}
                None => told.push(format!("-map {m}: subtitles and data are not looked at")),
            }
        }
        let labels: Vec<&str> = maps
            .iter()
            .filter_map(|m| m.strip_prefix('[')?.strip_suffix(']'))
            .collect();
        let mut from_graph = false;
        if let Some(g) = &mut whole {
            let open = maps.is_empty() && k == 0 && g.open();
            from_graph = open || !g.pictures(&labels).is_empty();
            if from_graph && !more.is_empty() {
                g.end_with(&labels, &more);
            }
        }
        for o in &f.opts {
            let base = o.base();
            if OUT_OF.contains(&base) || OUT_OF.contains(&base.strip_prefix("no").unwrap_or(base)) {
                out.push(format!("-{}", o.name));
                out.extend(o.value.clone());
            } else {
                unknown(o, &mut told);
            }
        }
        out.extend(["-sn", "-dn"].map(String::from));
        // pictures alone, sound alone: what the file cannot hold does not get in
        let ending = f.path.rsplit('.').next().unwrap_or("").to_lowercase();
        let silent = "gif png jpg jpeg webp bmp tif tiff apng avif y4m h264 hevc";
        let blind = "mp3 wav flac ogg opus aac aif aiff ac3 wma";
        if silent.split(' ').any(|e| e == ending) {
            out.push("-an".into());
        } else if blind.split(' ').any(|e| e == ending) {
            out.push("-vn".into());
        }
        if let (Some(cap), false) = (one.cap, video) {
            out.extend(["-t".into(), format!("{cap:.0}")]);
        }
        let own = |kind: char| {
            let short = format!("{kind}f");
            said(f, kind, &short, &["filter", "/filter"])
                .or_else(|| said(f, kind, &format!("/{short}"), &[]))
        };
        if video {
            out.extend(["-c:v", "copy"].map(String::from));
        } else {
            if !from_graph {
                let mut g = match own('v') {
                    Some(o) => {
                        let mut g = filters(o)?;
                        told.extend(g.for_doubles()?);
                        g
                    }
                    None => Graph::default(),
                };
                if g.chains.is_empty() {
                    g.chains = vec![more.clone()];
                } else {
                    g.end_with(&["out"], &more);
                }
                if !g.chains[0].is_empty() {
                    out.extend(["-filter:v".into(), g.to_string()]);
                }
            }
            let how = match kept {
                true => "-c:v libx264 -qp 0 -preset ultrafast",
                false => "-c:v ffv1",
            };
            out.extend(how.split(' ').map(String::from));
        }
        if sound {
            out.extend(["-c:a", "copy"].map(String::from));
        } else {
            if let Some(o) = own('a') {
                let mut g = filters(o)?;
                told.extend(g.for_doubles()?);
                out.extend(["-filter:a".into(), g.to_string()]);
            }
            out.extend(["-c:a", "pcm_s16le"].map(String::from));
        }
        out.push(one.file.clone());
        files.push(one);
    }
    if let Some(g) = whole {
        words.extend(["-filter_complex".into(), g.to_string()]);
    }
    words.extend(out);
    told.sort();
    told.dedup();
    Ok(Built {
        words,
        made: files,
        told,
    })
}
