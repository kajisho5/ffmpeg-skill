//! A filter graph as ffmpeg reads it, so that single filters can be looked at and replaced. What is not
//! touched is written back as it was.

use std::fmt;

/// `[0:v]scale=1280:-2[small]`
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub from: Vec<String>,
    /// With the `@name` it may carry.
    pub name: String,
    /// What stands behind the `=`, as it was written.
    pub said: Option<String>,
    pub to: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graph {
    pub chains: Vec<Vec<Filter>>,
}

/// A stretch of text up to one of `ends` that is neither quoted nor escaped.
fn until<'a>(text: &'a str, ends: &str) -> &'a str {
    let (mut quoted, mut escaped) = (false, false);
    for (i, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if !quoted => escaped = true,
            '\'' => quoted = !quoted,
            c if !quoted && ends.contains(c) => return &text[..i],
            _ => {}
        }
    }
    text
}

fn labels(text: &mut &str) -> Result<Vec<String>, String> {
    let mut all = vec![];
    while let Some(rest) = text.trim_start().strip_prefix('[') {
        let end = rest
            .find(']')
            .ok_or_else(|| format!("a [ is not closed: [{rest}"))?;
        all.push(rest[..end].trim().to_string());
        *text = &rest[end + 1..];
    }
    Ok(all)
}

pub fn read(text: &str) -> Result<Graph, String> {
    let mut g = Graph::default();
    let mut chain = vec![];
    let mut rest = text;
    loop {
        let mut f = Filter {
            from: labels(&mut rest)?,
            ..Filter::default()
        };
        let raw = until(rest, "[],;");
        rest = &rest[raw.len()..];
        let (name, said) = match raw.split_once('=') {
            Some((n, s)) => (n, Some(s.to_string())),
            None => (raw, None),
        };
        (f.name, f.said) = (name.trim().to_string(), said);
        f.to = labels(&mut rest)?;
        if f.name.is_empty() {
            if !(f.from.is_empty() && f.to.is_empty()) {
                return Err(format!("there is no filter behind [{}]", f.from.join("][")));
            }
        } else if f.name != "sws_flags" {
            chain.push(f);
        }
        rest = rest.trim_start();
        let next = rest.chars().next();
        rest = rest.get(1..).unwrap_or("");
        match next {
            Some(',') => {}
            Some(';') | None => {
                if !chain.is_empty() {
                    g.chains.push(std::mem::take(&mut chain));
                }
                if next.is_none() {
                    return Ok(g);
                }
            }
            Some(c) => return Err(format!("{c} is not expected here: {c}{rest}")),
        }
    }
}

impl fmt::Display for Graph {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        for (i, chain) in self.chains.iter().enumerate() {
            if i > 0 {
                out.write_str(";")?;
            }
            for (k, f) in chain.iter().enumerate() {
                if k > 0 {
                    out.write_str(",")?;
                }
                for l in &f.from {
                    write!(out, "[{l}]")?;
                }
                out.write_str(&f.name)?;
                if let Some(s) = &f.said {
                    write!(out, "={s}")?;
                }
                for l in &f.to {
                    write!(out, "[{l}]")?;
                }
            }
        }
        Ok(())
    }
}

/// Filters that make sound, beside those that start with an a.
#[rustfmt::skip]
const SOUND: &[&str] = &[
    "bandpass", "bandreject", "bass", "biquad", "channelmap", "channelsplit", "chorus", "compand", "compensationdelay",
    "crossfeed", "crystalizer", "dcshift", "deesser", "dialoguenhance", "dynaudnorm", "earwax", "ebur128", "equalizer",
    "extrastereo", "firequalizer", "flanger", "flite", "haas", "hdcd", "headphone", "highpass", "highshelf", "join",
    "ladspa", "loudnorm", "lowpass", "lowshelf", "lv2", "mcompand", "pan", "replaygain", "rubberband",
    "sidechaincompress", "sidechaingate", "silencedetect", "silenceremove", "sine", "sofalizer", "speechnorm",
    "stereotools", "stereowiden", "superequalizer", "surround", "tiltshelf", "treble", "tremolo", "vibrato",
    "virtualbass", "volume", "volumedetect",
];
/// ... and those that start with an a and make pictures.
const PICTURE: &[&str] = &[
    "addroi",
    "alphaextract",
    "alphamerge",
    "amplify",
    "ass",
    "atadenoise",
    "avgblur",
];

