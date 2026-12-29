//! Which font draws a text: the one its script needs, where the one asked for has no such letters
//! (_common.fonts of 4.x). fontconfig is asked where there is one; on Windows the Fonts folder is.

use crate::analysis::py_splitlines;
use crate::captions::pystrip;
use crate::chars::detect_script;
use crate::py::path_stem;
use crate::state::{info, record_fallback, warn};
use crate::text_tables::*;
use serde_json::json;
use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

const FONT_FLAG_HINT: &str = "pass a font file (--font-file on ffmpeg-skill overlay or graphics, --fonts-dir with --font on ffmpeg-skill caption)";

fn install_hint() -> String {
    format!(
        "install fonts-noto-cjk / fonts-noto-core (apt), brew install --cask font-noto-sans-cjk / font-noto-sans-arabic (mac), or {FONT_FLAG_HINT}"
    )
}

/// What one of fontconfig's programs prints; None where it is not there or does not end well.
fn fc(tool: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(crate::runner::which(tool)?)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn language_name(script: &str) -> &str {
    let named = LANGUAGE_NAMES.iter().find(|n| n.0 == script);
    named.map_or(script, |n| n.1)
}

/// What fontconfig calls the language of a script.
fn fc_lang(script: &str) -> Option<&'static str> {
    FC_LANG.iter().find(|l| l.0 == script).map(|l| l.1)
}

fn tag(lang: Option<&str>) -> String {
    lang.unwrap_or("").trim().to_lowercase().replace('_', "-")
}

