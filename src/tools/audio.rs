//! audio: a port of ffmpeg-skill's audio.py. Audio post on the main track (the input's
//! --audio-stream, or --replace's sound): denoise, the voice presets, a typed parametric EQ, gain
//! and a per-sample gain envelope, typed dynamics (gate, compressor, limiter, a true-peak limiter
//! run 4x oversampled), channel picking, downmix, mono/stereo, widening and pan, tempo and an exact
//! length in samples; a music bed (looped, placed, faded, ducked under the speech by a sidechain
//! gate) and an effects bed, both checked before anything runs; fades, resampling and the conform
//! to the picture, which is stream-copied (an audio extension drops it). --track writes one audio
//! stream per source, named and tagged; --mute writes the picture alone. The written file is
//! measured where the call asked for a number (length in samples, rate, channels, true peak, the
//! envelope's windows, the EQ's peak). tests/compare.py runs both on the same inputs.

use crate::analysis::{dry_run_input_pending, own_length, probe_soft, py_splitlines, sound_clock};
use crate::args::{
    Opt, Parsed, Ty, Val, apply_common, choice, common_plain, opt, parse_opts, refuse_unread,
    replaced,
};
use crate::decision::{
    KEEP_TOP_BAND, LOSSLESS_AUDIO_EXT, PAD_SOUND_FROM_ZERO, audio_codec_for, conform_filter,
    conform_to_length, default_output, file_origin, fmt_secs, late_sound_lead, stream_starts,
    truthy,
};
use crate::emit::emit;
use crate::eq;
use crate::eq::py_repr;
use crate::mixing::{
    atempo_chain_with_lead, db_to_linear, find_numbers, fmt_g, is_audio_output,
    measured_level_dbfs, own_end, path_denied,
};
use crate::probe::{Role, probe, probe_stream};
use crate::py::{g, path_suffix, py_str, repr, round_int};
use crate::round_to;
use crate::runner::{
    absent_word, ffmpeg_base, refuse_output_is_input, require_tool, run_ffmpeg,
    run_keeping_subtitles, run_quiet,
};
use crate::state::{DieOpts, die, die_with, info, refuse, st, warn};
use serde_json::{Map, Value, json};

const TOOL: &str = "audio";
const DOWNMIX_PAN: &str =
    "pan=stereo|FL<FL+0.707*FC+0.707*BL+0.707*SL|FR<FR+0.707*FC+0.707*BR+0.707*SR";
const VOICE_DENOISE: &str = "afftdn=nf=-25:tn=1";
const VOICE_LIMITER: &str = "alimiter=limit=0.891251:level=disabled:latency=1";
const DUCK_THRESHOLD_DB: f64 = -26.0206;
const DUCK_GATE_RATIO: f64 = 9000.0;
const DUCK_KEY_DC: &str = "dcshift=shift=0.000001";
const TRUE_PEAK_OVERSAMPLE: i64 = 4;
const TRUE_PEAK_TOLERANCE_DB: f64 = 0.1;
const TRUE_PEAK_PASSES: usize = 3;
const GAIN_RANGE_DB: (f64, f64) = (-96.0, 24.0);
const GAIN_MAX_POINTS: usize = 10000;
const GAIN_INTERPOLATIONS: [&str; 3] = ["linear_db", "linear_amplitude", "step"];
const GAIN_PAST_END_SLACK: f64 = 0.01;
const GAIN_TOLERANCE_DB: f64 = 0.5;
const GAIN_STEP_WINDOWS: usize = 6;
const GAIN_MIN_STRETCH: f64 = 0.004;
const GAIN_LEVEL_FLAGS: [&str; 16] = [
    "denoise",
    "voice",
    "gate",
    "compress",
    "limit",
    "music",
    "effects",
    "replace",
    "stereo_widen",
    "downmix",
    "mono",
    "stereo",
    "fade_in",
    "fade_out",
    "eq",
    "eq_file",
];
const PAN_LAWS: [f64; 4] = [-3.0, -4.5, -6.0, 0.0];
pub const SAMPLE_RATE_RANGE: (i128, i128) = (1000, 768000);

/// `--sample-rate` of any tool: FFmpeg works for ever towards 50 Hz, and no player takes it.
pub fn sample_rate_in_range(sr: i128) {
    if !(SAMPLE_RATE_RANGE.0 <= sr && sr <= SAMPLE_RATE_RANGE.1) {
        die(format!(
            "--sample-rate must be {}..{} Hz, got {sr}",
            SAMPLE_RATE_RANGE.0, SAMPLE_RATE_RANGE.1
        ));
    }
}
const OPUS_DECODED_RATE: i64 = 48000;
const TRACK_CONTAINERS: [&str; 3] = [".mov", ".mkv", ".mp4"];
const TRACK_REFUSED: [&str; 34] = [
    "denoise",
    "voice",
    "mute",
    "gain",
    "gain_envelope",
    "gain_point",
    "music",
    "effects",
    "replace",
    "fade_in",
    "fade_out",
    "stereo",
    "mono",
    "music_start",
    "effects_start",
    "stereo_widen",
    "pan",
    "music_pan",
    "effects_pan",
    "pan_law",
    "channel",
    "downmix",
    "tempo",
    "length_samples",
    "sample_rate",
    "compress",
    "limit",
    "gate",
    "on_silent",
    "silence_threshold",
    "eq",
    "eq_file",
    "eq_max_gain",
    "",
];
const GAIN_HINT: &str = "--gain-envelope FILE is {\"interpolation\": \"linear_db\", \"points\": [{\"t\": 12.0, \"gain_db\": 0}, ...]}; --gain-point is T=DB, as 12.2=-6";