/// They change how it looks, not what is where or when: a double does without them, and is quicker.
#[rustfmt::skip]
const LOOKS: &[&str] = &[
    "atadenoise", "avgblur", "bm3d", "boxblur", "cas", "chromanr", "chromashift", "colorbalance",
    "colorchannelmixer", "colorcontrast", "colorcorrect", "colorize", "colorlevels", "colormatrix", "colorspace",
    "colortemperature", "convolution", "curves", "dblur", "dctdnoiz", "deband", "deblock", "dedot", "deflicker",
    "deflate", "delogo", "dilation", "edgedetect", "elbg", "eq", "erosion", "exposure", "fftdnoiz", "fftfilt", "fspp",
    "gblur", "geq", "gradfun", "grayworld", "greyedge", "histeq", "hqdn3d", "hue", "huesaturation", "inflate", "kirsch",
    "lagfun", "limiter", "lut", "lut1d", "lut3d", "lutrgb", "lutyuv", "median", "monochrome", "negate", "nlmeans",
    "noise", "normalize", "owdenoise", "photosensitivity", "pp", "pp7", "premultiply", "prewitt", "pseudocolor",
    "removegrain", "roberts", "sab", "selectivecolor", "setparams", "setrange", "smartblur", "sobel", "spp",
    "tmix", "tonemap", "tonemap_opencl", "unpremultiply", "unsharp", "uspp", "vaguedenoiser", "vibrance",
    "vignette", "yaepblur", "oscilloscope", "metadata", "showinfo", "signalstats", "bitplanenoise",
    "blackframe", "blackdetect", "freezedetect", "cropdetect", "idet", "scdet", "siti", "blurdetect", "blockdetect",
    "readeia608", "readvitc", "sidedata", "vfrdet", "colordetect", "colorhold", "chromahold", "hsvhold",
];
#[rustfmt::skip]
const SOUNDS_LIKE: &[&str] = &[
    "acompressor", "acontrast", "acrusher", "adeclick", "adeclip", "adecorrelate", "adenorm", "aderivative",
    "adrc", "adynamicequalizer", "adynamicsmooth", "aecho", "aemphasis", "aexciter", "afftdn", "afftfilt",
    "afreqshift", "afwtdn", "agate", "aintegral", "alimiter", "allpass", "anequalizer", "anlmdn", "anlmf", "aphaser",
    "aphaseshift", "apsyclip", "apulsator", "arnndn", "asoftclip", "aspectralstats", "asr", "astats", "asubboost",
    "asubcut", "asupercut", "asuperpass", "asuperstop", "atilt", "ametadata", "ashowinfo", "asidedata", "bandpass",
    "bandreject", "bass", "biquad", "chorus", "compand", "crossfeed", "crystalizer", "dcshift", "deesser",
    "dialoguenhance", "drmeter", "dynaudnorm", "earwax", "ebur128", "equalizer", "extrastereo", "firequalizer",
    "flanger", "haas", "hdcd", "highpass", "highshelf", "loudnorm", "lowpass", "lowshelf", "mcompand", "replaygain",
    "silencedetect", "speechnorm", "stereotools", "stereowiden", "superequalizer", "tiltshelf", "treble", "tremolo",
    "vibrato", "virtualbass", "volumedetect", "aphasemeter",
];
/// They go by what is seen or heard, and a double shows nothing.
const BY_CONTENT: &[&str] = &[
    "silenceremove",
    "mpdecimate",
    "decimate",
    "thumbnail",
    "deshake",
    "vidstabdetect",
    "vidstabtransform",
    "find_rect",
    "cover_rect",
    "dejudder",
];
/// They load a program, listen on the network or write a file: a proof does nothing of that kind.
#[rustfmt::skip]
const NOT_HERE: &[&str] = &[
    "zmq", "azmq", "ladspa", "lv2", "frei0r", "frei0r_src", "coreimage", "coreimagesrc", "signature", "whisper",
    "dnn_processing", "dnn_classify", "dnn_detect", "sr", "derain", "sendcmd", "asendcmd", "libplacebo", "libvmaf",
];
/// They only measure two pictures against each other. All they can be told is where to write that down.
const MEASURE: &[&str] = &["psnr", "ssim", "ssim360", "xpsnr", "vmafmotion"];
/// In the name of an option that names a file. Those that are read are `Filter::reads`; whatever else has one of
/// these might be written, and a proof writes nothing.
const NAMES_A_FILE: [&str; 9] = [
    "file",
    "path",
    "stats",
    "log",
    "dump",
    "result",
    "destination",
    "save",
    "kdtree",
];
/// They make see-through what has a certain colour.
const KEYS: &[&str] = &[
    "chromakey",
    "colorkey",
    "hsvkey",
    "lumakey",
    "backgroundkey",
    "chromakey_cuda",
    "despill",
];

