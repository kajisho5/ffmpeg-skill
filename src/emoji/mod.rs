//! Emoji: what this machine's ffmpeg draws of them, and the pictures laid over the text instead: a
//! folder's, or the ones of the machine's own colour face.

mod gaps;

pub use gaps::{Held, Onto, Script, em_share, filter_chain, laid};

use crate::chars::emoji_clusters;
use crate::cuetimes::ws;
use crate::decision::escape_filter_path;
use crate::runner::{make_temp_dir, remove_temp_dir};
use crate::state::{DieOpts, die_with, info, st, warn};
pub use crate::text_tables::EMOJI_ASSET_HINT;
use senses::letters::Letters;
use serde_json::{Value, json};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// emoji_codepoint_name(cluster): the name its picture has, 1f1ef-1f1f5.
pub fn codepoint_name(cluster: &[char]) -> String {
    let named: Vec<String> = cluster.iter().map(|c| format!("{:x}", *c as u32)).collect();
    named.join("-")
}

/// The names to look for, the most exact first: as typed, without the variation selector, without
/// the skin tone, and the first character alone.
fn name_candidates(cluster: &[char]) -> Vec<String> {
    const VARIATION: char = '\u{FE0F}';
    let tone = |c: &char| ('\u{1F3FB}'..='\u{1F3FF}').contains(c);
    let mut names = vec![codepoint_name(cluster)];
    let mut add = |chars: Vec<char>| {
        let name = codepoint_name(&chars);
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    };
    let bare = |c: &&char| **c != VARIATION;
    add(cluster.iter().filter(bare).copied().collect());
    add(cluster
        .iter()
        .filter(|c| **c != VARIATION && !tone(c))
        .copied()
        .collect());
    add(cluster.first().copied().into_iter().collect());
    names
}

