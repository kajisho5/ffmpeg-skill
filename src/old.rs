//! What 4.x took and 5.0 does not. An option whose value says too little about what it means is refused
//! with the whole call written as it is given now (`args::replaced`); an option that changes nothing is
//! taken without a word, so that a call written for 4.x runs. `--help` names neither.

/// (tool, option): changes nothing, or what another option does.
#[rustfmt::skip]
const SILENT: &[(&str, &str)] = &[
    ("cut", "--edit-list"),          // what a copy that starts between keyframes does by itself
    ("cut", "--keep-hevc"),          // the default; --no-keep-hevc is the one that changes something
    ("export", "--allow-long"),      // nothing is cut to a platform's length any more
    ("export", "--normalize"),       // the default; --no-normalize is the one that changes something
    ("freeze", "--mode"),            // `extend` is what leaving --at out does
    ("caption", "--wrap"),           // the line breaks of 1.15
    ("graphics", "--wrap"),
    // no picture is encoded, so there is nothing to do quicker and rougher
    ("audio", "--fast"),
    ("check", "--fast"),
    ("cropdetect", "--fast"),
    ("look", "--fast"),
    ("loudness", "--fast"),
    ("metadata", "--fast"),
    ("probe", "--fast"),
    ("proxy", "--fast"),
    ("report", "--fast"),
    ("scenes", "--fast"),
    ("sync", "--fast"),
];

/// (tool, option): refused, with the call as it is given now.
#[rustfmt::skip]
const REPLACED: &[(&str, &str)] = &[
    ("audio", "--denoise-strength"), // a higher number removed less: --denoise-floor
    ("redact", "--rect"),            // X:Y:W:H here, W:H:X:Y in crop and fit: --x --y --width --height
];

/// Whether `--help`, and the answer to a mistyped option, leave this one out.
pub fn hidden(tool: &str, option: &str) -> bool {
    [SILENT, REPLACED]
        .iter()
        .any(|list| list.contains(&(tool, option)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_one_of_them_was_an_option_of_that_tool() {
        for (tool, option) in SILENT.iter().chain(REPLACED) {
            assert!(
                crate::helps::help(tool, option).is_some(),
                "{tool} never had {option}"
            );
        }
    }
}