impl Filter {
    pub fn new(name: &str, said: &str) -> Filter {
        Filter {
            name: name.into(),
            said: (!said.is_empty()).then(|| said.into()),
            ..Filter::default()
        }
    }

    pub fn base(&self) -> &str {
        self.name.split('@').next().unwrap_or("")
    }

    pub fn sounds(&self) -> bool {
        let n = self.base();
        SOUND.contains(&n) || n.starts_with('a') && !PICTURE.contains(&n)
    }

    /// The value of an option, by its names or by where it stands among those without a name.
    pub fn get(&self, names: &[&str], place: Option<usize>) -> Option<String> {
        let (mut rest, mut nth) = (self.said.as_deref()?, 0);
        loop {
            let one = until(rest, ":");
            let named = one
                .split_once('=')
                .filter(|(k, _)| k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
            match named {
                Some((k, v)) if names.contains(&k.trim()) => return Some(plain(v)),
                Some(_) => {}
                None if Some(nth) == place => return Some(plain(one)),
                None => nth += 1,
            }
            rest = rest.get(one.len() + 1..)?;
        }
    }

    /// Files it reads: letters to write, letters to write them with.
    pub fn reads(&self) -> Vec<String> {
        let named = self.reads_named().iter();
        named.filter_map(|(n, p)| self.get(n, *p)).collect()
    }

    /// The folder its letters come from.
    pub fn letters(&self) -> Option<String> {
        ["subtitles", "ass"]
            .contains(&self.base())
            .then(|| self.get(&["fontsdir"], None))?
    }

    /// The options that name them, and where one stands without a name.
    fn reads_named(&self) -> &'static [(&'static [&'static str], Option<usize>)] {
        match self.base() {
            "subtitles" | "ass" => &[(&["filename", "f"], Some(0))],
            "drawtext" => &[(&["textfile"], None), (&["fontfile"], None)],
            _ => &[],
        }
    }

    /// Take out every option that names a file and is not one of those it reads.
    fn write_nothing(&mut self) -> Result<(), String> {
        let Some(said) = self.said.take() else {
            return Ok(());
        };
        let (mut kept, mut rest) = (vec![], said.as_str());
        let reads = !self.reads_named().is_empty();
        while !rest.is_empty() {
            let one = until(rest, ":");
            let named = one.split_once('=').map(|(k, v)| (k.trim(), v));
            let a_name = |k: &str| k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            let (names, value) = match named.filter(|n| a_name(n.0)) {
                Some((k, v)) => (NAMES_A_FILE.iter().any(|w| k.contains(w)), v),
                None => (false, one),
            };
            if reads || !names {
                let value = plain(value);
                let drive = value
                    .as_bytes()
                    .get(1..3)
                    .is_some_and(|c| c == b":\\" || c == b":/");
                if !reads && (value.starts_with(['/', '~']) || drive) {
                    return Err(format!(
                        "{} names a file, {value}: a proof writes none, so leave that out",
                        self.base()
                    ));
                }
                kept.push(one);
            }
            rest = rest.get(one.len() + 1..).unwrap_or("");
        }
        self.said = (!kept.is_empty()).then(|| kept.join(":"));
        Ok(())
    }

    fn become_nothing(&mut self) {
        // what puts two together has to stay
        if self.from.len() > 1 || self.to.len() > 1 {
            return;
        }
        let sound = self.sounds();
        (self.name, self.said) = (if sound { "anull" } else { "null" }.into(), None);
    }
}

/// A value without its quotes and escapes.
pub fn plain(text: &str) -> String {
    let (mut out, mut quoted) = (String::new(), false);
    let mut it = text.trim().chars();
    while let Some(c) = it.next() {
        match c {
            '\'' => quoted = !quoted,
            '\\' if !quoted => out.extend(it.next()),
            c => out.push(c),
        }
    }
    out
}

impl Graph {
    pub fn all(&self) -> impl Iterator<Item = &Filter> {
        self.chains.iter().flatten()
    }