/// DYNAMICS: every typed flag, its filter option, unit and range.
/// (flag dest, filter option, unit, low, high)
type Dyn = (&'static str, &'static str, &'static str, f64, f64);
const DYNAMICS: [(&str, &[Dyn]); 3] = [
    (
        "acompressor",
        &[
            ("comp_threshold", "threshold", "dB", -60.0, 0.0),
            ("comp_ratio", "ratio", "x", 1.0, 20.0),
            ("comp_attack", "attack", "ms", 0.01, 2000.0),
            ("comp_release", "release", "ms", 0.01, 9000.0),
            ("comp_makeup", "makeup", "dB", 0.0, 36.0),
            ("comp_knee", "knee", "dB", 0.0, 18.06),
        ],
    ),
    (
        "alimiter",
        &[
            ("limit_ceiling", "limit", "dB", -24.0, 0.0),
            ("limit_attack", "attack", "ms", 0.1, 80.0),
            ("limit_release", "release", "ms", 1.0, 8000.0),
        ],
    ),
    (
        "agate",
        &[
            ("gate_threshold", "threshold", "dB", -60.0, 0.0),
            ("gate_ratio", "ratio", "x", 1.0, 9000.0),
            ("gate_attack", "attack", "ms", 0.01, 9000.0),
            ("gate_release", "release", "ms", 0.01, 9000.0),
            ("gate_range", "range", "dB", -90.0, 0.0),
            ("gate_knee", "knee", "dB", 0.0, 18.06),
        ],
    ),
];

fn f(names: &[&'static str], dest: &'static str, help: &'static str, d: Option<f64>) -> Opt {
    opt(
        names,
        dest,
        Ty::Float,
        help,
        d.map_or(Val::None, Val::Float),
    )
}

/// f() for a time.
fn secs(names: &[&'static str], dest: &'static str, help: &'static str, d: Option<f64>) -> Opt {
    Opt {
        ty: Ty::Seconds,
        ..f(names, dest, help, d)
    }
}

fn flag(names: &[&'static str], dest: &'static str) -> Opt {
    opt(names, dest, Ty::Flag, "", Val::Bool(false))
}

fn s(names: &[&'static str], dest: &'static str) -> Opt {
    opt(names, dest, Ty::Str, "", Val::None)
}

fn choices_none(names: &[&'static str], dest: &'static str, ch: &[&'static str]) -> Opt {
    Opt {
        choices: Some(ch.to_vec()),
        ..opt(names, dest, Ty::Str, "", Val::None)
    }
}

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        s(&["-o", "--output"], "output"),
        flag(&["--denoise"], "denoise"),
        f(
            &["--denoise-floor"],
            "denoise_floor",
            "the level under which sound is noise, in dB, -60..-20 (default -25; nearer to 0 takes more away; the level is followed from there as the sound goes on)",
            Some(-25.0),
        ),
        f(&["--denoise-strength"], "denoise_strength", "", None),
        Opt {
            choices: Some(vec!["light", "medium", "strong"]),
            ..opt(&["--voice"], "voice", Ty::Optional("medium"), "", Val::None)
        },
        flag(&["--mute"], "mute"),
        f(
            &["--gain"],
            "gain",
            "gain in dB applied to the main track, -96..96 (added to --gain-envelope's, which runs after it)",
            None,
        ),
        s(&["--gain-envelope"], "gain_envelope"),
        opt(&["--gain-point"], "gain_point", Ty::Append, "", Val::None),
        choices_none(
            &["--gain-interpolation"],
            "gain_interpolation",
            &GAIN_INTERPOLATIONS,
        ),
        choices_none(
            &["--gain-envelope-target"],
            "gain_envelope_target",
            &["main", "music", "effects"],
        ),
        s(&["--music"], "music"),
        secs(
            &["--music-start"],
            "music_start",
            "start the music at SECONDS on the output timeline, 0..100000 seconds; must be within the main sound (default 0)",
            Some(0.0),
        ),
        f(
            &["--music-volume"],
            "music_volume",
            "music level in dB relative to full scale (default -14)",
            Some(-14.0),
        ),
        flag(&["--duck"], "duck"),
        f(
            &["--duck-amount"],
            "duck_amount",
            "how many dB the music is lowered under speech, 0..60 (default 12)",
            Some(12.0),
        ),
        f(
            &["--duck-threshold"],
            "duck_threshold",
            "sidechain threshold in dBFS, -60..0: the main track is heard as speech above this (default -26.02, 0.05 linear)",
            Some(DUCK_THRESHOLD_DB),
        ),
        f(
            &["--duck-attack"],
            "duck_attack",
            "ms the bed takes to duck once speech starts, 0.01..2000 (default 20)",
            Some(20.0),
        ),
        f(
            &["--duck-release"],
            "duck_release",
            "ms the bed takes to come back up after speech, 0.01..9000 (default 400)",
            Some(400.0),
        ),
        s(&["--effects"], "effects"),
        secs(
            &["--effects-start"],
            "effects_start",
            "start the effects at SECONDS on the output timeline, 0..100000 seconds; must be within the main sound (default 0)",
            Some(0.0),
        ),
        f(
            &["--effects-volume"],
            "effects_volume",
            "effects level in dB relative to full scale (default -14)",
            Some(-14.0),
        ),
        f(
            &["--music-pan"],
            "music_pan",
            "--pan (-1 is full left, +1 full right) for the --music bed, before it is mixed and ducked",
            None,
        ),
        f(
            &["--effects-pan"],
            "effects_pan",
            "--pan (-1 is full left, +1 full right) for the --effects bed, before it is mixed",
            None,
        ),
        flag(&["--music-loop"], "music_loop"),
        secs(&["--fade-in"], "fade_in", "seconds", Some(0.0)),
        secs(
            &["--fade-out"],
            "fade_out",
            "seconds; fades the whole final mix (voice included)",
            Some(0.0),
        ),
        secs(
            &["--music-fade-out"],
            "music_fade_out",
            "seconds; fades only the music bed at the end, voice untouched",
            Some(0.0),
        ),
        flag(&["--stereo"], "stereo"),
        flag(&["--mono"], "mono"),
        f(
            &["--stereo-widen"],
            "stereo_widen",
            "widen the stereo image, 0..1 (0 = untouched, 1 = maximum); needs a real stereo source: a mono input is refused (duplicating it leaves both channels identical, so there is nothing to widen) and more than two channels are refused unless --downmix folds them to stereo first",
            None,
        ),
        f(
            &["--pan"],
            "pan",
            "place a mono track in the stereo field, or balance a stereo one (not summed), at P: -1 is full left, 0 the centre, +1 full right. After --channel / --downmix and --stereo-widen",
            None,
        ),
        f(
            &["--pan-law"],
            "pan_law",
            "dB each side loses at the centre: -3 (default, constant power), -4.5, -6 (linear) or 0; applies to every pan flag",
            None,
        ),
        opt(
            &["--channel"],
            "channel",
            Ty::Int,
            "keep only channel N of the track (0-based, in the track's own order), as a 1-channel output (--stereo duplicates it to both sides); checked on the output by probe",
            Val::None,
        ),
        opt(
            &["--sample-rate"],
            "sample_rate",
            Ty::Int,
            "resample the output to HZ (aresample); checked on the output by probe. Default: the track's own rate",
            Val::None,
        ),
        flag(&["--downmix"], "downmix"),
        s(&["--replace"], "replace"),
        f(
            &["--tempo"],
            "tempo",
            "change the tempo of the main track keeping its pitch (atempo; 2 = twice as fast, half as long), 0.1..10; outside 0.5..2.0 it is a chain of atempo stages. Refused on the input's own sound while its picture is stream-copied (use ffmpeg-skill fit --method speed)",
            None,
        ),
        opt(
            &["--length-samples"],
            "length_samples",
            Ty::Int,
            "pad with silence or trim the output to exactly N samples per channel at the output rate (an audio output only: beside a picture the sound is conformed to the picture)",
            Val::None,
        ),
        flag(&["--compress"], "compress"),
        f(
            &["--comp-threshold"],
            "comp_threshold",
            "dBFS above which gain is reduced, -60..0 (ffmpeg default -18.06, its linear 0.125)",
            None,
        ),
        f(
            &["--comp-ratio"],
            "comp_ratio",
            "ratio 1..20 (default 2)",
            None,
        ),
        f(
            &["--comp-attack"],
            "comp_attack",
            "ms 0.01..2000 (default 20)",
            None,
        ),
        f(
            &["--comp-release"],
            "comp_release",
            "ms 0.01..9000 (default 250)",
            None,
        ),
        f(
            &["--comp-makeup"],
            "comp_makeup",
            "make-up gain dB 0..36 (default 0)",
            None,
        ),
        f(
            &["--comp-knee"],
            "comp_knee",
            "knee width dB 0..18.06 (ffmpeg's linear 1..8; default 9.03, its 2.82843)",
            None,
        ),
        flag(&["--limit"], "limit"),
        choices_none(&["--limit-mode"], "limit_mode", &["sample", "true-peak"]),
        f(
            &["--limit-ceiling"],
            "limit_ceiling",
            "ceiling dBFS (dBTP with --limit-mode true-peak) -24..0 (default 0)",
            None,
        ),
        f(
            &["--limit-attack"],
            "limit_attack",
            "ms 0.1..80 (default 5)",
            None,
        ),
        f(
            &["--limit-release"],
            "limit_release",
            "ms 1..8000 (default 50)",
            None,
        ),
        flag(&["--gate"], "gate"),
        f(
            &["--gate-threshold"],
            "gate_threshold",
            "dBFS below which the gate closes, -60..0 (default -18.06, ffmpeg's linear 0.125)",
            None,
        ),
        f(
            &["--gate-ratio"],
            "gate_ratio",
            "ratio 1..9000 (default 2)",
            None,
        ),
        f(
            &["--gate-attack"],
            "gate_attack",
            "ms 0.01..9000 (default 20)",
            None,
        ),
        f(
            &["--gate-release"],
            "gate_release",
            "ms 0.01..9000 (default 250)",
            None,
        ),
        f(
            &["--gate-range"],
            "gate_range",
            "attenuation when closed, dB -90..0 (default -24.26, ffmpeg's linear 0.06125)",
            None,
        ),
        f(
            &["--gate-knee"],
            "gate_knee",
            "knee width dB 0..18.06 (ffmpeg's linear 1..8; default 9.03, its 2.82843)",
            None,
        ),
        opt(&["--eq"], "eq", Ty::Append, "", Val::None),
        s(&["--eq-file"], "eq_file"),
        f(
            &["--eq-max-gain"],
            "eq_max_gain",
            "refuse, never clamp, a band beyond +-DB, 0..24 (a curve: asked and applied)",
            None,
        ),
        opt(
            &["--audio-stream"],
            "audio_stream",
            Ty::Int,
            "which audio stream of the input to process, 0-based in file order (probe lists them under audio_streams)",
            Val::Int(0),
        ),
        opt(&["--track"], "track", Ty::Append, "", Val::None),
        opt(
            &["--track-name", "--track-title"],
            "track_name",
            Ty::Append,
            "",
            Val::None,
        ),
        opt(
            &["--track-lang", "--track-language"],
            "track_lang",
            Ty::Append,
            "",
            Val::None,
        ),
        s(&["--bitrate"], "bitrate"),
        choice(&["--on-silent"], "on_silent", &["warn", "fail"], "warn"),
        f(
            &["--silence-threshold"],
            "silence_threshold",
            "peak level in dBFS at or below which a track counts as silent (default -50)",
            Some(-50.0),
        ),
    ];
    o.extend(common_plain());
    o
}

/// The parsed call, read the way audio.py reads `args`.
struct A<'p> {
    p: &'p Parsed,
    opts: &'p [Opt],
    input: String,
}

impl A<'_> {
    fn s(&self, k: &str) -> Option<String> {
        self.p.str(k)
    }
    /// a string option given and not empty (Python's truthiness)
    fn st(&self, k: &str) -> Option<String> {
        self.p.str(k).filter(|x| !x.is_empty())
    }
    fn f(&self, k: &str) -> Option<f64> {
        self.p.float(k)
    }
    fn f0(&self, k: &str) -> f64 {
        self.p.float(k).unwrap_or(0.0)
    }
    fn b(&self, k: &str) -> bool {
        self.p.flag(k)
    }
    fn i(&self, k: &str) -> Option<i128> {
        self.p.int(k)
    }
    fn list(&self, k: &str) -> Vec<String> {
        self.p.list(k)
    }
    /// bool(getattr(args, k))
    fn truthy(&self, k: &str) -> bool {
        match self.p.get(k) {
            Val::None => false,
            Val::Bool(b) => *b,
            Val::Str(s) => !s.is_empty(),
            Val::Int(i) => *i != 0,
            Val::Float(x) => *x != 0.0,
            Val::Rate(r) => r.value != 0.0,
            Val::List(l) => !l.is_empty(),
        }
    }
    /// getattr(args, k) != ap.get_default(k)
    fn differs(&self, k: &str) -> bool {
        let Some(o) = self.opts.iter().find(|o| o.dest == k) else {
            return false;
        };
        match (self.p.get(k), &o.default) {
            (Val::None, Val::None) => false,
            (Val::Float(x), Val::Float(y)) => x != y,
            (Val::Int(x), Val::Int(y)) => x != y,
            (Val::Str(x), Val::Str(y)) => x != y,
            (Val::Bool(x), Val::Bool(y)) => x != y,
            _ => true,
        }
    }
    fn audio_stream(&self) -> i64 {
        self.p.int("audio_stream").unwrap_or(0) as i64
    }
}

/// afftdn, started at this level of noise and following it.
fn denoise_filter(floor: f64) -> String {
    format!("afftdn=nf={}:tn=1", g(floor))
}

/// The filters of --voice at one of its levels, with --denoise's own in the place of the one it has.
fn voice_chain(level: &str, floor: Option<f64>) -> String {
    let medium = format!(
        "highpass=f=80,deesser=i=0.4,{VOICE_DENOISE},acompressor=threshold=-18dB:ratio=3:attack=5:release=80:makeup=2"
    );
    let chain = match level {
        "light" => "highpass=f=80,acompressor=threshold=-18dB:ratio=2:attack=5:release=80:makeup=1"
            .to_string(),
        "strong" => format!(
            "{medium},deesser=i=0.6,acompressor=threshold=-24dB:ratio=4:attack=5:release=120:makeup=3,{VOICE_LIMITER}"
        ),
        _ => medium,
    };
    let Some(floor) = floor else { return chain };
    let stage = denoise_filter(floor);
    if chain.contains(VOICE_DENOISE) {
        return chain.replace(VOICE_DENOISE, &stage);
    }
    chain.replacen("highpass=f=80,", &format!("highpass=f=80,{stage},"), 1)
}

/// FFmpeg 6.1 can lose the final partial block in amix when the voice
/// and gate have different packet sizes. Reblock the dry branch after
/// splitting. Keep its exact length even for a short replacement track.
pub fn speech_duck_split() -> &'static str {
    if crate::runner::ffmpeg_version().0 == 6 {
        "[main]asplit=2[voice][sc];[voice]asetnsamples=n=1024:p=0[mainA]"
    } else {
        "[main]asplit=2[mainA][sc]"
    }
}

/// Duck a `[music]` bed with the `[sc]` speech key using the audio tool's
/// default threshold and response. The result is `[ducked]`, still floating point.
pub fn speech_duck_graph(amount_db: f64) -> Vec<String> {
    duck_graph(DUCK_THRESHOLD_DB, amount_db, 20., 400.)
}

/// duck_graph(threshold_db, amount_db, attack, release)
fn duck_graph(threshold: f64, amount: f64, attack: f64, release: f64) -> Vec<String> {
    // sidechaingate can read mismatched frame lengths from the padded bed
    // and the key. On FFmpeg 7.1 the same PCM then gives different samples
    // on consecutive runs. Reblock both without extending the last key.
    let cut = 1.0 - 10f64.powf(-amount / 20.0);
    vec![
        "[music]asplit=2[mdry][mraw];[mraw]apad,asetnsamples=n=1024:p=0[mwet]".into(),
        format!("[sc]{DUCK_KEY_DC},asetnsamples=n=1024:p=0[key]"),
        format!(
            "[mwet][key]sidechaingate=threshold={}:ratio={}:range=0:knee=1:attack={}:release={}[mspeech]",
            fmt_g(db_to_linear(threshold), 6),
            g(DUCK_GATE_RATIO),
            g(attack),
            g(release)
        ),
        format!(
            "[mspeech]volume={}[mcut]",
            crate::decision::no_negative_zero(fmt_g(-cut, 6), "0")
        ),
        "[mdry][mcut]amix=inputs=2:duration=first:normalize=0[ducked]".into(),
    ]
}

/// dynamics_filter(name, args)
fn dynamics_filter(name: &str, a: &A) -> String {
    let (_, flags) = DYNAMICS.iter().find(|(n, _)| *n == name).unwrap();
    let mut opts = vec![];
    for (flag, o, unit, lo, hi) in flags.iter() {
        let Some(value) = a.f(flag) else { continue };
        if !(*lo <= value && value <= *hi) {
            let u = if *unit != "x" { *unit } else { "" };
            die(format!(
                "--{} {} is outside {}..{} {u}",
                flag.replace('_', "-"),
                g(value),
                g(*lo),
                g(*hi)
            )
            .trim_end()
            .to_string()
                + &format!(" (the range ffmpeg's {name} accepts)"));
        }
        if *unit == "dB" {
            opts.push(format!("{o}={}", fmt_g(db_to_linear(value), 6)));
        } else {
            opts.push(format!("{o}={}", g(value)));
        }
    }
    if name == "alimiter" {
        opts.push("level=disabled".into());
        opts.push("latency=1".into());
    }
    if opts.is_empty() {
        name.to_string()
    } else {
        format!("{name}={}", opts.join(":"))
    }
}

fn ffprobe(args: &[&str]) -> crate::runner::Output {
    let mut cmd = vec![require_tool("ffprobe")];
    cmd.extend(args.iter().map(|x| x.to_string()));
    run_quiet(cmd)
}

/// preflight_beds(args): every problem with every extra file, before anything runs.
fn preflight_beds(a: &A) -> Vec<Value> {
    let mut beds: Vec<(&str, String)> = vec![];
    for (fl, k) in [
        ("--replace", "replace"),
        ("--music", "music"),
        ("--effects", "effects"),
    ] {
        if let Some(v) = a.st(k) {
            beds.push((fl, v));
        }
    }
    for t in a.list("track") {
        beds.push(("--track", t));
    }
    let mut problems = vec![];
    if beds.is_empty() {
        return problems;
    }
    require_tool("ffprobe");
    for (fl, path) in beds {
        if dry_run_input_pending(&path) {
            continue;
        }
        let p = std::path::Path::new(&path);
        let reason = if path_denied(&path) || !p.exists() {
            Some(
                if path_denied(&path) {
                    "permission denied"
                } else {
                    "missing"
                }
                .to_string(),
            )
        } else if p.is_dir() {
            Some("a directory, not a file".into())
        } else if p.metadata().map(|m| m.len() == 0).unwrap_or(false) {
            Some("empty (0 bytes)".into())
        } else {
            let out = ffprobe(&[
                "-v",
                "error",
                "-show_entries",
                "stream=codec_type",
                "-of",
                "csv=p=0",
                &path,
            ]);
            let kinds: Vec<&str> = py_splitlines(&out.stdout)
                .into_iter()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect();
            if out.code != 0 || kinds.is_empty() {
                let err = out.stderr.trim();
                let lines = py_splitlines(err);
                Some(format!(
                    "unreadable: {}",
                    lines.last().copied().unwrap_or("no streams")
                ))
            } else if !kinds.contains(&"audio") {
                Some("no audio stream".into())
            } else {
                None
            }
        };
        if let Some(r) = reason {
            problems.push(json!({"flag": fl, "path": path, "reason": r}));
        }
    }
    problems
}

/// find_silent_tracks(args, problems)
fn find_silent_tracks(a: &A, problems: &[Value], threshold: f64) -> Vec<Value> {
    let bad: Vec<&str> = problems
        .iter()
        .map(|p| p["path"].as_str().unwrap_or(""))
        .collect();
    let mut tracks: Vec<(String, String, Option<i64>)> = vec![];
    for (fl, k) in [
        ("--replace", "replace"),
        ("--music", "music"),
        ("--effects", "effects"),
    ] {
        if let Some(v) = a.st(k)
            && !bad.contains(&v.as_str())
        {
            tracks.push((fl.into(), v, None));
        }
    }
    if a.b("duck") && a.st("replace").is_none() {
        tracks.push(("input".into(), a.input.clone(), Some(a.audio_stream())));
    }
    let mut silent = vec![];
    if st().dry_run {
        return silent;
    }
    for (fl, path, stream) in tracks {
        if dry_run_input_pending(&path) || !std::path::Path::new(&path).is_file() {
            continue;
        }
        if let Some((_, peak)) = measured_level_dbfs(&path, None, stream)
            && peak <= threshold
        {
            silent.push(json!({"flag": fl, "path": path, "peak_db": peak}));
        }
    }
    silent
}

/// probe(path, role="inspect", required=False)
fn inspect_soft(path: &str) -> Value {
    let p = std::path::Path::new(path);
    if !p.exists() || p.is_dir() || p.metadata().map(|m| m.len() == 0).unwrap_or(false) {
        return json!({});
    }
    probe_stream(path, Role::Inspect, 0)
}

/// bed_channels(path)
fn bed_channels(path: &str) -> i64 {
    if dry_run_input_pending(path) {
        return 0;
    }
    inspect_soft(path)["audio"]["channels"]
        .as_i64()
        .unwrap_or(0)
}

/// The first line of a one-entry ffprobe csv answer, as an int when it is all digits.
fn csv_int(out: &crate::runner::Output) -> i64 {
    let text = out.stdout.trim();
    let first = py_splitlines(text).first().copied().unwrap_or("");
    let t = first.trim();
    if !text.is_empty() && !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()) {
        t.parse().unwrap_or(0)
    } else {
        0
    }
}

/// main_track_channels(args, meta)
fn main_track_channels(a: &A, meta: &Value) -> i64 {
    if let Some(r) = a.st("replace") {
        if dry_run_input_pending(&r) || !std::path::Path::new(&r).is_file() {
            return 0;
        }
        return csv_int(&ffprobe(&[
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=channels",
            "-of",
            "csv=p=0",
            &r,
        ]));
    }
    let streams = meta["audio_streams"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let n = a.audio_stream();
    if n >= 0 && (n as usize) < streams.len() {
        return streams[n as usize]["channels"].as_i64().unwrap_or(0);
    }
    meta["audio"]["channels"].as_i64().unwrap_or(0)
}

/// main_track_timing(args, meta)
fn main_track_timing(a: &A, meta: &Value) -> (Option<f64>, f64) {
    let track = if let Some(r) = a.st("replace") {
        if dry_run_input_pending(&r) {
            json!({})
        } else {
            probe_stream(&r, Role::Inspect, 0)
        }
    } else if a.audio_stream() != 0 {
        probe_stream(&a.input, Role::Inspect, a.audio_stream())
    } else {
        meta.clone()
    };
    let stop = own_end(&track["audio"]);
    (
        stop.map(|s| s - file_origin(&track)),
        stream_starts(&track).1.max(0.0),
    )
}

/// main_track_lead(args, meta)
fn main_track_lead(a: &A, meta: &Value) -> f64 {
    if let Some(r) = a.st("replace") {
        return if dry_run_input_pending(&r) {
            0.0
        } else {
            late_sound_lead(&probe(&r, Role::Input))
        };
    }
    if a.audio_stream() == 0 || truthy(&meta["dry_run"]) {
        return late_sound_lead(meta);
    }
    let sel = format!("a:{}", a.audio_stream());
    let out = ffprobe(&[
        "-v",
        "error",
        "-select_streams",
        &sel,
        "-show_entries",
        "stream=start_time",
        "-of",
        "csv=p=0",
        &a.input,
    ]);
    let text = out.stdout.trim();
    let Some(first) = py_splitlines(text).first().copied() else {
        return 0.0;
    };
    let Some(v) = crate::state::parse_py_float(first.trim().trim_matches(',')) else {
        return 0.0;
    };
    let lead = v - file_origin(meta);
    if lead > 0.0005 { lead } else { 0.0 }
}

/// main_track_rate(args, meta)
fn main_track_rate(a: &A, meta: &Value) -> i64 {
    if let Some(r) = a.st("replace") {
        if dry_run_input_pending(&r) || !std::path::Path::new(&r).is_file() {
            return 0;
        }
        return csv_int(&ffprobe(&[
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=sample_rate",
            "-of",
            "csv=p=0",
            &r,
        ]));
    }
    let streams = meta["audio_streams"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let n = a.audio_stream();
    let track = if n >= 0 && (n as usize) < streams.len() {
        streams[n as usize].clone()
    } else {
        meta["audio"].clone()
    };
    track["sample_rate"].as_i64().unwrap_or(0)
}

/// atempo_steps(factor)
fn atempo_steps(mut factor: f64) -> Vec<f64> {
    let mut steps = vec![];
    while factor > 2.0 {
        steps.push(2.0);
        factor /= 2.0;
    }
    while factor < 0.5 {
        steps.push(0.5);
        factor /= 0.5;
    }
    steps.push(factor);
    steps
}

fn quiet_ffmpeg(args: &[&str]) -> crate::runner::Output {
    let mut cmd = vec![require_tool("ffmpeg")];
    cmd.extend(args.iter().map(|x| x.to_string()));
    run_ffmpeg(cmd, false)
}

/// decoded_samples(path, stream)
fn decoded_samples(path: &str, stream: usize) -> Option<i64> {
    let map = format!("0:a:{stream}");
    let out = quiet_ffmpeg(&[
        "-hide_banner",
        "-nostats",
        "-i",
        path,
        "-map",
        &map,
        "-af",
        "astats=measure_perchannel=none:measure_overall=Number_of_samples",
        "-f",
        "null",
        "-",
    ]);
    let found: Vec<String> = py_splitlines(&out.stderr)
        .into_iter()
        .filter(|l| l.contains("Number of samples:"))
        .map(|l| {
            let tail = l.rsplit(':').next().unwrap_or("");
            tail.trim().to_string()
        })
        .collect();
    let last = found.last()?;
    if out.code == 0 && !last.is_empty() && last.chars().all(|c| c.is_ascii_digit()) {
        last.parse().ok()
    } else {
        None
    }
}

/// length_step(path, codec, expected)
fn length_step(path: &str, codec: &str, expected: i128) -> Value {
    let measured = decoded_samples(path, 0);
    let lossless = ["pcm_", "flac", "alac", "wavpack", "tta"]
        .iter()
        .any(|p| codec.starts_with(p));
    let tolerance: i64 = if lossless {
        0
    } else {
        match codec {
            "aac" => 1024,
            "mp3" => 1152,
            "opus" => 960,
            "vorbis" => 2048,
            "ac3" | "eac3" => 1536,
            _ => 2048,
        }
    };
    let mut step = json!({"step": "length_samples", "expected": expected, "measured": measured,
        "tolerance_samples": tolerance, "codec": codec});
    match measured {
        None => {
            step["ok"] = json!(false);
            step["reason"] = json!("not_measured");
        }
        Some(m) => step["ok"] = json!((m as i128 - expected).abs() <= tolerance as i128),
    }
    step
}

/// The limiter with its ceiling brought down by `over` dB, and that ceiling; where it states none it
/// ran at alimiter's own, 0 dB.
fn lowered(limiter: &str, over: f64) -> (String, f64) {
    let (before, now) = limiter.split_once("alimiter=").unwrap_or(("", limiter));
    let (old, after) = match now.strip_prefix("limit=") {
        Some(stated) => {
            let end = stated.find(|c: char| !c.is_ascii_digit() && c != '.');
            let (digits, after) = stated.split_at(end.unwrap_or(stated.len()));
            (digits.parse().unwrap_or(1.0), after.to_string())
        }
        None => (1.0, format!(":{now}")),
    };
    let inner: f64 = (old / db_to_linear(over)).max(0.0625);
    (format!("{before}alimiter=limit={inner:.6}{after}"), inner)
}

/// true_peak_limiter(limiter, rate)
fn true_peak_limiter(limiter: &str, rate: i64) -> String {
    format!(
        "aresample={}:{KEEP_TOP_BAND},{limiter},aresample={rate}:{KEEP_TOP_BAND}",
        rate * TRUE_PEAK_OVERSAMPLE
    )
}

/// re.findall(r"True peak:\s*Peak:\s*(-?[\d.]+|-inf)\s*dBFS", text)
fn true_peaks(text: &str) -> Vec<String> {
    let ws = [' ', '\t', '\n', '\r', '\x0b', '\x0c'];
    let mut out = vec![];
    let mut from = 0;
    while let Some(i) = text[from..].find("True peak:") {
        let start = from + i + "True peak:".len();
        from = start;
        let t = text[start..].trim_start_matches(ws);
        let Some(t) = t.strip_prefix("Peak:") else {
            continue;
        };
        let t = t.trim_start_matches(ws);
        let b = t.as_bytes();
        let mut j = usize::from(b.first() == Some(&b'-'));
        let k = j;
        while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.') {
            j += 1;
        }
        let (val, rest) = if j > k {
            (t[..j].to_string(), &t[j..])
        } else if let Some(r) = t.strip_prefix("-inf") {
            ("-inf".to_string(), r)
        } else {
            continue;
        };
        if rest.trim_start_matches(ws).starts_with("dBFS") {
            out.push(val);
        }
    }
    out
}

/// true_peak_step(path, ceiling)
fn true_peak_step(path: &str, ceiling: f64) -> Value {
    let out = quiet_ffmpeg(&[
        "-hide_banner",
        "-nostats",
        "-i",
        path,
        "-map",
        "0:a:0",
        "-af",
        "ebur128=peak=true",
        "-f",
        "null",
        "-",
    ]);
    let found = true_peaks(&out.stderr);
    let mut step =
        json!({"step": "true_peak", "expected": ceiling, "tolerance": TRUE_PEAK_TOLERANCE_DB});
    let Some(last) = found.last().filter(|_| out.code == 0) else {
        step["measured"] = Value::Null;
        step["ok"] = json!(false);
        step["reason"] = json!("not_measured");
        return step;
    };
    if last == "-inf" {
        step["measured"] = Value::Null;
        step["ok"] = json!(true);
        step["reason"] = json!("silent");
        return step;
    }
    let v: f64 = last.parse().unwrap_or(0.0);
    step["measured"] = json!(v);
    step["ok"] = json!(v <= ceiling + TRUE_PEAK_TOLERANCE_DB);
    step
}

/// One point of an envelope as it was given: its name, t and gain as read (an int stays an int).
struct Env {
    points: Vec<(f64, f64)>,
    interpolation: String,
}

fn gain_bad(msg: String, path: &Option<String>) -> ! {
    refuse(
        "input",
        "gain_envelope_invalid",
        msg,
        Some(GAIN_HINT.into()),
        json!({"path": path}),
    )
}

/// format(v, "g") of a JSON number.
fn vg(v: &Value) -> String {
    match v.as_i64() {
        Some(i) if v.is_i64() || v.is_u64() => i.to_string(),
        _ => g(v.as_f64().unwrap_or(0.0)),
    }
}

/// load_gain_envelope(args, dur)
fn load_gain_envelope(a: &A, dur: f64) -> Env {
    let path = a.s("gain_envelope");
    let given = a.list("gain_point");
    if path.as_deref().is_some_and(|p| !p.is_empty()) && !given.is_empty() {
        refuse(
            "input",
            "gain_envelope_conflict",
            "--gain-envelope and --gain-point both give the envelope",
            Some("use one of them".into()),
            json!({"flags": ["--gain-envelope", "--gain-point"]}),
        );
    }
    let mut interp = a
        .s("gain_interpolation")
        .unwrap_or_else(|| "linear_db".into());
    let mut rows: Vec<(String, Value, Value)> = vec![];
    if let Some(p) = path.clone().filter(|p| !p.is_empty()) {
        let fp = std::path::Path::new(&p);
        if !fp.is_file() {
            gain_bad(
                format!(
                    "--gain-envelope {p}: {}",
                    if fp.exists() {
                        "not a regular file"
                    } else {
                        absent_word(&p)
                    }
                ),
                &path,
            );
        }
        let doc = crate::pyjson::read_json_said(&p)
            .unwrap_or_else(|e| gain_bad(format!("--gain-envelope {p} {e}"), &path));
        if !doc.is_object() || !doc.get("points").is_some_and(Value::is_array) {
            gain_bad(
                format!("--gain-envelope {p} must be a JSON object holding a `points` list"),
                &path,
            );
        }
        if a.s("gain_interpolation").is_some() {
            refuse(
                "input",
                "gain_envelope_conflict",
                "--gain-interpolation is given beside --gain-envelope, whose file holds its own `interpolation`",
                Some("put the interpolation in the file, or use --gain-point".into()),
                json!({"flags": ["--gain-envelope", "--gain-interpolation"]}),
            );
        }
        let iv = doc
            .get("interpolation")
            .cloned()
            .unwrap_or(json!("linear_db"));
        let known = iv
            .as_str()
            .is_some_and(|x| GAIN_INTERPOLATIONS.contains(&x));
        if !known {
            gain_bad(
                format!(
                    "--gain-envelope {p}: interpolation {} is not one of {}",
                    py_repr(&iv),
                    GAIN_INTERPOLATIONS.join(", ")
                ),
                &path,
            );
        }
        interp = iv.as_str().unwrap().to_string();
        for (i, pt) in doc["points"].as_array().unwrap().iter().enumerate() {
            if pt.is_object() {
                rows.push((
                    format!("point {i}"),
                    pt.get("t").cloned().unwrap_or(Value::Null),
                    pt.get("gain_db").cloned().unwrap_or(Value::Null),
                ));
            } else {
                rows.push((format!("point {i}"), Value::Null, Value::Null));
            }
        }
    } else {
        for text in &given {
            let (t, db) = text.split_once('=').unwrap_or((text.as_str(), ""));
            let (Some(t), Some(db)) = (
                crate::state::parse_py_float(t),
                crate::state::parse_py_float(db),
            ) else {
                gain_bad(
                    format!(
                        "--gain-point {} is not T=DB (seconds, then dB, as 12.2=-6)",
                        repr(text)
                    ),
                    &path,
                );
            };
            let fv = |x: f64| {
                serde_json::Number::from_f64(x).map_or(json!(x.to_string()), Value::Number)
            };
            rows.push((format!("--gain-point {text}"), fv(t), fv(db)));
        }
    }
    if rows.is_empty() || rows.len() > GAIN_MAX_POINTS {
        gain_bad(
            format!(
                "an envelope needs 1..{GAIN_MAX_POINTS} points, got {}",
                rows.len()
            ),
            &path,
        );
    }
    let mut points: Vec<(f64, f64)> = vec![];
    for (name, t, db) in &rows {
        let ok = |v: &Value| v.is_number() && v.as_f64().is_some_and(f64::is_finite);
        if !ok(t) || !ok(db) {
            gain_bad(
                format!("{name}: t and gain_db must be finite numbers"),
                &path,
            );
        }
        let (tf, dbf) = (t.as_f64().unwrap(), db.as_f64().unwrap());
        if tf < 0.0
            || points
                .last()
                .is_some_and(|last: &(f64, f64)| tf < last.0 || (tf == last.0 && interp != "step"))
        {
            refuse(
                "input",
                "gain_envelope_order",
                if points.is_empty() {
                    format!("{name}: t {} is before 0", vg(t))
                } else {
                    format!("{name}: t {} is not after the point before it", vg(t))
                },
                Some("t is seconds, strictly increasing (equal times are allowed with interpolation step, where they are a jump)".into()),
                json!({"point": name, "t": t}),
            );
        }
        if !(GAIN_RANGE_DB.0 <= dbf && dbf <= GAIN_RANGE_DB.1) {
            refuse(
                "input",
                "gain_envelope_range",
                format!(
                    "{name}: {} dB is outside {}..{}",
                    vg(db),
                    g(GAIN_RANGE_DB.0),
                    g(GAIN_RANGE_DB.1)
                ),
                None,
                json!({"point": name, "gain_db": db}),
            );
        }
        if dur != 0.0 && tf > dur + GAIN_PAST_END_SLACK {
            refuse(
                "input",
                "gain_envelope_past_end",
                format!(
                    "{name}: t {} is after the end of the media ({dur:.3} s)",
                    vg(t)
                ),
                Some("drop the point, or move it inside the media".into()),
                json!({"point": name, "t": t, "duration": round_to(dur, 3)}),
            );
        }
        points.push((tf, dbf));
    }
    Env {
        points,
        interpolation: interp,
    }
}

/// gain_segments(env): (a, slope, t0) per stretch.
fn gain_segments(env: &Env) -> Vec<(f64, f64, f64)> {
    let p = &env.points;
    let n = p.len();
    let amp = env.interpolation == "linear_amplitude";
    let val = |db: f64| if amp { 10f64.powf(db / 20.0) } else { db };
    let mut segs = vec![];
    for k in 0..=n {
        let prev = p[k.saturating_sub(1)];
        let a = val(prev.1);
        let flat = env.interpolation == "step" || k == 0 || k == n || p[k].0 == p[k - 1].0;
        let slope = if flat {
            0.0
        } else {
            (val(p[k].1) - a) / (p[k].0 - p[k - 1].0)
        };
        segs.push((a, slope, prev.0));
    }
    segs
}

/// gain_envelope_filter(env)
fn gain_envelope_filter(env: &Env) -> String {
    let segs = gain_segments(env);
    let leaf = |k: usize| -> String {
        let (a, slope, t0) = segs[k];
        if slope != 0.0 {
            format!(
                "({}+({})*(t-{}))",
                fmt_g(a, 12),
                fmt_g(slope, 12),
                fmt_g(t0, 12)
            )
        } else {
            fmt_g(a, 12)
        }
    };
    fn node(lo: usize, hi: usize, leaf: &dyn Fn(usize) -> String, pts: &[(f64, f64)]) -> String {
        let mid = (lo + hi) / 2;
        if lo == hi {
            leaf(lo)
        } else {
            format!(
                "if(lt(t,{}),{},{})",
                fmt_g(pts[mid].0, 12),
                node(lo, mid, leaf, pts),
                node(mid + 1, hi, leaf, pts)
            )
        }
    }
    let tree = node(0, env.points.len(), &leaf, &env.points);
    let gain = if env.interpolation == "linear_amplitude" {
        tree
    } else {
        format!("pow(10,({tree})/20)")
    };
    format!("aeval=exprs='val(ch)*{gain}':channel_layout=same")
}

/// gain_at(env, t)
fn gain_at(env: &Env, t: f64) -> f64 {
    let k = env.points.iter().filter(|p| p.0 <= t).count();
    let (a, slope, t0) = gain_segments(env)[k];
    let value = a + slope * (t - t0);
    if env.interpolation == "linear_amplitude" {
        20.0 * value.log10()
    } else {
        value
    }
}

/// window_rms(path, start, length, stream)
fn window_rms(path: &str, start: f64, length: f64, stream: i64) -> Option<f64> {
    let (ss, tt, map) = (
        format!("{start:.6}"),
        format!("{length:.6}"),
        format!("0:a:{stream}"),
    );
    let out = quiet_ffmpeg(&[
        "-hide_banner",
        "-nostats",
        "-ss",
        &ss,
        "-t",
        &tt,
        "-i",
        path,
        "-map",
        &map,
        "-af",
        "astats=measure_perchannel=none:measure_overall=RMS_level",
        "-f",
        "null",
        "-",
    ]);
    let found = find_numbers(&out.stderr, "RMS level dB:", false);
    if out.code == 0 {
        found.last().and_then(|x| x.parse().ok())
    } else {
        None
    }
}

/// gain_envelope_step(source, stream, output, env, dur, offset_db)
fn gain_envelope_step(
    source: &str,
    stream: i64,
    output: &str,
    env: &Env,
    dur: f64,
    offset: f64,
) -> Value {
    let mut times = vec![0.0];
    times.extend(env.points.iter().map(|p| p.0));
    times.push(if dur != 0.0 {
        dur
    } else {
        env.points.last().unwrap().0
    });
    let stretches: Vec<(f64, f64)> = times
        .windows(2)
        .map(|w| (w[0], w[1]))
        .filter(|(a, b)| b - a >= GAIN_MIN_STRETCH)
        .collect();
    let picks: Vec<usize> = if stretches.len() > GAIN_STEP_WINDOWS {
        let mut v: Vec<usize> = (0..GAIN_STEP_WINDOWS)
            .map(|i| {
                round_int(i as f64 * (stretches.len() - 1) as f64 / (GAIN_STEP_WINDOWS - 1) as f64)
                    as usize
            })
            .collect();
        v.sort();
        v.dedup();
        v
    } else {
        (0..stretches.len()).collect()
    };
    let mut rows = vec![];
    for i in picks {
        let (a, b) = stretches[i];
        let mid = (a + b) / 2.0;
        let width = 0.2f64.min((b - a) / 4.0);
        let before = window_rms(source, mid - width / 2.0, width, stream);
        let after = window_rms(output, mid - width / 2.0, width, 0);
        if let (Some(before), Some(after)) = (before, after) {
            let want = round_to(gain_at(env, mid) + offset, 3);
            rows.push(json!({"start": round_to(mid - width / 2.0, 4), "end": round_to(mid + width / 2.0, 4),
                "expected_db": want, "measured_db": round_to(after - before, 3),
                "ok": (after - before - want).abs() <= GAIN_TOLERANCE_DB}));
        }
    }
    let mut step =
        json!({"step": "gain_envelope", "tolerance": GAIN_TOLERANCE_DB, "windows": rows});
    if rows.is_empty() {
        step["ok"] = json!(false);
        step["reason"] = json!("not_measured");
    } else {
        step["ok"] = json!(rows.iter().all(|r| r["ok"] == true));
    }
    step
}

/// pan_plan(position, law, channels)
fn pan_plan(position: f64, law: f64, channels: i64) -> (String, Value) {
    let pi = std::f64::consts::PI;
    let left = |p: f64| -> f64 {
        let power = ((p + 1.0) * pi / 4.0).cos();
        let linear = (1.0 - p) / 2.0;
        if law == -3.0 {
            power
        } else if law == -6.0 {
            linear
        } else if law == -4.5 {
            (power * linear).sqrt()
        } else {
            1.0f64.min(1.0 - p)
        }
    };
    let balance = channels != 1;
    let mut gains = [left(position), left(-position)];
    if balance {
        let c = left(0.0);
        gains = gains.map(|x| 1.0f64.min(x / c));
    }
    gains = gains.map(|x| if x > 1e-9 { x } else { 0.0 });
    let spec = gains
        .iter()
        .enumerate()
        .map(|(i, x)| format!("c{i}={}*c{}", fmt_g(*x, 8), if balance { i } else { 0 }))
        .collect::<Vec<_>>()
        .join("|");
    let db = |x: f64| {
        if x != 0.0 {
            json!(round_to(20.0 * x.log10(), 2))
        } else {
            Value::Null
        }
    };
    (
        format!("pan=stereo|{spec}"),
        json!({"position": position, "law": law, "mode": if balance { "balance" } else { "place" },
            "gains_db": {"left": db(gains[0]), "right": db(gains[1])}}),
    )
}

/// pan_source(pans, key, position, law, channels)
fn pan_source(
    pans: &mut Map<String, Value>,
    key: &str,
    position: Option<f64>,
    law: Option<f64>,
    channels: i64,
) -> Vec<String> {
    let Some(position) = position else {
        return vec![];
    };
    if channels > 2 {
        refuse(
            "input",
            "pan_channels",
            format!("{key} needs a mono or stereo track; this one has {channels} channels"),
            Some("add --downmix (the balance is then applied to the stereo fold-down) or pick one channel with --channel N; a bed with more than two channels is not panned".into()),
            json!({"source": key, "channels": channels}),
        );
    }
    let (filt, entry) = pan_plan(position, law.unwrap_or(-3.0), channels);
    pans.insert(key.into(), entry);
    vec![filt]
}

/// property_step(name, expected, measured)
fn property_step(name: &str, expected: i128, measured: &Value) -> Value {
    match measured.as_i64() {
        Some(v) => {
            json!({"step": name, "expected": expected, "measured": v, "ok": v as i128 == expected})
        }
        None => {
            json!({"step": name, "expected": expected, "measured": null, "ok": false, "reason": "not_measured"})
        }
    }
}

/// check_track_flags(ap, args, output)
fn check_track_flags(a: &A, output: &str) {
    let ext = path_suffix(output).to_lowercase();
    let labels_only = a.list("track").is_empty();
    if !TRACK_CONTAINERS.contains(&ext.as_str()) {
        refuse(
            "input",
            "track_container",
            if labels_only {
                format!(
                    "--track-name / --track-lang label the input's own sound, and {} cannot hold it with a name and a language",
                    repr(output)
                )
            } else {
                format!(
                    "--track writes one audio stream per track, and {} cannot hold them with a name and a language each",
                    repr(output)
                )
            },
            Some("write -o NAME.mov, .mkv or .mp4 (a WAV, FLAC or MP3 holds one stream; FFmpeg's MXF muxer writes no track names or languages and cuts every track to the shortest)".into()),
            json!({"output": output, "extension": ext}),
        );
    }
    let clash: Vec<String> = TRACK_REFUSED
        .iter()
        .filter(|n| !n.is_empty() && a.differs(n))
        .map(|n| format!("--{}", n.replace('_', "-")))
        .collect();
    if !clash.is_empty() {
        refuse(
            "input",
            "track_rebuilds_sound",
            format!(
                "{} changes the sound, and {}",
                clash[0],
                if labels_only {
                    "--track-name / --track-lang label the input's own sound as it is"
                } else {
                    "--track writes every track as it is"
                }
            ),
            Some(if labels_only {
                "run the sound flags first (-o stem.wav), then label the result's own sound with --track-name / --track-lang".into()
            } else {
                "run ffmpeg-skill audio on each stem first (-o stem.wav), then add the results with --track"
                    .into()
            }),
            json!({"flags": clash}),
        );
    }
    for code in a.list("track_lang") {
        let ok = code.len() == 3 && code.chars().all(|c| c.is_ascii_lowercase());
        if !code.is_empty() && !ok {
            refuse(
                "input",
                "track_language",
                format!(
                    "--track-lang {} is not an ISO 639-2 language code (three lowercase letters)",
                    repr(&code)
                ),
                Some("eng, jpn, fra, deu, spa, or und for undetermined".into()),
                json!({"language": code}),
            );
        }
    }
    if a.s("bitrate").is_some() && ext != ".mp4" {
        die(format!(
            "--bitrate has no effect on the PCM tracks of a {ext} output; drop it, or write .mp4 (AAC)"
        ));
    }
}

/// read_tracks(output, titles)
fn read_tracks(output: &str, titles: &[String]) -> Vec<Value> {
    let out = ffprobe(&[
        "-v",
        "error",
        "-select_streams",
        "a",
        "-show_entries",
        "stream=channels,sample_rate:stream_tags=language,title,handler_name",
        "-of",
        "json",
        output,
    ]);
    let doc: Value = serde_json::from_str(if out.stdout.is_empty() {
        "{}"
    } else {
        &out.stdout
    })
    .unwrap_or(json!({}));
    let streams = doc["streams"].as_array().cloned().unwrap_or_default();
    let mut found = vec![];
    for (i, s) in streams.iter().enumerate() {
        let tags = &s["tags"];
        let rate: i64 = match &s["sample_rate"] {
            Value::String(x) => x.parse().unwrap_or(0),
            Value::Number(n) => n.as_i64().unwrap_or(0),
            _ => 0,
        };
        let samples = decoded_samples(output, i);
        let title = match tags["title"].as_str().filter(|x| !x.is_empty()) {
            Some(t) => json!(t),
            None => {
                if i < titles.len() && !titles[i].is_empty() {
                    tags["handler_name"].clone()
                } else {
                    Value::Null
                }
            }
        };
        let language = match tags["language"].as_str().filter(|x| !x.is_empty()) {
            Some(l) => json!(l),
            None => json!("und"),
        };
        found.push(json!({"title": title, "language": language, "channels": s["channels"],
            "duration": match samples { Some(n) if rate != 0 => json!(round_to(n as f64 / rate as f64, 3)), _ => Value::Null }}));
    }
    found
}

/// write_tracks(args, meta, output)
fn write_tracks(a: &A, meta: &Value, output: &str) {
    let has_video = truthy(&meta["video"]);
    let ext = path_suffix(output).to_lowercase();
    let tracks_in = a.list("track");
    let mut sources: Vec<String> = vec![];
    if truthy(&meta["audio"]) {
        sources.push(a.input.clone());
    }
    sources.extend(tracks_in.iter().cloned());
    let (mut titles, mut langs) = (a.list("track_name"), a.list("track_lang"));
    for (fl, given) in [("--track-name", &titles), ("--track-lang", &langs)] {
        if given.len() > sources.len() {
            refuse(
                "input",
                "track_labels",
                format!(
                    "{} {fl} values for {} track(s)",
                    given.len(),
                    sources.len()
                ),
                Some("the input's own sound is track 0, then each --track in order; an empty value leaves a track as it is".into()),
                json!({"flag": fl, "given": given.len(), "tracks": sources.len()}),
            );
        }
    }
    titles.resize(sources.len(), String::new());
    langs.resize(sources.len(), String::new());
    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), a.input.clone()]);
    for t in &tracks_in {
        cmd.extend(["-i".into(), t.clone()]);
    }
    if has_video {
        cmd.extend(["-map", "0:v:0", "-c:v", "copy"].map(String::from));
    }
    if truthy(&meta["audio"]) {
        cmd.extend(["-map".into(), format!("0:a:{}", a.audio_stream())]);
    }
    for i in 0..tracks_in.len() {
        cmd.extend(["-map".into(), format!("{}:a:0", i + 1)]);
    }
    if ext == ".mp4" {
        cmd.extend(audio_codec_for(output, a.s("bitrate").as_deref()));
    } else {
        cmd.extend(["-c:a".into(), "pcm_s24le".into()]);
    }
    for (i, (title, lang)) in titles.iter().zip(&langs).enumerate() {
        let mut tags = vec![("title", title.clone()), ("language", lang.clone())];
        if ext != ".mkv" {
            tags.push(("handler_name", title.clone()));
        }
        for (k, v) in tags {
            if !v.is_empty() {
                cmd.extend([format!("-metadata:s:a:{i}"), format!("{k}={v}")]);
            }
        }
    }
    let mut dropped = false;
    if has_video {
        if ext != ".mkv" {
            cmd.extend(["-movflags".into(), "+faststart".into()]);
        }
        dropped = run_keeping_subtitles(cmd, output);
    } else {
        cmd.push(output.to_string());
        run_ffmpeg(cmd, true);
    }
    let r = probe(output, Role::Output);
    let dry = st().dry_run;
    let blank = json!({"title": null, "language": null, "channels": null, "duration": null});
    let mut found: Vec<Value> = if dry {
        titles
            .iter()
            .zip(&langs)
            .map(|(t, l)| {
                let mut b = blank.clone();
                b["title"] = if t.is_empty() { Value::Null } else { json!(t) };
                b["language"] = if l.is_empty() { Value::Null } else { json!(l) };
                b
            })
            .collect()
    } else {
        read_tracks(output, &titles)
    };
    while found.len() < sources.len() {
        found.push(blank.clone());
    }
    let tracks: Vec<Value> = sources
        .iter()
        .enumerate()
        .map(|(i, src)| {
            let mut m = Map::new();
            m.insert("index".into(), json!(i));
            m.insert("file".into(), json!(src));
            for (k, v) in found[i].as_object().unwrap() {
                m.insert(k.clone(), v.clone());
            }
            Value::Object(m)
        })
        .collect();
    info(&format!(
        "wrote {output} ({} audio track(s){})",
        sources.len(),
        if has_video {
            ", video stream-copied"
        } else {
            ""
        }
    ));
    let mut steps: Vec<Value> = vec![];
    if !dry {
        let mut want = vec![];
        for i in 0..sources.len() {
            if titles[i].is_empty() && langs[i].is_empty() {
                continue;
            }
            let mut w = Map::new();
            w.insert("index".into(), json!(i));
            if !titles[i].is_empty() {
                w.insert("title".into(), json!(titles[i]));
            }
            if !langs[i].is_empty() {
                w.insert("language".into(), json!(langs[i]));
            }
            want.push(w);
        }
        let got: Vec<Map<String, Value>> = want
            .iter()
            .map(|w| {
                let mut gm = w.clone();
                let idx = w["index"].as_u64().unwrap_or(0) as usize;
                for k in w.keys().filter(|k| *k != "index") {
                    gm.insert(k.clone(), tracks[idx][k].clone());
                }
                gm
            })
            .collect();
        if !want.is_empty() {
            steps.push(
                json!({"step": "track_tags", "expected": want, "measured": got, "ok": got == want}),
            );
        }
        let unmeasured: Vec<usize> = tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t["duration"].is_null())
            .map(|(i, _)| i)
            .collect();
        if !unmeasured.is_empty() {
            steps.push(json!({"step": "track_duration", "ok": false, "reason": "not_measured", "tracks": unmeasured}));
        }
        let picture = own_length(&r["video"]);
        let fps = r["video"]["fps"].as_f64().filter(|x| *x != 0.0);
        if let Some(pic) = picture.filter(|x| *x != 0.0) {
            let over: Vec<usize> = tracks
                .iter()
                .enumerate()
                .filter(|(_, t)| {
                    t["duration"]
                        .as_f64()
                        .is_some_and(|d| d > pic + fps.map_or(0.04, |f| 1.0 / f))
                })
                .map(|(i, _)| i)
                .collect();
            if !over.is_empty() {
                warn(
                    &format!(
                        "track(s) [{}] are longer than the picture ({pic:.3} s); they are kept whole, not trimmed to it",
                        over.iter()
                            .map(|x| x.to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    "track_longer_than_picture",
                    vec![
                        ("tracks", json!(over)),
                        ("picture_seconds", json!(round_to(pic, 3))),
                    ],
                );
            }
        }
    }
    emit(
        output,
        vec![
            (
                "expect_streams".into(),
                json!({"video": i64::from(has_video), "audio": sources.len()}),
            ),
            ("tracks".into(), json!(tracks)),
            ("verification".into(), json!(steps)),
            ("video".into(), json!(has_video)),
            ("audio_stream".into(), json!(a.audio_stream())),
            ("dropped_non_av_streams".into(), json!(dropped)),
        ],
    );
}