/// font_key(script, lang): Han in a place that writes the traditional forms is a script of its own.
pub fn font_key(script: &'static str, lang: Option<&str>) -> &'static str {
    const HANT: [&str; 5] = ["zh-tw", "zh-hk", "zh-mo", "zh-hant", "yue"];
    let tag = tag(lang);
    let hant = |t: &&str| tag == **t || tag.strip_prefix(*t).is_some_and(|r| r.starts_with('-'));
    if script == "zh" && HANT.iter().any(hant) {
        "zh-hant"
    } else {
        script
    }
}

/// A font for a script: its file and its family.
#[derive(Clone, Debug, PartialEq)]
enum Entry {
    /// Nothing here can say which fonts there are.
    Unknown,
    /// None is installed.
    None,
    Found(String, String),
}

impl Entry {
    fn last_resort(&self) -> bool {
        matches!(self, Entry::Found(a, b) if format!("{a} {b}").to_lowercase().contains("unifont"))
    }
}

/// _fc_list_fonts(): every file with the letters of a language, and its families.
fn fc_list_fonts(lang: &str) -> Option<Vec<(String, Vec<String>)>> {
    let text = fc("fc-list", &[&format!(":lang={lang}"), "file", "family"])?;
    let mut out = vec![];
    for line in py_splitlines(&text) {
        let Some((path, families)) = line.split_once(": ") else {
            continue;
        };
        let path = pystrip(path);
        if path.is_empty() || !std::path::Path::new(path).exists() {
            continue;
        }
        let mut names: Vec<String> = families
            .split(',')
            .filter(|f| !pystrip(f).is_empty())
            .map(|f| pystrip(&f.replace("\\-", "-")).to_string())
            .collect();
        if names.is_empty() {
            names.push(path_stem(path));
        }
        out.push((path.to_string(), names));
    }
    Some(out)
}

fn uncached(script: &str) -> Entry {
    let Some(lang) = fc_lang(script) else {
        return Entry::None;
    };
    if crate::os::WINDOWS {
        let root = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let fonts = crate::py::path_join(&root, "Fonts");
        let of = WINDOWS_FONTS.iter().find(|w| w.0 == script);
        for (name, family) in of.map_or(&[][..], |w| w.1) {
            let file = crate::py::path_join(&fonts, name);
            if std::path::Path::new(&file).exists() {
                return Entry::Found(file, family.to_string());
            }
        }
        return if script == "vi" {
            Entry::Unknown
        } else {
            Entry::None
        };
    }
    let preferred: Vec<String> = PREFERRED_FAMILIES
        .iter()
        .find(|p| p.0 == script)
        .map_or(vec![], |p| p.1.iter().map(|f| f.to_lowercase()).collect());
    let Some(candidates) = fc_list_fonts(lang) else {
        return Entry::Unknown;
    };
    let mut scored = vec![];
    for (path, families) in candidates {
        let joined = families.join(" ").to_lowercase();
        let last_resort = joined.contains("unifont");
        if script == "vi" && last_resort {
            continue;
        }
        let stem = path_stem(&path).to_lowercase();
        let styled = ["bold", "italic", "oblique", "light", "thin", "black"]
            .iter()
            .any(|k| stem.contains(k));
        let named = |want: &str| families.iter().find(|f| f.to_lowercase().starts_with(want));
        let rank = preferred
            .iter()
            .position(|w| named(w).is_some())
            .unwrap_or(preferred.len());
        let family = preferred
            .get(rank)
            .and_then(|w| named(w))
            .unwrap_or(&families[0])
            .clone();
        scored.push((
            last_resort,
            rank,
            joined.contains("mono"),
            styled,
            path,
            family,
        ));
    }
    // of the faces of one file, the first fontconfig names
    scored.sort_by(|a, b| {
        let key = |r: &(bool, usize, bool, bool, String, String)| (r.0, r.1, r.2, r.3, r.4.clone());
        key(a).cmp(&key(b))
    });
    match scored.into_iter().next() {
        Some((.., path, family)) => Entry::Found(path, family),
        None => Entry::None,
    }
}

/// _script_font_entry(script)
fn entry_for(script: &'static str) -> Entry {
    static KNOWN: OnceLock<Mutex<HashMap<&'static str, Entry>>> = OnceLock::new();
    let known = KNOWN.get_or_init(Default::default);
    if let Some(e) = known.lock().unwrap().get(script) {
        return e.clone();
    }
    let e = uncached(script);
    known.lock().unwrap().insert(script, e.clone());
    e
}

/// script_font_status(script): `available`, `missing`, or `unknown`.
pub fn script_font_file(script: &'static str) -> Option<String> {
    match entry_for(script) {
        Entry::Found(path, _) => Some(path),
        _ => None,
    }
}

pub fn script_font_status(script: &'static str) -> &'static str {
    match entry_for(script) {
        Entry::Unknown => "unknown",
        Entry::None => "missing",
        Entry::Found(..) => "available",
    }
}

/// _fontconfig_family_coverage(): whether an installed font of that name has the script's letters.
fn family_covers(font: &str, script: &str) -> Option<bool> {
    let lang = fc_lang(script).filter(|_| !font.is_empty())?;
    let text = fc("fc-list", &[&format!(":lang={lang}:family={font}"), "file"])?;
    Some(!pystrip(&text).is_empty())
}

/// _installed_face_coverage(): the same of the one face fontconfig would take.
fn face_covers(family: &str, script: &str, bold: bool) -> Option<bool> {
    if crate::os::WINDOWS {
        return None;
    }
    let pattern = format!("{family}{}", if bold { ":bold" } else { "" });
    let text = fc("fc-match", &["--format", "%{family}\t%{lang}\n", &pattern])?;
    let (families, languages) = text.trim_end_matches(['\r', '\n']).split_once('\t')?;
    if families.is_empty() {
        return None;
    }
    let same = families
        .split(',')
        .any(|n| pystrip(n).to_lowercase() == pystrip(family).to_lowercase());
    if !crate::analysis::generic_family(family) && !same {
        return None;
    }
    let want = fc_lang(script)?.to_lowercase();
    Some(languages.to_lowercase().split('|').any(|l| l == want))
}

/// _scan_font_coverage(): whether a face in a file, or in a folder's files, has the script's letters.
fn files_cover(path: &str, script: &str, face: Option<u32>) -> Option<bool> {
    let want = fc_lang(script)?.to_lowercase();
    crate::runner::which("fc-scan")?;
    let mut targets = vec![path.to_string()];
    if std::path::Path::new(path).is_dir() {
        targets = crate::captions::font_files(path)?;
        if targets.is_empty() {
            return Some(false);
        }
    }
    let mut args = vec!["--format", "%{index}\t%{lang}\n"];
    args.extend(targets.iter().map(String::as_str));
    let text = fc("fc-scan", &args)?;
    let mut matched = false;
    for line in py_splitlines(&text) {
        let Some((index, languages)) = line.split_once('\t') else {
            continue;
        };
        if face.is_some_and(|f| index != f.to_string()) {
            continue;
        }
        matched = true;
        if languages
            .split('|')
            .any(|t| pystrip(t).to_lowercase() == want)
        {
            return Some(true);
        }
    }
    if face.is_some() && !matched {
        None
    } else {
        Some(false)
    }
}

/// Letters only Vietnamese has, written in one character or in several: `marked` one of them, or đ
/// beside a vowel it shares with others.
fn vietnamese(text: &str) -> bool {
    let (mut marked, mut d, mut shared) = (false, false, false);
    let mut base = ' ';
    for c in text.chars() {
        match c {
            'Ơ' | 'ơ' | 'Ư' | 'ư' | '\u{1EA0}'..='\u{1EF9}' => marked = true,
            'Đ' | 'đ' => d = true,
            'Ă' | 'ă' | 'Ã' | 'ã' | 'Ĩ' | 'ĩ' | 'Ũ' | 'ũ' => shared = true,
            _ => {}
        }
        let vowel = "aeiouyAEIOUYăâêôĂÂÊÔ".contains(base);
        match c {
            // horn, hook above, dot below: put together only here
            '\u{31B}' => marked |= "oOuU".contains(base),
            '\u{309}' | '\u{323}' => marked |= vowel,
            '\u{303}' => {
                marked |= "eEyYăâêôĂÂÊÔ".contains(base);
                shared |= "aAiIuU".contains(base);
            }
            '\u{306}' if "aA".contains(base) => {
                shared = true;
                base = if base == 'a' { 'ă' } else { 'Ă' };
                continue;
            }
            '\u{302}' if "aeoAEO".contains(base) => {
                base = match base {
                    'a' => 'â',
                    'e' => 'ê',
                    'o' => 'ô',
                    'A' => 'Â',
                    'E' => 'Ê',
                    _ => 'Ô',
                };
                continue;
            }
            '\u{300}' | '\u{301}' => {
                marked |= "ăâêôĂÂÊÔ".contains(base) || c == '\u{300}' && "yY".contains(base)
            }
            _ => {}
        }
        if !crate::chars::combining(c) {
            base = c;
        }
    }
    marked || d && shared
}

/// What a tool knows about the font it was asked for.
#[derive(Default)]
pub struct Asked<'a> {
    pub lang: Option<&'a str>,
    pub font: Option<&'a str>,
    /// The font was typed, so it is kept.
    pub explicit: bool,
    pub file: Option<&'a str>,
    pub bold: bool,
    pub fonts_dir: Option<&'a str>,
}

/// script_font_for_text(text, ...): the text's script, and the file and family to draw it with where
/// the script needs another font than the one there is.
pub fn script_font_for_text(text: &str, a: &Asked) -> (&'static str, Option<(String, String)>) {
    let script = detect_script(text, a.lang);
    let mut key = font_key(script, a.lang);
    if script == "latin" {
        let language = tag(a.lang);
        let language = match language.split('-').next().unwrap_or("") {
            "vie" => "vi",
            l => l,
        };
        if language == "vi" && !pystrip(text).is_empty()
            || (language.is_empty() || language == "vi") && vietnamese(text)
        {
            key = "vi";
        }
    }
    if key == "latin" || a.file.is_some_and(|f| !f.is_empty()) {
        return (script, None);
    }
    let shown = if key == "vi" { key } else { script };
    let named = language_name(key);
    let dir = a.fonts_dir.filter(|d| !d.is_empty());
    if let Some(font) = a.font.filter(|f| a.explicit && !f.is_empty()) {
        let covers = if key == "vi" {
            let (face, found) = match dir {
                Some(d) => crate::captions::fonts_dir_face_index(d, font, a.bold),
                None => (None, Some(false)),
            };
            match face {
                Some((path, index)) => files_cover(&path, key, Some(index)),
                None if found != Some(false) => None,
                None => face_covers(font, key, a.bold),
            }
        } else {
            Some(family_covers(font, key) != Some(false))
        };
        match covers {
            None => {
                warn(
                    &format!(
                        "font: could not verify Vietnamese coverage for '{font}'. Check the burned accents or {FONT_FLAG_HINT}."
                    ),
                    "font_coverage_unverified",
                    vec![("script", json!(key))],
                );
            }
            Some(false) => {
                warn(
                    &format!(
                        "font: '{font}' does not cover {named} text on this machine; keeping it as asked (drop --font, or {FONT_FLAG_HINT}, to pick one by script automatically)"
                    ),
                    "font_lacks_script",
                    vec![("font", json!(font)), ("script", json!(shown))],
                );
            }
            Some(true) => {}
        }
        return (script, None);
    }
    if let Some(d) = dir {
        let covered = if std::path::Path::new(d).is_dir() {
            files_cover(d, key, None)
        } else {
            None
        };
        match covered {
            Some(true) => return (script, None),
            None => {
                warn(
                    &format!(
                        "font: could not verify that {d} covers {named} text (no fc-scan on this machine); using it as given"
                    ),
                    "font_coverage_unverified",
                    vec![("fonts_dir", json!(d)), ("script", json!(shown))],
                );
                return (script, None);
            }
            Some(false) => {
                record_fallback(
                    &format!(
                        "font: no face in {d} covers {named} text; picking one by script instead (the directory is still searched first)"
                    ),
                    "fonts_dir_lacks_script",
                    vec![("fonts_dir", json!(d)), ("script", json!(shown))],
                );
            }
        }
    }
    let mut entry = entry_for(key);
    if key == "zh-hant" && (entry == Entry::None || entry.last_resort()) {
        let simplified = entry_for(script);
        if let Entry::Found(file, _) = &simplified
            && (entry == Entry::None || !simplified.last_resort())
        {
            record_fallback(
                &format!(
                    "font: no {named} face is installed; drawing with {file}, a Simplified Chinese face whose glyph forms differ in places (install fonts-noto-cjk or a TC font)"
                ),
                "font_variant_missing",
                vec![("lang", json!(a.lang)), ("file", json!(file))],
            );
            entry = simplified;
            key = script;
        }
    }
    match entry {
        Entry::Unknown => {
            warn(
                &format!(
                    "font: could not verify that this machine can render {} text (no working fontconfig); rendering with the font as given -- doctor --json .fonts.scripts reports what is known",
                    language_name(key)
                ),
                "font_coverage_unverified",
                vec![("script", json!(shown))],
            );
            (script, None)
        }
        Entry::None => crate::state::die_with(
            "input",
            format!(
                "no installed font covers {} text on this machine — {}",
                language_name(key),
                install_hint()
            ),
            Default::default(),
        ),
        Entry::Found(file, family) => {
            info(&format!("font: {file} (covers {key})"));
            (script, Some((file, family)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vietnamese_is_known_by_its_letters_put_together_or_not() {
        for t in [
            "Hôm nay chúng ta sẽ xem",
            "đã xong",
            "ơi",
            "Ho\u{302}\u{301}",
            "nu\u{31B}\u{301}",
            "a\u{323}",
            "đ a\u{303}",
        ] {
            assert!(vietnamese(t), "{t}");
        }
        for t in [
            "Mañana",
            "São Paulo",
            "đ",
            "Ḍ d\u{323}",
            "ação",
            "e\u{301}",
            "Zażółć",
            "a\u{302}",
        ] {
            assert!(!vietnamese(t), "{t}");
        }
    }
}