    /// Make it one that doubles can be put through; what cannot be shown with them is told.
    pub fn for_doubles(&mut self) -> Result<Vec<String>, String> {
        let mut told = vec![];
        // a palette has room for 256 of the numbers: the pictures go by without it
        let mut unused = vec![];
        for f in self.chains.iter_mut().flatten() {
            match f.base() {
                "palettegen" => f.become_nothing(),
                "paletteuse" => {
                    unused.extend(f.from.drain(1.min(f.from.len())..));
                    f.become_nothing();
                }
                _ => {}
            }
        }
        for label in unused.into_iter().filter(|l| !l.contains(':')) {
            self.chains.push(vec![Filter {
                from: vec![label],
                ..Filter::new("nullsink", "")
            }]);
        }
        // what a graphics card would do, done without one
        for f in self.chains.iter_mut().flatten() {
            let base = f.base().to_string();
            if base.starts_with("hwupload") || base == "hwdownload" || base == "hwmap" {
                f.become_nothing();
            } else if let Some((plain, _)) = [
                "_cuda", "_npp", "_vaapi", "_qsv", "_vulkan", "_vt", "_opencl",
            ]
            .iter()
            .find_map(|c| base.split_once(c))
                && !KEYS.contains(&base.as_str())
            {
                f.name = plain.into();
            }
        }
        for f in self.chains.iter_mut().flatten() {
            let n = f.base().to_string();
            let see_through = |s: &str| {
                ["yuva", "rgba", "bgra", "argb", "abgr", "gbrap", "ya8"]
                    .iter()
                    .any(|a| s.contains(a))
            };
            match n.as_str() {
                "movie" | "amovie" => {
                    return Err(format!(
                        "{n} reads a file by itself: give it with -i, then it can be proven"
                    ));
                }
                // a double has one picture like the other
                "select" if f.said.as_deref().is_some_and(|s| s.contains("scene")) => {
                    told.push("select by scene goes by what is in the picture".to_string());
                    f.become_nothing();
                }
                _ if NOT_HERE.contains(&n.as_str()) => {
                    if f.from.len() > 1 || f.to.len() > 1 {
                        return Err(format!("{n} cannot be proven: leave it out"));
                    }
                    told.push(format!("{n} is not run"));
                    f.become_nothing();
                }
                _ if MEASURE.contains(&n.as_str()) => f.said = None,
                _ if BY_CONTENT.contains(&n.as_str()) => {
                    let what = if f.sounds() { "heard" } else { "seen" };
                    told.push(format!("{n} goes by what is {what}"));
                    f.become_nothing();
                }
                "despill" => f.become_nothing(),
                _ if KEYS.contains(&n.as_str()) => {
                    told.push(format!(
                        "{n} goes by the colours: the upper half stands for what it takes away"
                    ));
                    let half = "0:0:iw:ih/2:black@0:fill:replace=1";
                    (f.name, f.said) = ("format".into(), Some(format!("yuva420p,drawbox={half}")));
                }
                // pictures in between are no pictures of the source: only when they come counts
                "minterpolate" | "framerate" => {
                    let fps = f.get(&["fps"], Some(0)).unwrap_or("60".into());
                    (f.name, f.said) = ("fps".into(), Some(format!("'{fps}'")));
                }
                "lut" | "geq" if f.get(&["a", "alpha_expr", "c3"], None).is_some() => {}
                "format" => {
                    if !f.said.as_deref().is_some_and(see_through) {
                        f.become_nothing();
                    }
                }
                // of a flat colour one point is as good as many, and quicker
                "scale" => {
                    let said = f.said.take().unwrap_or_default();
                    let mut kept: Vec<&str> = vec![];
                    let mut rest = said.as_str();
                    while !rest.is_empty() {
                        let one = until(rest, ":");
                        if !one.trim_start().starts_with("flags") {
                            kept.push(one);
                        }
                        rest = rest.get(one.len() + 1..).unwrap_or("");
                    }
                    kept.push("flags=neighbor");
                    f.said = Some(kept.join(":"));
                }
                "zscale"
                    if f.get(&["w", "width", "h", "height", "s", "size"], Some(0))
                        .is_none() =>
                {
                    f.become_nothing()
                }
                _ if LOOKS.contains(&n.as_str()) || SOUNDS_LIKE.contains(&n.as_str()) => {
                    f.become_nothing()
                }
                _ => {}
            }
            f.write_nothing()?;
        }
        Ok(told)
    }

