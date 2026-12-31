//! What is written: which kind of file its name asks for, which codecs that holds, and how it is
//! encoded.

use crate::make::source::Source;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Video,
    Gif,
    /// One picture.
    Still,
    Sound,
    /// What is said, written down.
    Words,
}

const EXTENSIONS: &[(&str, Kind)] = &[
    ("mp4", Kind::Video),
    ("m4v", Kind::Video),
    ("mov", Kind::Video),
    ("mkv", Kind::Video),
    ("webm", Kind::Video),
    ("gif", Kind::Gif),
    ("jpg", Kind::Still),
    ("jpeg", Kind::Still),
    ("png", Kind::Still),
    ("webp", Kind::Still),
    ("mp3", Kind::Sound),
    ("m4a", Kind::Sound),
    ("aac", Kind::Sound),
    ("wav", Kind::Sound),
    ("flac", Kind::Sound),
    ("ogg", Kind::Sound),
    ("opus", Kind::Sound),
    ("srt", Kind::Words),
    ("vtt", Kind::Words),
    ("txt", Kind::Words),
];

/// Every extension that is taken, for the help.
pub fn known() -> String {
    let all: Vec<&str> = EXTENSIONS.iter().map(|(name, _)| *name).collect();
    all.join(", ")
}

pub fn ext(path: &str) -> String {
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase()
}

pub fn kind(path: &str) -> Option<Kind> {
    let e = ext(path);
    EXTENSIONS.iter().find(|x| x.0 == e).map(|x| x.1)
}

/// Whether the file named takes this source's picture as it is.
pub fn holds_picture(output: &str, src: &Source) -> bool {
    let codec = src.meta["video"]["codec"].as_str().unwrap_or("");
    match ext(output).as_str() {
        "mp4" | "m4v" => ["h264", "hevc", "av1", "mpeg4"].contains(&codec),
        "mov" => ["h264", "hevc", "mpeg4", "prores", "mjpeg", "dnxhd"].contains(&codec),
        "mkv" => true,
        "webm" => ["vp8", "vp9", "av1"].contains(&codec),
        _ => false,
    }
}

pub fn holds_sound(output: &str, src: &Source) -> bool {
    let codec = src.meta["audio"]["codec"].as_str().unwrap_or("");
    match ext(output).as_str() {
        "mp4" | "m4v" => ["aac", "mp3", "ac3", "eac3", "alac"].contains(&codec),
        "mov" => ["aac", "mp3", "ac3", "alac", "pcm_s16le", "pcm_s24le"].contains(&codec),
        "mkv" => true,
        "webm" => ["opus", "vorbis"].contains(&codec),
        "m4a" => ["aac", "alac"].contains(&codec),
        "aac" => codec == "aac",
        "mp3" => codec == "mp3",
        "wav" => codec.starts_with("pcm_s"),
        "flac" => codec == "flac",
        "ogg" => ["vorbis", "opus", "flac"].contains(&codec),
        "opus" => codec == "opus",
        _ => false,
    }
}

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// How good the picture is: by a level of quality, or by the bits it may have each second.
#[derive(Clone, Debug)]
pub enum Quality {
    Crf(i64),
    Bits(u64),
}

/// The picture's encoder for `output`.
pub fn picture(output: &str, quality: &Quality, preset: &str) -> Vec<String> {
    if ext(output) == "webm" {
        let mut a = args(&[
            "-c:v",
            "libvpx-vp9",
            "-row-mt",
            "1",
            "-deadline",
            "good",
            "-cpu-used",
            "4",
        ]);
        match quality {
            // about what the same number means to x264
            Quality::Crf(n) => a.extend([
                "-crf".into(),
                (n + 12).min(63).to_string(),
                "-b:v".into(),
                "0".into(),
            ]),
            Quality::Bits(b) => a.extend(["-b:v".into(), b.to_string()]),
        }
        a.extend(args(&["-pix_fmt", "yuv420p"]));
        return a;
    }
    let mut a = args(&["-c:v", "libx264", "-preset", preset, "-pix_fmt", "yuv420p"]);
    // 0 loses nothing, which is more than this profile allows
    if !matches!(quality, Quality::Crf(0)) {
        a.extend(args(&["-profile:v", "high"]));
    }
    match quality {
        Quality::Crf(n) => a.extend(["-crf".into(), (*n).min(51).to_string()]),
        Quality::Bits(b) => a.extend([
            "-b:v".into(),
            b.to_string(),
            "-maxrate".into(),
            (b * 3 / 2).to_string(),
            "-bufsize".into(),
            (b * 2).to_string(),
        ]),
    }
    a.extend(args(&[
        "-colorspace",
        "bt709",
        "-color_primaries",
        "bt709",
        "-color_trc",
        "bt709",
        "-color_range",
        "tv",
    ]));
    if ext(output) != "mkv" {
        a.extend(args(&["-movflags", "+faststart"]));
    }
    a
}

/// The sound's encoder for `output`. `bits`: each second, where the size is limited.
pub fn sound(output: &str, bits: Option<u64>) -> Vec<String> {
    let rate = |b: u64| bits.unwrap_or(b).to_string();
    let mut a = match ext(output).as_str() {
        "webm" | "opus" => args(&["-c:a", "libopus", "-b:a", &rate(128_000)]),
        "mp3" => args(&["-c:a", "libmp3lame", "-q:a", "2"]),
        "wav" => args(&["-c:a", "pcm_s16le"]),
        "flac" => args(&["-c:a", "flac"]),
        "ogg" => args(&["-c:a", "libvorbis", "-q:a", "6"]),
        _ => args(&["-c:a", "aac", "-b:a", &rate(192_000)]),
    };
    if bits.is_some() && ext(output) == "mp3" {
        a = args(&["-c:a", "libmp3lame", "-b:a", &rate(128_000)]);
    }
    a
}

/// One picture's own settings.
pub fn still(output: &str) -> Vec<String> {
    match ext(output).as_str() {
        "png" => args(&["-c:v", "png"]),
        "webp" => args(&["-c:v", "libwebp", "-quality", "90"]),
        _ => args(&["-c:v", "mjpeg", "-q:v", "2", "-pix_fmt", "yuvj420p"]),
    }
}