pub fn main() {
    let opts = options();
    let mut p = parse_opts(TOOL, &opts, true, &[]);
    crate::args::one_of(TOOL, &opts, &p, &["stereo", "mono"], false);
    if let Some(n) = p.float("denoise_strength") {
        let floor = (20.0..=60.0)
            .contains(&n)
            .then(|| ["--denoise-floor".to_string(), g(-n)]);
        replaced(
            TOOL,
            &opts,
            "--denoise-strength",
            "a higher number took less away; --denoise-floor says the level under which sound is noise, in dB, -60..-20",
            floor.as_ref().map(|w| &w[..]),
        );
    }
    apply_common(TOOL, &opts, &mut p);
    let a = A {
        p: &p,
        opts: &opts,
        input: p.input.clone(),
    };
    let mixes =
        a.truthy("replace") || a.truthy("music") || a.truthy("effects") || a.truthy("track");
    let mut reads: Vec<(&str, bool, String)> = vec![];
    for d in ["on_silent", "silence_threshold"] {
        reads.push((
            d,
            mixes,
            "where a file is mixed in (--replace, --music, --effects)".into(),
        ));
    }
    for (group, switch) in [
        ("acompressor", "compress"),
        ("alimiter", "limit"),
        ("agate", "gate"),
    ] {
        let (_, flags) = DYNAMICS.iter().find(|(n, _)| *n == group).unwrap();
        let mut ds: Vec<&str> = flags.iter().map(|x| x.0).collect();
        if switch == "limit" {
            ds.push("limit_mode");
        }
        for d in ds {
            reads.push((d, a.b(switch), format!("with --{switch}")));
        }
    }
    for d in [
        "duck_threshold",
        "duck_attack",
        "duck_release",
        "duck_amount",
    ] {
        reads.push((d, a.b("duck"), "with --duck".into()));
    }
    for d in [
        "music_start",
        "music_volume",
        "music_fade_out",
        "music_loop",
    ] {
        reads.push((d, a.truthy("music"), "with --music FILE".into()));
    }
    for d in ["effects_start", "effects_volume"] {
        reads.push((d, a.truthy("effects"), "with --effects FILE".into()));
    }
    reads.push(("denoise_floor", a.b("denoise"), "with --denoise".into()));
    let env_given = a.truthy("gain_envelope") || a.truthy("gain_point");
    for d in ["gain_interpolation", "gain_envelope_target"] {
        reads.push((
            d,
            env_given,
            "with --gain-envelope FILE or --gain-point T=DB".into(),
        ));
    }
    let reads_ref: Vec<(&str, bool, &str)> =
        reads.iter().map(|(d, r, n)| (*d, *r, n.as_str())).collect();
    refuse_unread(&p, &opts, &reads_ref);

    let eq_given = a.truthy("eq");
    let eq_file = a.st("eq_file");
    if (eq_given && eq_file.is_some())
        || (a.f("eq_max_gain").is_some() && !(eq_given || eq_file.is_some()))
    {
        refuse(
            "input",
            "eq_flags",
            if eq_given && eq_file.is_some() {
                "--eq and --eq-file are two ways to give one EQ, use one"
            } else {
                "--eq-max-gain limits the bands of --eq or --eq-file, and neither was given"
            },
            Some("--eq BAND (repeatable) or --eq-file FILE; --eq-max-gain DB with either".into()),
            json!({}),
        );
    }
    let music = a.st("music");
    let effects = a.st("effects");
    let replace = a.st("replace");
    if a.b("duck") && music.is_none() {
        die(
            "--duck ducks the music bed under the main track, but no --music was given; add --music FILE",
        );
    }
    let target = a.s("gain_envelope_target").unwrap_or_else(|| "main".into());
    let target_bed = match target.as_str() {
        "music" => music.clone(),
        "effects" => effects.clone(),
        _ => None,
    };
    if env_given && (a.f("tempo").is_some() || (target != "main" && target_bed.is_none())) {
        refuse(
            "input",
            "gain_envelope_conflict",
            if a.f("tempo").is_some() {
                "--tempo moves the clock the envelope's t is on".to_string()
            } else {
                format!(
                    "--gain-envelope-target {target} rides the --{target} bed, and no --{target} was given"
                )
            },
            Some("drop --tempo (run ffmpeg-skill audio twice: --tempo first, then the envelope), or add the bed".into()),
            json!({"target": target, "tempo": a.f("tempo")}),
        );
    }
    let pan_flags: Vec<(&str, f64)> = [
        ("--pan", a.f("pan")),
        ("--music-pan", a.f("music_pan")),
        ("--effects-pan", a.f("effects_pan")),
    ]
    .into_iter()
    .filter_map(|(fl, v)| v.map(|v| (fl, v)))
    .collect();
    let pan_law = a.f("pan_law");
    if pan_law.is_some() && pan_flags.is_empty() {
        refuse(
            "input",
            "pan_conflict",
            "--pan-law was given but nothing is panned; add --pan P, --music-pan P or --effects-pan P",
            None,
            json!({"flags": ["--pan-law"]}),
        );
    }
    let mut checks = pan_flags.clone();
    if let Some(l) = pan_law
        && !PAN_LAWS.contains(&l)
    {
        checks.push(("--pan-law", l));
    }
    for (fl, v) in checks {
        if fl == "--pan-law" || !(-1.0..=1.0).contains(&v) {
            refuse(
                "input",
                "pan_range",
                format!(
                    "{fl} {} is outside {}",
                    g(v),
                    if fl == "--pan-law" {
                        "the laws -3, -4.5, -6 and 0"
                    } else {
                        "-1..1"
                    }
                ),
                Some("-1 is full left, 0 the centre, +1 full right".into()),
                json!({"flag": fl, "value": v}),
            );
        }
    }
    for (fl, off) in [
        ("--music-pan", a.f("music_pan").is_some() && music.is_none()),
        (
            "--effects-pan",
            a.f("effects_pan").is_some() && effects.is_none(),
        ),
        ("--mono", !pan_flags.is_empty() && a.b("mono")),
        ("--stereo", a.f("pan").is_some() && a.b("stereo")),
    ] {
        if off {
            refuse(
                "input",
                "pan_conflict",
                format!(
                    "{fl} {}",
                    if fl.ends_with("-pan") {
                        "has no bed to pan; add the bed file"
                    } else {
                        "and a pan contradict each other: a pan writes stereo, and --stereo / --mono is the layout"
                    }
                ),
                None,
                json!({"flags": [fl]}),
            );
        }
    }
    let labels = a.truthy("track") || a.truthy("track_name") || a.truthy("track_lang");
    let output = a
        .st("output")
        .unwrap_or_else(|| default_output(&a.input, "audio"));
    if labels {
        check_track_flags(&a, &output);
    }
    let mut problems = preflight_beds(&a);
    let meta = probe(&a.input, Role::Input);
    let audio_out = is_audio_output(&output);
    let music_start = a.f0("music_start");
    let effects_start = a.f0("effects_start");
    if problems.is_empty()
        && let Some(r) = &replace
        && truthy(&meta["video"])
        && !audio_out
        && (music_start != 0.0 || effects_start != 0.0)
    {
        let replacement = probe_stream(r, Role::Inspect, 0);
        let fmt = replacement["format"].as_str().unwrap_or("");
        if truthy(&replacement["video"])
            && (fmt == "mpegts" || fmt == "mpeg")
            && stream_starts(&replacement).1 > 0.0
        {
            die(
                "a placed bed cannot use this MPEG-TS/PS replacement's rebased sound clock; extract the replacement sound to a WAV or FLAC first, then pass that file to --replace",
            );
        }
    }
    let threshold = a.f0("silence_threshold");
    let on_silent = a.s("on_silent").unwrap_or_else(|| "warn".into());
    let mut silent = find_silent_tracks(&a, &problems, threshold);
    if on_silent == "fail" {
        for t in &silent {
            problems.push(json!({"flag": t["flag"], "path": t["path"],
                "reason": format!("silent (peak {} dBFS)", g(t["peak_db"].as_f64().unwrap_or(0.0)))}));
        }
        silent.clear();
    }
    if !problems.is_empty() {
        die_with(
            "input",
            format!(
                "{} of the extra audio files cannot be mixed: {}",
                problems.len(),
                problems
                    .iter()
                    .map(|p| format!(
                        "{} {}: {}",
                        p["flag"].as_str().unwrap_or(""),
                        p["path"].as_str().unwrap_or(""),
                        p["reason"].as_str().unwrap_or("")
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
            DieOpts {
                hint: Some(format!(
                    "each --music / --effects / --replace file must be a readable file with an audio stream{}",
                    if on_silent == "fail" {
                        format!(
                            " and a peak above {} dBFS (--on-silent warn mixes a silent one anyway)",
                            g(threshold)
                        )
                    } else {
                        String::new()
                    }
                )),
                extra: vec![("problems".into(), json!(problems))],
                ..Default::default()
            },
        );
    }
    let mut notes: Vec<String> = vec![];
    if !silent.is_empty() {
        notes.push(format!(
            "silent track(s) mixed anyway: {} (at or below --silence-threshold {}); pass --on-silent fail to refuse instead",
            silent
                .iter()
                .map(|t| format!(
                    "{} {} peaks at {} dBFS",
                    t["flag"].as_str().unwrap_or(""),
                    t["path"].as_str().unwrap_or(""),
                    g(t["peak_db"].as_f64().unwrap_or(0.0))
                ))
                .collect::<Vec<_>>()
                .join("; "),
            g(threshold)
        ));
        warn(
            notes.last().unwrap(),
            "silent_track_mixed",
            vec![(
                "tracks",
                json!(silent.iter().map(|t| t["path"].clone()).collect::<Vec<_>>()),
            )],
        );
    }
    let dur = meta["duration"].as_f64().unwrap_or(0.0);
    let has_video = truthy(&meta["video"]);
    if !truthy(&meta["audio"]) && replace.is_none() && !labels {
        die("input has no audio stream (use --replace to add one)");
    }
    if a.b("mute") {
        if !has_video || audio_out {
            die("--mute leaves nothing to write: it needs a picture and a video output");
        }
        let mut cmd = ffmpeg_base();
        cmd.extend(
            [
                "-i", &a.input, "-map", "0:V", "-map", "0:s?", "-c", "copy", &output,
            ]
            .map(String::from),
        );
        run_ffmpeg(cmd, true);
        emit(
            &output,
            vec![("expect_streams".into(), json!({"video": 1, "audio": 0}))],
        );
        return;
    }
    let bitrate = a.s("bitrate");
    let suffix = path_suffix(&output).to_lowercase();
    if bitrate.is_some() && LOSSLESS_AUDIO_EXT.contains(&suffix.as_str()) {
        die(format!(
            "--bitrate has no effect on a lossless {suffix} output; drop it, or write a lossy one (.m4a, .mp3, ...)"
        ));
    }
    let streams = meta["audio_streams"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let dry = st().dry_run;
    let n_stream = a.audio_stream();
    if !streams.is_empty() && !(n_stream >= 0 && (n_stream as usize) < streams.len()) && !dry {
        die(format!(
            "--audio-stream {n_stream}: input has {} audio stream(s), 0..{}",
            streams.len(),
            streams.len() - 1
        ));
    }
    if n_stream != 0 && streams.is_empty() && !dry {
        die("--audio-stream needs an input with audio streams");
    }
    if let Some(ef) = &eq_file {
        refuse_output_is_input(
            &output,
            std::slice::from_ref(ef),
            "the EQ file would be replaced by the audio",
        );
    }
    if labels {
        write_tracks(&a, &meta, &output);
        return;
    }
    let mut in_channels = main_track_channels(&a, &meta);
    let keep_video = has_video && !audio_out;
    let tempo = a.f("tempo");
    if tempo.is_some() && keep_video && replace.is_none() {
        die(
            "--tempo changes the length of the input's own sound, and its picture is stream-copied, so the two would drift apart; write an audio output (-o NAME.wav), or retime both with ffmpeg-skill fit --method speed",
        );
    }
    let length_samples = a.i("length_samples");
    if let Some(n) = length_samples {
        if n < 1 {
            die(format!(
                "--length-samples must be a positive number of samples, got {n}"
            ));
        }
        if keep_video {
            die(
                "--length-samples needs an audio output: beside a stream-copied picture the sound is conformed to the picture's length; write -o NAME.wav (or .flac, .m4a, ...)",
            );
        }
    }
    let sample_rate = a.i("sample_rate");
    sample_rate.into_iter().for_each(sample_rate_in_range);
    let channel = a.i("channel");
    let downmix = a.b("downmix");
    if let Some(c) = channel {
        if downmix {
            die(
                "--channel and --downmix contradict each other: --channel keeps one channel, --downmix folds them all to stereo",
            );
        }
        if in_channels != 0 && c >= in_channels as i128 {
            die_with(
                "input",
                format!(
                    "--channel {c}: the track has {in_channels} channel(s), 0..{}",
                    in_channels - 1
                ),
                DieOpts {
                    extra: vec![("channels".into(), json!(in_channels))],
                    ..Default::default()
                },
            );
        }
        in_channels = 1;
    }
    let widen = a.f("stereo_widen");
    if widen.is_some() {
        if a.b("mono") {
            die(
                "--stereo-widen and --mono contradict each other: there is no stereo image in a 1-channel output",
            );
        }
        if in_channels == 1 {
            die(
                "--stereo-widen needs a real stereo source: mono has no stereo image to widen; keep it mono or use --stereo to duplicate it, but widening needs a real stereo source",
            );
        }
        if in_channels > 2 && !downmix {
            die(format!(
                "--stereo-widen needs a stereo track; this input has {in_channels} channels. Add --downmix to fold it to stereo first (the widening then happens after the downmix), or leave the channels alone."
            ));
        }
    }
    let mut envelope = if env_given && target == "main" {
        Some(load_gain_envelope(&a, dur))
    } else {
        None
    };
    let mut ride: Vec<String> = envelope.iter().map(gain_envelope_filter).collect();
    let mut inputs: Vec<String> = vec!["-i".into(), a.input.clone()];
    let mut main_src = format!("0:a:{n_stream}");
    let mut idx = 1;
    if let Some(r) = &replace {
        inputs.extend(["-i".into(), r.clone()]);
        main_src = format!("{idx}:a:0");
        idx += 1;
    }
    let mut clocked: Vec<String> = vec![];
    let mut clock = |path: &str, pad: bool| -> Vec<String> {
        let bed = if keep_video {
            json!({})
        } else {
            probe_soft(path)
        };
        if truthy(&bed["start_time"]) {
            let c = sound_clock(&bed, 0.0, pad);
            clocked.push(c.clone());
            vec![c]
        } else {
            vec![]
        }
    };
    let mut fx: Vec<String> = clock(replace.as_deref().unwrap_or(&a.input), true);
    // amix lays a bed at the first moment of what it is mixed into: a bed that begins at 0 needs a sound that does
    let from_zero = tempo.is_none()
        && (music.is_some() && music_start == 0.0 || effects.is_some() && effects_start == 0.0);
    if (!keep_video || from_zero) && main_track_lead(&a, &meta) != 0.0 {
        fx.push(PAD_SOUND_FROM_ZERO.into());
    }
    if let Some(c) = channel {
        fx.push(format!("pan=mono|c0=c{c}"));
    }
    if downmix {
        fx.push(DOWNMIX_PAN.into());
    }
    let limit_after_mix = music.is_some() || effects.is_some();
    let mut post_limit: Vec<String> = vec![];
    let voice = a.s("voice");
    let denoise = a.b("denoise");
    let floor = a.f0("denoise_floor");
    if let Some(v) = &voice {
        let mut chain = voice_chain(v, denoise.then_some(floor));
        let tail = format!(",{VOICE_LIMITER}");
        if limit_after_mix && chain.ends_with(&tail) {
            chain.truncate(chain.len() - tail.len());
            post_limit.push(VOICE_LIMITER.into());
        }
        fx.push(chain);
    } else if denoise {
        fx.push(denoise_filter(floor));
    }
    let mut eq_bands: Vec<Map<String, Value>> = vec![];
    let mut eq_curve: Option<Value> = None;
    if (eq_given || eq_file.is_some()) && !eq_file.as_deref().is_some_and(dry_run_input_pending) {
        let track_rate = main_track_rate(&a, &meta);
        let sr = sample_rate.filter(|x| *x != 0).map(|x| x as f64);
        let rate = if track_rate != 0 {
            (track_rate as f64).min(sr.unwrap_or(track_rate as f64))
        } else {
            sr.unwrap_or(48000.0)
        };
        let (b, c) = eq::build(&a.list("eq"), eq_file.as_deref(), a.f("eq_max_gain"), rate);
        eq_bands = b;
        eq_curve = c;
        let chain = eq::chain(&eq_bands);
        if !eq_bands.is_empty() {
            fx.push(chain);
        }
    }
    let gain = a.f0("gain");
    if gain != 0.0 {
        fx.push(format!("volume={}dB", g(gain)));
    }
    if target == "main" {
        fx.extend(ride.iter().cloned());
    }
    if a.b("gate") {
        fx.push(dynamics_filter("agate", &a));
    }
    if a.b("compress") {
        fx.push(dynamics_filter("acompressor", &a));
    }
    let limit = a.b("limit");
    let limit_mode = a.s("limit_mode");
    let mut limiter = String::new();
    if limit {
        limiter = dynamics_filter("alimiter", &a);
        if limit_mode.as_deref() == Some("true-peak") {
            let r = main_track_rate(&a, &meta);
            limiter = true_peak_limiter(&limiter, if r != 0 { r } else { 48000 });
        }
        if limit_after_mix {
            post_limit.push(limiter.clone());
        } else {
            fx.push(limiter.clone());
        }
    }
    let mono = a.b("mono");
    let stereo = a.b("stereo");
    if mono {
        let in_ch = if downmix {
            2
        } else if in_channels != 0 {
            in_channels
        } else {
            2
        };
        if in_ch == 2 {
            fx.push("pan=mono|c0=0.5*c0+0.5*c1".into());
        } else if in_ch > 2 {
            fx.push("aformat=channel_layouts=mono".into());
        }
    } else if stereo {
        fx.push("aformat=channel_layouts=stereo".into());
    }
    if let Some(w) = widen {
        fx.push(format!("extrastereo=m={}", g(1.0 + 2.0 * w)));
    }
    let mut pans = Map::new();
    let pan_law_v = pan_law;
    fx.extend(pan_source(
        &mut pans,
        "--pan",
        a.f("pan"),
        pan_law_v,
        if downmix { 2 } else { in_channels },
    ));
    let tempo_steps: Vec<f64> = match tempo {
        Some(t) if t != 1.0 => atempo_steps(t),
        _ => vec![],
    };
    if !tempo_steps.is_empty() {
        let stages: Vec<String> = tempo_steps.iter().map(|x| fmt_g(*x, 10)).collect();
        fx.push(atempo_chain_with_lead(&stages, main_track_rate(&a, &meta)));
    }
    let main_dur = if dur != 0.0 && !tempo_steps.is_empty() && !(keep_video || replace.is_some()) {
        dur / tempo.unwrap()
    } else {
        dur
    };
    let mix_rate = main_track_rate(&a, &meta);
    let rate: i64 = match sample_rate {
        Some(sr) if sr != 0 => sr as i64,
        _ => mix_rate,
    };
    let end_dur = match length_samples {
        Some(n) if rate != 0 => n as f64 / rate as f64,
        _ => main_dur,
    };
    let (mut sound_end, mut sound_lead) = if music_start != 0.0 || effects_start != 0.0 {
        main_track_timing(&a, &meta)
    } else {
        (None, 0.0)
    };
    if let Some(se) = sound_end
        && !tempo_steps.is_empty()
    {
        let t = tempo.unwrap();
        sound_end = Some(if keep_video {
            sound_lead + (se - sound_lead) / t
        } else {
            se / t
        });
    }
    if !keep_video || from_zero {
        sound_lead = 0.0;
    }
    let bounds: Vec<f64> = [sound_end, Some(end_dur), Some(main_dur)]
        .into_iter()
        .flatten()
        .filter(|t| *t != 0.0)
        .collect();
    let start_bound = bounds.iter().copied().reduce(f64::min);
    for (fl, start) in [
        ("--music-start", music_start),
        ("--effects-start", effects_start),
    ] {
        if start != 0.0 && start < sound_lead {
            die_with(
                "input",
                format!(
                    "{fl} {} is before the main sound begins at {} seconds",
                    g(start),
                    fmt_g(sound_lead, 6)
                ),
                DieOpts {
                    extra: vec![
                        ("start".into(), json!(start)),
                        ("main_track_start".into(), json!(sound_lead)),
                    ],
                    ..Default::default()
                },
            );
        }
        if start != 0.0
            && let Some(sb) = start_bound
        {
            let past = if mix_rate != 0 {
                round_int(start * mix_rate as f64) >= round_int(sb * mix_rate as f64)
            } else {
                start >= sb
            };
            if past {
                die_with(
                    "input",
                    format!(
                        "{fl} {} must be before the bed is cut at {} seconds",
                        g(start),
                        fmt_g(sb, 6)
                    ),
                    DieOpts {
                        extra: vec![
                            ("start".into(), json!(start)),
                            ("main_track_end".into(), json!(sb)),
                        ],
                        ..Default::default()
                    },
                );
            }
        }
    }
    if env_given && target != "main" {
        let bed = target_bed.clone().unwrap();
        let start = if target == "music" {
            music_start
        } else {
            effects_start
        };
        let envelope_dur = if start == 0.0 {
            dur
        } else if dry_run_input_pending(&bed) {
            0.0
        } else {
            let mut limits: Vec<f64> = start_bound
                .map(|sb| vec![(sb - start).max(0.0)])
                .unwrap_or_default();
            if target != "music" || !a.b("music_loop") {
                let tm = probe_stream(&bed, Role::Inspect, 0);
                if let Some(l) = own_length(&tm["audio"]) {
                    limits.push(l);
                }
            }
            limits.into_iter().reduce(f64::min).unwrap_or(0.0)
        };
        let env = load_gain_envelope(&a, envelope_dur);
        ride = vec![gain_envelope_filter(&env)];
        envelope = Some(env);
    }
    if let Some(n) = length_samples
        && rate != 0
        && rate != OPUS_DECODED_RATE
        && audio_codec_for(&output, bitrate.as_deref()).contains(&"libopus".to_string())
    {
        die_with(
            "input",
            format!(
                "--length-samples counts at {rate} Hz, and an Opus output decodes at {OPUS_DECODED_RATE} Hz: the file would not hold {n} samples"
            ),
            DieOpts {
                hint: Some("add --sample-rate 48000 and give the length in 48 kHz samples, or write .wav/.flac".into()),
                ..Default::default()
            },
        );
    }
    let mut graph: Vec<String> = vec![format!(
        "[{main_src}]{}[main]",
        if fx.is_empty() {
            "anull".to_string()
        } else {
            fx.join(",")
        }
    )];
    let mut last = "main".to_string();
    let bed_delay = |start: f64| -> Vec<String> {
        let delay = start - sound_lead;
        if mix_rate != 0 {
            vec![
                format!("aresample={mix_rate}:{KEEP_TOP_BAND}"),
                format!("adelay={}S:all=1", round_int(delay * mix_rate as f64)),
                "asetpts=N/SR/TB".into(),
            ]
        } else {
            vec![
                format!("adelay={}:all=1", round_int(delay * 1000.0)),
                "asetpts=N/SR/TB".into(),
            ]
        }
    };
    let music_fade_out = a.f0("music_fade_out");
    let music_loop = a.b("music_loop");
    if let Some(mpath) = &music {
        if music_loop {
            inputs.extend(["-stream_loop", "-1", "-i", mpath].map(String::from));
        } else {
            inputs.extend(["-i".into(), mpath.clone()]);
        }
        let m = format!("{idx}:a:0");
        idx += 1;
        let mut mfx = clock(mpath, false);
        if music_start != 0.0 {
            mfx.push("asetpts=PTS-STARTPTS".into());
        }
        mfx.extend(pan_source(
            &mut pans,
            "--music-pan",
            a.f("music_pan"),
            pan_law_v,
            bed_channels(mpath),
        ));
        mfx.push(format!("volume={}dB", g(a.f0("music_volume"))));
        if target == "music" {
            mfx.extend(ride.iter().cloned());
        }
        if music_start != 0.0 {
            mfx.extend(bed_delay(music_start));
        }
        mfx.push(if main_dur != 0.0 {
            format!("atrim=0:{main_dur:.6}")
        } else {
            "anull".into()
        });
        let mut ends: Vec<f64> = [
            Some(end_dur),
            Some(main_dur),
            if music_start != 0.0 { sound_end } else { None },
        ]
        .into_iter()
        .flatten()
        .filter(|t| *t != 0.0)
        .map(|t| {
            if music_start != 0.0 {
                t - sound_lead
            } else {
                t
            }
        })
        .collect();
        if music_fade_out != 0.0 && !music_loop && !dry_run_input_pending(mpath) {
            let bed_meta = probe(mpath, Role::Input);
            let bed_stop = own_end(&bed_meta["audio"]);
            if let Some(bs) = bed_stop
                && bs - file_origin(&bed_meta) > 0.0
            {
                ends.push(if music_start != 0.0 {
                    music_start - sound_lead + own_length(&bed_meta["audio"]).unwrap_or(0.0)
                } else {
                    bs - file_origin(&bed_meta)
                });
            }
        }
        let bed_end = ends.iter().copied().reduce(f64::min);
        if music_fade_out != 0.0
            && let Some(be) = bed_end.filter(|x| *x != 0.0)
        {
            let m_fade = music_fade_out.min(
                be - if music_start != 0.0 {
                    music_start - sound_lead
                } else {
                    0.0
                },
            );
            mfx.push(if music_start != 0.0 {
                format!("afade=t=out:st={:.6}:d={m_fade:.6}", be - m_fade)
            } else {
                format!("afade=t=out:st={:.3}:d={}", be - m_fade, g(m_fade))
            });
        }
        graph.push(format!("[{m}]{}[music]", mfx.join(",")));
        if a.b("duck") {
            graph.push(speech_duck_split().into());
            graph.extend(duck_graph(
                a.f0("duck_threshold"),
                a.f0("duck_amount"),
                a.f0("duck_attack"),
                a.f0("duck_release"),
            ));
            graph.push(
                "[mainA][ducked]amix=inputs=2:duration=first:dropout_transition=2:normalize=0[mix]"
                    .into(),
            );
        } else {
            graph.push(
                "[main][music]amix=inputs=2:duration=first:dropout_transition=2:normalize=0[mix]"
                    .into(),
            );
        }
        last = "mix".into();
    }
    if let Some(epath) = &effects {
        inputs.extend(["-i".into(), epath.clone()]);
        let e = format!("{idx}:a:0");
        let mut efx = clock(epath, false);
        if effects_start != 0.0 {
            efx.push("asetpts=PTS-STARTPTS".into());
        }
        efx.extend(pan_source(
            &mut pans,
            "--effects-pan",
            a.f("effects_pan"),
            pan_law_v,
            bed_channels(epath),
        ));
        efx.push(format!("volume={}dB", g(a.f0("effects_volume"))));
        if target == "effects" {
            efx.extend(ride.iter().cloned());
        }
        if effects_start != 0.0 {
            efx.extend(bed_delay(effects_start));
        }
        efx.push(if main_dur != 0.0 {
            format!("atrim=0:{main_dur:.6}")
        } else {
            "anull".into()
        });
        graph.push(format!("[{e}]{}[effects]", efx.join(",")));
        graph.push(format!(
            "[{last}][effects]amix=inputs=2:duration=first:dropout_transition=2:normalize=0[mixfx]"
        ));
        last = "mixfx".into();
    }
    let mut post: Vec<String> = post_limit.clone();
    let fade_in = a.f0("fade_in");
    let fade_out = a.f0("fade_out");
    if fade_in != 0.0 {
        post.push(format!("afade=t=in:st=0:d={}", g(fade_in)));
    }
    if fade_out != 0.0 && end_dur != 0.0 {
        let fo = fade_out.min(end_dur);
        post.push(format!("afade=t=out:st={:.3}:d={}", end_dur - fo, g(fo)));
    }
    if let Some(sr) = sample_rate.filter(|x| *x != 0) {
        post.push(format!("aresample={sr}:{KEEP_TOP_BAND}"));
    }
    if let Some(n) = length_samples {
        post.push(conform_filter(n as i64, rate));
    } else if main_dur != 0.0 && (replace.is_some() || music.is_some() || keep_video) {
        if rate != 0 {
            post.push(conform_to_length(main_dur, rate));
        } else {
            post.push(format!("apad,atrim=0:{main_dur:.6}"));
        }
    }
    if !post.is_empty() {
        graph.push(format!("[{last}]{}[out]", post.join(",")));
        last = "out".into();
    }
    let mut cmd = ffmpeg_base();
    if !clocked.is_empty() {
        cmd.push("-copyts".into());
    }
    cmd.extend(inputs);
    cmd.extend(["-filter_complex".into(), graph.join(";")]);
    if keep_video {
        cmd.extend(["-map".into(), "0:v:0".into()]);
    }
    cmd.extend(["-map".into(), format!("[{last}]")]);
    if keep_video {
        cmd.extend(["-c:v".into(), "copy".into()]);
        if [".mp4", ".mov", ".m4v"].contains(&suffix.as_str()) {
            cmd.extend(["-movflags".into(), "+faststart".into()]);
        }
    } else if has_video {
        cmd.push("-vn".into());
    }
    cmd.extend(audio_codec_for(&output, bitrate.as_deref()));
    if !keep_video {
        cmd.push("-shortest".into());
    }
    let side_streams = has_video && (crate::probe::other_streams(&meta));
    let write = |cmd: &Vec<String>| -> bool {
        if keep_video {
            return run_keeping_subtitles(cmd.clone(), &output);
        }
        let mut c = cmd.clone();
        c.push(output.clone());
        run_ffmpeg(c, true);
        side_streams
    };
    let mut dropped_streams = write(&cmd);
    let r = probe(&output, Role::Output);
    let au = r["audio"].clone();
    if !au.is_object() {
        crate::probe::output_failed(&output, "it holds no sound");
    }
    if truthy(&r["video"]) && audio_out && !dry {
        die(format!("{output} unexpectedly contains a video stream"));
    }
    info(&format!(
        "wrote {output} ({}, audio {} {}ch {}Hz{})",
        fmt_secs(r["duration"].as_f64()),
        py_str(&au["codec"]),
        py_str(&au["channels"]),
        py_str(&au["sample_rate"]),
        if has_video && !audio_out {
            ", video stream-copied"
        } else if has_video {
            ", video dropped"
        } else {
            ""
        }
    ));
    let mut audio_block = Map::new();
    audio_block.insert("voice".into(), json!(voice));
    audio_block.insert("stereo_widen".into(), json!(widen));
    audio_block.insert("effects".into(), json!(effects.is_some()));
    audio_block.insert(
        "effects_volume".into(),
        if effects.is_some() {
            json!(a.f0("effects_volume"))
        } else {
            Value::Null
        },
    );
    audio_block.insert(
        "effects_start".into(),
        if effects.is_some() {
            json!(effects_start)
        } else {
            Value::Null
        },
    );
    if music.is_some() {
        audio_block.insert("music_volume".into(), json!(a.f0("music_volume")));
        audio_block.insert("music_start".into(), json!(music_start));
        let dt = a.f0("duck_threshold");
        audio_block.insert(
            "duck".into(),
            if a.b("duck") {
                json!({"amount_db": a.f0("duck_amount"), "threshold_db": round_to(dt, 4),
                    "threshold_linear": fmt_g(db_to_linear(dt), 6).parse::<f64>().unwrap_or(0.0),
                    "ratio": DUCK_GATE_RATIO, "attack_ms": a.f0("duck_attack"),
                    "release_ms": a.f0("duck_release")})
            } else {
                Value::Null
            },
        );
    }
    let mut verification: Vec<Value> = vec![];
    if let Some(n) = length_samples
        && !dry
    {
        verification.push(length_step(&output, au["codec"].as_str().unwrap_or(""), n));
    }
    if let Some(sr) = sample_rate
        && !dry
    {
        verification.push(property_step("sample_rate", sr, &au["sample_rate"]));
    }
    if channel.is_some() && !dry {
        verification.push(property_step(
            "channels",
            if stereo || a.f("pan").is_some() { 2 } else { 1 },
            &au["channels"],
        ));
    }
    let true_peak = limit && limit_mode.as_deref() == Some("true-peak");
    let ceiling = a.f("limit_ceiling").unwrap_or(0.0);
    if true_peak && !dry {
        let mut step = true_peak_step(&output, ceiling);
        let at = cmd.iter().position(|c| c.contains(&limiter)).unwrap();
        for passes in 2..=TRUE_PEAK_PASSES {
            if step["ok"] == true || step["measured"].is_null() {
                break;
            }
            let measured = step["measured"].as_f64().unwrap();
            let (lowered, inner) = lowered(&limiter, measured - ceiling + 0.05);
            cmd[at] = cmd[at].replace(&limiter, &lowered);
            limiter = lowered;
            info(&format!(
                "true peak {} dBTP over the {} ceiling: pass {passes} with the 4x limit at {:.2} dB",
                g(measured),
                g(ceiling),
                20.0 * inner.log10()
            ));
            dropped_streams = write(&cmd);
            step = true_peak_step(&output, ceiling);
        }
        verification.push(step.clone());
        if step["ok"] != true && !step["measured"].is_null() {
            die_with(
                "verification",
                format!(
                    "true peak is still {} dBTP after {TRUE_PEAK_PASSES} passes (--limit-ceiling {}); the way back from the 4x limiter overshoots more than its limit can absorb",
                    g(step["measured"].as_f64().unwrap_or(0.0)),
                    g(ceiling)
                ),
                DieOpts {
                    hint: Some(
                        "lower --limit-ceiling by the overshoot, or drive the limiter less".into(),
                    ),
                    extra: vec![
                        ("output".into(), json!(output)),
                        ("verification".into(), json!(verification)),
                    ],
                    ..Default::default()
                },
            );
        }
    }
    let measured = envelope.is_some()
        && target == "main"
        && channel.is_none()
        && a.f("pan").is_none()
        && !GAIN_LEVEL_FLAGS.iter().any(|n| a.truthy(n));
    if measured
        && !dry
        && let Some(env) = &envelope
    {
        verification.push(gain_envelope_step(
            &a.input, n_stream, &output, env, dur, gain,
        ));
    }
    if !eq_bands.is_empty() && eq::boosts(&eq_bands) && !dry {
        verification.push(eq::peak_step(&output));
    }
    audio_block.insert("channel".into(), channel.map_or(Value::Null, |c| json!(c)));
    audio_block.insert(
        "sample_rate".into(),
        sample_rate.map_or(Value::Null, |c| json!(c)),
    );
    let timing = json!({"tempo": tempo, "atempo": tempo_steps,
        "length_samples": length_samples.map(|x| x as i64),
        "sample_rate": if rate != 0 { json!(rate) } else { Value::Null }});
    let mut extra: Vec<(String, Value)> = vec![
        ("audio".into(), Value::Object(audio_block)),
        ("timing".into(), timing),
    ];
    if !verification.is_empty() {
        extra.push(("verification".into(), json!(verification)));
    }
    extra.push(("video".into(), json!(has_video && !audio_out)));
    extra.push(("audio_stream".into(), json!(n_stream)));
    if !pans.is_empty() {
        extra.push(("pan".into(), Value::Object(pans)));
    }
    if true_peak {
        extra.push((
            "limiter".into(),
            json!({"mode": "true-peak", "ceiling_dbtp": ceiling, "oversample": TRUE_PEAK_OVERSAMPLE}),
        ));
    }
    if let Some(env) = &envelope {
        extra.push((
            "gain_envelope".into(),
            json!({"points": env.points.len(), "interpolation": env.interpolation, "target": target,
                "first_t": env.points[0].0, "last_t": env.points.last().unwrap().0,
                "measured": measured && !dry}),
        ));
    }
    if eq_given || eq_file.is_some() {
        extra.push(("eq".into(), json!(eq_bands)));
    }
    if let Some(c) = eq_curve {
        extra.push(("eq_curve".into(), c));
    }
    let dynamics: Vec<&str> = [
        ("agate", a.b("gate")),
        ("acompressor", a.b("compress")),
        ("alimiter", limit),
    ]
    .into_iter()
    .filter(|(_, on)| *on)
    .map(|(n, _)| n)
    .collect();
    extra.push(("dynamics".into(), json!(dynamics)));
    extra.push(("dropped_non_av_streams".into(), json!(dropped_streams)));
    if !silent.is_empty() {
        extra.push(("silent".into(), json!(silent)));
        extra.push(("notes".into(), json!(notes)));
    }
    emit(&output, extra);
}