    /// Put more filters behind every picture that leaves the graph: by one of these labels, or without any.
    pub fn end_with(&mut self, labels: &[&str], more: &[Filter]) -> usize {
        let mut added = vec![];
        let mut ends = 0;
        for chain in &mut self.chains {
            let Some(last) = chain.last_mut() else {
                continue;
            };
            let here = last.outs(labels);
            for (k, label) in here {
                ends += 1;
                match label {
                    None => {
                        chain.extend(more.iter().cloned());
                        break;
                    }
                    Some(label) => {
                        let own = format!("{label}_whole");
                        last.to[k] = own.clone();
                        let mut c = more.to_vec();
                        if let Some(first) = c.first_mut() {
                            first.from = vec![own];
                        }
                        if let Some(end) = c.last_mut() {
                            end.to = vec![label];
                        }
                        added.push(c);
                    }
                }
            }
        }
        self.chains.extend(added);
        ends
    }

    /// Labels under which pictures leave, of those that are asked for.
    pub fn pictures(&self, labels: &[&str]) -> Vec<String> {
        let ends = self.all().flat_map(|f| f.outs(labels));
        ends.filter_map(|(_, l)| l).collect()
    }

    /// Whether pictures leave it without a label: they go into the first file.
    pub fn open(&self) -> bool {
        self.chains
            .iter()
            .filter_map(|c| c.last())
            .any(|f| f.outs(&[]).iter().any(|o| o.1.is_none()))
    }
}

impl Filter {
    /// Which of its outputs are pictures that leave under one of these labels, or without one.
    fn outs(&self, labels: &[&str]) -> Vec<(usize, Option<String>)> {
        let sinks = ["nullsink", "anullsink", "buffersink"];
        if sinks.contains(&self.base()) {
            return vec![];
        }
        // concat puts its pictures first, then its sounds
        let pictures = match self.base() {
            "concat" => {
                let count = |n: &str, usual: usize| {
                    self.get(&[n], None)
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(usual)
                };
                count("v", 1)
            }
            _ if self.sounds() => 0,
            _ => usize::MAX,
        };
        if self.to.is_empty() {
            return if pictures > 0 {
                vec![(0, None)]
            } else {
                vec![]
            };
        }
        let of = self.to.iter().take(pictures).enumerate();
        of.filter(|(_, l)| labels.contains(&l.as_str()))
            .map(|(k, l)| (k, Some(l.clone())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_graph_is_written_back_as_it_was() {
        for text in [
            "scale=1280:-2,format=yuv420p",
            "[0:v]trim=1:2,setpts=PTS-STARTPTS[a];[1:v]null[b];[a][b]concat=n=2:v=1:a=0[v]",
            "drawtext=text='a, b; [c]':x=10",
            r"subtitles=C\\:/a\,b.srt,null",
            "split[a][b];[a]hflip[c];[b][c]hstack",
        ] {
            assert_eq!(read(text).unwrap().to_string(), text);
        }
        assert_eq!(
            read("[0:v] scale=2:2 [v] ;").unwrap().chains[0][0].from,
            ["0:v"]
        );
        assert!(read("[0:v").is_err() && read("[0:v];null").is_err());
    }

    #[test]
    fn options_are_found_by_name_and_by_place() {
        let g = read("trim=start=1:end=2,atrim=3:4,overlay='if(gt(t,1),2,3)':y=5").unwrap();
        let f = &g.chains[0];
        assert_eq!(f[0].get(&["start"], Some(0)).as_deref(), Some("1"));
        assert_eq!(f[1].get(&["end"], Some(1)).as_deref(), Some("4"));
        assert_eq!(
            f[2].get(&["x"], Some(0)).as_deref(),
            Some("if(gt(t,1),2,3)")
        );
        assert_eq!(f[2].get(&["eof_action"], None), None);
    }

    #[test]
    fn what_a_double_cannot_show_is_told() {
        let mut g = read("eq=contrast=1.2,select='gt(scene,0.3)',setpts=N/30/TB,format=yuv420p;silenceremove=1,loudnorm=I=-14,atrim=1:2").unwrap();
        let told = g.for_doubles().unwrap();
        assert_eq!(
            g.to_string(),
            "null,null,setpts=N/30/TB,null;anull,anull,atrim=1:2"
        );
        let mut g =
            read("scale=1280:-2:flags=lanczos:force_original_aspect_ratio=decrease,scale").unwrap();
        g.for_doubles().unwrap();
        assert_eq!(
            g.to_string(),
            "scale=1280:-2:force_original_aspect_ratio=decrease:flags=neighbor,scale=flags=neighbor"
        );
        assert_eq!(told.len(), 2);
        assert!(read("movie=a.mp4").unwrap().for_doubles().is_err());
        // nothing is written, however a file is named
        for (said, left) in [
            ("[0:v][1:v]psnr=f=a.txt", "psnr"),
            ("[0:v][1:v]ssim=a.txt", "ssim"),
            ("vidstabdetect=result=a.trf", "null"),
            (
                "fps=5:round=up,colormap=save_lut=a.png:nb_patches=2",
                "colormap=nb_patches=2",
            ),
        ] {
            let mut g = read(said).unwrap();
            g.for_doubles().unwrap();
            let last = g.all().last().unwrap();
            let said = last
                .said
                .as_deref()
                .map_or(String::new(), |s| format!("={s}"));
            assert_eq!(format!("{}{said}", last.name), left);
        }
        for odd in ["fps=/tmp/a", "tpad='C:/a.txt'"] {
            assert!(read(odd).unwrap().for_doubles().is_err(), "{odd}");
        }
    }

    #[test]
    fn the_ends_are_read_whatever_they_are_called() {
        let more = [Filter::new("scale", "32:18"), Filter::new("format", "gray")];
        let mut g = read("[0:v]hflip[v];[0:a]volume=2[a]").unwrap();
        assert_eq!(g.pictures(&["v", "a"]), ["v"]);
        assert_eq!(g.end_with(&["v", "a"], &more), 1);
        assert_eq!(
            g.to_string(),
            "[0:v]hflip[v_whole];[0:a]volume=2[a];[v_whole]scale=32:18,format=gray[v]"
        );
        let mut g = read("[0:v][0:a][1:v][1:a]concat=n=2:v=1:a=1").unwrap();
        assert!(g.open());
        g.end_with(&[], &more);
        assert!(g.to_string().ends_with("a=1,scale=32:18,format=gray"));
        let g = read("[0:v][0:a][1:v][1:a]concat=n=2:v=1:a=1[v][a]").unwrap();
        assert_eq!(g.pictures(&["v", "a"]), ["v"]);
        assert!(!g.open());
    }
}
