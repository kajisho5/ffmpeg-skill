//! The tools, one module each, and their names. One program holds them all: `ffmpeg-skill TOOL ...`,
//! or the program under a tool's own name (a link to it).

use crate::args::Opt;

pub mod audio;
pub mod background;
pub mod batch;
pub mod broll;
pub mod caption;
pub mod check;
pub mod color;
pub mod crop;
pub mod cropdetect;
pub mod cut;
pub mod deinterlace;
pub mod denoise;
pub mod export;
pub mod fit;
pub mod freeze;
pub mod graphics;
pub mod grid;
pub mod insert;
pub mod join;
pub mod look;
#[path = "loop.rs"]
pub mod loop_;
pub mod loudness;
pub mod metadata;
pub mod multicam;
pub mod overlay;
pub mod pad;
pub mod probe;
pub mod proxy;
pub mod redact;
pub mod render;
pub mod report;
pub mod reverse;
pub mod scenes;
pub mod sequence;
pub mod silence;
pub mod speedramp;
pub mod sphere;
pub mod stabilize;
pub mod straighten;
pub mod sync;
pub mod verify;
pub mod waveform;

macro_rules! tools {
    ($($name:literal $module:ident,)*) => {
        /// Every tool and where it starts.
        pub const TOOLS: &[(&str, fn())] = &[$(($name, $module::main)),*];

        /// What a tool takes, in the order its help says it.
        pub fn options(tool: &str) -> Vec<Opt> {
            match tool {
                $($name => $module::options(),)*
                _ => vec![],
            }
        }
    };
}

tools! {
    "audio" audio,
    "background" background,
    "batch" batch,
    "broll" broll,
    "caption" caption,
    "check" check,
    "color" color,
    "crop" crop,
    "cropdetect" cropdetect,
    "cut" cut,
    "deinterlace" deinterlace,
    "denoise" denoise,
    "export" export,
    "fit" fit,
    "freeze" freeze,
    "graphics" graphics,
    "grid" grid,
    "insert" insert,
    "join" join,
    "look" look,
    "loop" loop_,
    "loudness" loudness,
    "metadata" metadata,
    "multicam" multicam,
    "overlay" overlay,
    "pad" pad,
    "probe" probe,
    "proxy" proxy,
    "redact" redact,
    "render" render,
    "report" report,
    "reverse" reverse,
    "scenes" scenes,
    "sequence" sequence,
    "silence" silence,
    "speedramp" speedramp,
    "sphere" sphere,
    "stabilize" stabilize,
    "straighten" straighten,
    "sync" sync,
    "verify" verify,
    "waveform" waveform,
}

/// The word this program puts before a tool's name when it starts one itself: read whatever name
/// the program has, so a link named after another tool changes nothing.
pub const BY_NAME: &str = "--tool";

pub fn find(name: &str) -> Option<fn()> {
    TOOLS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, start)| *start)
}
