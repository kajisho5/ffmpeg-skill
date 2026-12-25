//! ffmpeg-skill's _platforms table, the parts the ported tools read: the --platform/--safe
//! vocabulary, the spellings resolve() maps onto a destination, and each destination's frame and
//! the share of each edge its app's own UI covers (look.py --safe).

/// PLATFORM_CHOICES: the compliance targets plus every alias, sorted.
use editing::places::{self, Safe};
pub const PLATFORM_CHOICES: [&str; 17] = [
    "broadcast",
    "custom",
    "facebook",
    "fb",
    "ig",
    "instagram",
    "linkedin",
    "podcast",
    "reels",
    "shorts",
    "tiktok",
    "twitter",
    "x",
    "youtube",
    "youtube-shorts",
    "yt",
    "yt-shorts",
];

const ALIASES: [(&str, &str); 7] = [
    ("youtube-shorts", "shorts"),
    ("yt-shorts", "shorts"),
    ("yt", "youtube"),
    ("instagram", "reels"),
    ("ig", "reels"),
    ("twitter", "x"),
    ("fb", "facebook"),
];

/// resolve(name): the destination a spelling names (lowercased, an alias mapped).
pub fn resolve(name: Option<&str>) -> Option<String> {
    let name = name.filter(|n| !n.is_empty())?;
    let key = name.trim().to_lowercase();
    Some(
        ALIASES
            .iter()
            .find(|(a, _)| *a == key)
            .map(|(_, c)| c.to_string())
            .unwrap_or(key),
    )
}

/// One edge set: the fraction of the frame the app's UI covers at top, bottom, left, right.
const SAFE_5: Safe = Safe::all(0.05);
const NO_SAFE: Safe = Safe::all(0.0);

/// (frame width, height) or None for an audio-only destination, and its safe zones.
pub fn frame_and_safe(name: &str) -> Option<(Option<(i64, i64)>, Safe)> {
    let vertical = Some((1080, 1920));
    let wide = Some((1920, 1080));
    Some(match name {
        "tiktok" => (vertical, places::TIKTOK),
        "reels" => (vertical, places::REELS),
        "shorts" => (vertical, places::SHORTS),
        "youtube" | "youtube-hdr" | "youtube-av1" | "facebook" | "broadcast" => (wide, SAFE_5),
        "x" => (Some((1280, 720)), SAFE_5),
        "linkedin" => (Some((1080, 1080)), SAFE_5),
        "podcast" | "custom" => (None, NO_SAFE),
        _ => return None,
    })
}

/// PLATFORMS[name]["fps"]: the frame rate a delivery is conformed to (None = left alone).
pub fn platform_fps(name: &str) -> Option<f64> {
    match name {
        "tiktok" | "reels" | "shorts" | "x" | "linkedin" | "facebook" => Some(30.0),
        _ => None,
    }
}