/// emoji_asset_for(cluster, dir): its picture there, named Twemoji's or Noto Emoji's way.
pub fn asset_for(cluster: &[char], dir: Option<&str>) -> Option<String> {
    let dir = dir.filter(|d| !d.is_empty() && Path::new(d).is_dir())?;
    for name in name_candidates(cluster) {
        let padded: Vec<String> = name.split('-').map(|cp| format!("{cp:0>4}")).collect();
        for stem in [name.clone(), format!("emoji_u{}", padded.join("_"))] {
            for ext in [".png", ".PNG"] {
                let candidate = crate::os::path_join(dir, &format!("{stem}{ext}"));
                if Path::new(&candidate).is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

/// The pictures of a run's emoji: those of a folder, and for what it lacks those of the machine's
/// own colour face, written to the run's private folder.
pub struct Pictures {
    folder: Option<String>,
    letters: Option<Letters>,
    drawn: Vec<(String, Option<String>)>,
}

impl Pictures {
    pub fn new(folder: Option<&str>) -> Self {
        Pictures {
            folder: folder.map(String::from),
            letters: None,
            drawn: vec![],
        }
    }

    /// The file of an emoji's picture, `side` pixels square.
    pub fn of(&mut self, cluster: &[char], side: i64) -> Option<String> {
        if let Some(file) = asset_for(cluster, self.folder.as_deref()) {
            return Some(file);
        }
        let name = format!("{}-{side}.png", codepoint_name(cluster));
        if let Some(known) = self.drawn.iter().find(|d| d.0 == name) {
            return known.1.clone();
        }
        let letters = self.letters.get_or_insert_with(|| Letters::new("en", &[]));
        let text: String = cluster.iter().collect();
        let file = letters
            .emoji(&text, side.clamp(8, 2048) as u32)
            .and_then(|p| {
                let dry = st().dry_run;
                let file = crate::os::path_join(&crate::runner::text_tmpdir(!dry), &name);
                (dry || crate::files::own(&file, p.encode_png().ok()?).is_ok()).then_some(file)
            });
        self.drawn.push((name, file.clone()));
        file
    }
}

/// The colour emoji face this program draws from itself, where one is installed.
fn own_face() -> Option<String> {
    static KNOWN: OnceLock<Option<String>> = OnceLock::new();
    let look = || {
        let mut letters = Letters::new("en", &[]);
        let family = FAMILIES.iter().find(|f| letters.has(f))?;
        letters.emoji("🎉", 32).map(|_| family.to_string())
    };
    KNOWN.get_or_init(look).clone()
}

const FAMILIES: [&str; 3] = ["Noto Color Emoji", "Apple Color Emoji", "Segoe UI Emoji"];

/// What this machine draws of an emoji, and how that is known.
#[derive(Clone)]
pub struct Support {
    pub mode: &'static str,
    /// The colour face pictures are drawn from.
    pub face: Option<String>,
    pub color_font: Option<String>,
    pub color_font_file: Option<String>,
    pub libass_color: Option<bool>,
    pub libass_glyph: Option<bool>,
    pub assets: Option<String>,
    pub detail: String,
}

impl Support {
    /// Is there a folder of pictures, or a face to draw them from?
    fn has_pictures(&self) -> bool {
        self.assets.is_some() || self.face.is_some()
    }

    pub fn json(&self) -> Value {
        json!({
            "mode": self.mode,
            "color_font": self.color_font,
            "color_font_file": self.color_font_file,
            "libass_color": self.libass_color,
            "libass_glyph": self.libass_glyph,
            "assets": self.assets,
            "face": self.face,
            "detail": self.detail,
            "fix": EMOJI_ASSET_HINT,
        })
    }
}

/// How the emoji are drawn: the way asked for, refused where this machine cannot, or for `auto` the
/// best there is. `boxes` says what an emoji without a glyph would come out as.
pub fn choose(asked: &str, support: &Support, boxes: &str) -> &'static str {
    let detail = &support.detail;
    let refuse = |msg: String| die_with("input", msg, DieOpts::default());
    match asked {
        "auto" => support.mode,
        "color" if support.libass_color != Some(true) && support.has_pictures() => "png",
        "color" if support.libass_color != Some(true) => refuse(format!(
            "--emoji color: this ffmpeg renders emoji monochrome through libass ({detail}) -- pass --emoji-assets DIR for colour, or --emoji mono"
        )),
        "color" => "color",
        "png" if !support.has_pictures() => refuse(format!(
            "--emoji png: no emoji assets directory resolved, and no colour emoji face installed -- {EMOJI_ASSET_HINT}"
        )),
        "png" => "png",
        "mono" if support.libass_glyph == Some(false) => refuse(format!(
            "--emoji mono: this ffmpeg draws no emoji glyph through libass ({detail}), {boxes}"
        )),
        "mono" => "mono",
        _ => "none",
    }
}

impl Support {
    /// --emoji mono, where libass draws them in colour and nothing here can take that out.
    pub fn say_in_colour(&self) {
        warn(
            &format!(
                "--emoji mono: libass draws the emoji face in colour on this build and nothing here makes it monochrome, so the emoji are drawn in colour (mode: color). {}",
                self.detail
            ),
            "emoji_mono_drawn_in_colour",
            vec![],
        );
    }

    pub fn say_monochrome(&self) {
        warn(
            &format!(
                "emoji rendered monochrome (no colour path on this ffmpeg; --emoji-assets DIR for colour). {}",
                self.detail
            ),
            "emoji_monochrome",
            vec![],
        );
    }

    /// Why a run that may choose draws none.
    pub fn why_none(&self) -> &'static str {
        if self.libass_glyph == Some(false) {
            "libass draws no emoji glyph on this build (an empty box at best)"
        } else {
            "no face here draws them"
        }
    }

    /// `count` emoji are not in the drawn text: because of `why`, or because that was asked for.
    pub fn say_left_out(&self, count: usize, why: Option<&str>) {
        let Some(why) = why else {
            info("emoji: stripped from the drawn text (--emoji none)");
            return;
        };
        warn(
            &format!(
                "emoji: {count} left out of the drawn text: {why} -- pass --emoji-assets DIR to draw them as PNGs"
            ),
            "emoji_not_drawn",
            vec![("count", json!(count)), ("reason", json!(self.detail))],
        );
    }

    /// The emoji the folder has no picture for.
    pub fn say_missing(&self, missing: &[String]) {
        if missing.is_empty() {
            return;
        }
        let kept = match self.libass_glyph {
            Some(false) => ", and libass draws no emoji glyph on this build: an empty box at best",
            Some(true) => " for libass to draw with an installed face",
            None => {
                " for libass to draw with an installed face (whether one has the glyph was not measured)"
            }
        };
        warn(
            &format!(
                "no PNG in the assets directory for {} -- those clusters stay in the text{kept}",
                missing.join(", ")
            ),
            "emoji_assets_missing",
            vec![("missing", json!(missing))],
        );
    }
}

/// What a program printed, if it ended well within the time.
fn printed(cmd: &mut Command, limit: Duration) -> Option<Vec<u8>> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut pipe = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut pipe, &mut out)
            .is_ok()
            .then_some(out)
    });
    let started = Instant::now();
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(5));
            }
            _ => break None,
        }
    };
    if ended.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let out = reader.join().ok().flatten()?;
    ended.is_some_and(|s| s.success()).then_some(out)
}

/// An installed colour emoji face: its family and file, and whether fontconfig answered at all.
fn color_font() -> (Option<String>, Option<String>, bool) {
    let Some(exe) = crate::runner::which("fc-list") else {
        return (None, None, false);
    };
    for family in FAMILIES {
        let mut cmd = Command::new(&exe);
        cmd.args([&format!(":family={family}"), "file"]);
        let Some(out) = printed(&mut cmd, Duration::from_secs(10)) else {
            return (None, None, false);
        };
        for line in String::from_utf8_lossy(&out).lines() {
            let path = match line.split_once(": ") {
                Some((path, _)) => path.trim(),
                None => line.trim().trim_end_matches(':'),
            };
            if !path.is_empty() && Path::new(path).exists() {
                return (Some(family.into()), Some(path.into()), true);
            }
        }
    }
    (None, None, true)
}

/// One subtitle as libass draws it on black, `side` pixels square, as RGB.
fn drawn(text: &str, side: usize, style: &str, fonts_dir: Option<&str>) -> Option<Vec<u8>> {
    let exe = crate::runner::which("ffmpeg")?;
    let dir = make_temp_dir("ffmpeg-skill-emoji-");
    let srt = crate::os::path_join(&dir, "e.srt");
    let written = crate::files::own(&srt, format!("1\n00:00:00,000 --> 00:00:01,000\n{text}\n"));
    let mut filter = format!("subtitles={}{style}", escape_filter_path(&srt));
    if let Some(d) = fonts_dir.filter(|d| !d.is_empty()) {
        filter += &format!(":fontsdir={}", escape_filter_path(d));
    }
    let out = written.ok().and_then(|()| {
        let mut cmd = Command::new(exe);
        cmd.args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i"])
            .arg(format!("color=c=black:s={side}x{side}:d=0.04"))
            .args(["-vf", &filter, "-frames:v", "1", "-f", "rawvideo"])
            .args(["-pix_fmt", "rgb24", "-"]);
        let mut cmd = crate::sandbox::confined(cmd);
        printed(&mut cmd, Duration::from_secs(20))
    });
    remove_temp_dir(&dir);
    out.filter(|o| o.len() >= side * side * 3)
}

/// Does libass draw an emoji in colour?
fn color_probe() -> Option<bool> {
    let picture = drawn("🎉", 64, "", None)?;
    Some(picture.as_chunks::<3>().0.iter().any(|p| {
        let (low, high) = (p.iter().min().unwrap(), p.iter().max().unwrap());
        high - low > 40
    }))
}

/// Does libass draw an emoji at all, and not the box of a character no font has?
fn glyph_probe(fonts_dir: Option<&str>) -> Option<bool> {
    let style = ":force_style='FontSize=64,Alignment=5'";
    let emoji = drawn("🎉", 96, style, fonts_dir);
    let nothing = drawn("\u{10FFFD}", 96, style, fonts_dir);
    let (emoji, nothing) = (emoji?, nothing?);
    Some(emoji.iter().any(|v| *v > 60) && emoji != nothing)
}

type Asked = (Option<String>, Option<String>);

/// emoji_support(assets, probe=True, fonts_dir): measured once for each pair of folders.
pub fn support(assets: Option<&str>, fonts_dir: Option<&str>) -> Support {
    static KNOWN: Mutex<Vec<(Asked, Support)>> = Mutex::new(Vec::new());
    static COLOR: OnceLock<Option<bool>> = OnceLock::new();
    let named = |d: Option<&str>| d.filter(|d| !d.is_empty()).map(String::from);
    let asked = (named(assets), named(fonts_dir));
    let known = KNOWN.lock().unwrap();
    if let Some(found) = known.iter().find(|k| k.0 == asked) {
        return found.1.clone();
    }
    drop(known);
    let (family, file, answered) = color_font();
    let libass_color = *COLOR.get_or_init(color_probe);
    let libass_glyph = match libass_color {
        Some(true) => Some(true),
        Some(false) => glyph_probe(fonts_dir),
        None => None,
    };
    let assets = assets
        .filter(|a| !a.is_empty() && Path::new(a).is_dir())
        .map(String::from);
    let face = own_face();
    let mode = if libass_color == Some(true) {
        "color"
    } else if assets.is_some() || face.is_some() {
        "png"
    } else if family.is_some() && libass_glyph == Some(false) {
        "none"
    } else if family.is_some() || libass_glyph == Some(true) {
        "mono"
    } else {
        "none"
    };
    let detail = if !answered {
        "no fontconfig on this machine; the PNG overlay path needs none".into()
    } else if libass_color == Some(true) {
        format!(
            "{} renders in colour through libass on this ffmpeg",
            family.as_deref().unwrap_or("an installed face")
        )
    } else if let Some(family) = &family {
        match (libass_glyph, libass_color) {
            (Some(false), _) => format!(
                "{family} installed but libass draws no emoji glyph from it on this build (the render matches a code point no font has: an empty box or nothing)"
            ),
            (_, Some(false)) => {
                format!("{family} installed but libass renders it monochrome on this build")
            }
            _ => format!("{family} installed; the colour render probe was not run"),
        }
    } else if assets.is_some() {
        "no colour emoji family installed; using the PNG assets directory".into()
    } else if libass_glyph == Some(true) {
        "no colour emoji family installed; libass draws the emoji monochrome from an installed face"
            .into()
    } else {
        "no colour emoji family installed and no --emoji-assets directory".into()
    };
    let found = Support {
        mode,
        face,
        color_font: family,
        color_font_file: file,
        libass_color,
        libass_glyph,
        assets,
        detail,
    };
    KNOWN.lock().unwrap().push((asked, found.clone()));
    found
}

/// How large a picture is beside letters of this font size: as large against the letters in every
/// face, whatever part of the size their own em is (`em_share`).
pub fn side(size: f64, scale: f64, share: f64) -> i64 {
    (size * scale * (share / 0.86).min(1.0)).round_ties_even() as i64
}

/// Refuse more layers than --emoji-max.
pub fn refuse_too_many(count: usize, max: i128) {
    if count as i128 > max {
        die_with(
            "input",
            format!(
                "{count} emoji overlays would be built for this job (limit {max}, --emoji-max raises it); ffmpeg's filter graph and the per-frame cost both grow linearly -- split the job, or use --emoji none"
            ),
            DieOpts::default(),
        );
    }
}

/// The text without its emoji, and without the doubled spaces they leave.
pub fn words_only(text: &str) -> String {
    let mut left: Vec<char> = text.chars().collect();
    for (at, cluster) in emoji_clusters(&left).iter().rev() {
        left.drain(*at..at + cluster.len());
    }
    let blank = |c: char| c == ' ' || c == '\t';
    let mut out = String::new();
    for run in left.chunk_by(|a, b| blank(*a) && blank(*b)) {
        if run.len() > 1 {
            out.push(' ');
        } else {
            out.extend(run);
        }
    }
    out.trim_matches(ws).to_string()
}
