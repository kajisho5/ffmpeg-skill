//! Where an "um" is taken out of real talk, the words beside it keep their sound.
//!
//! `hesitating.s16`: eight seconds (12:12 to 12:20, speaker D) of meeting ES2006c of the AMI Meeting Corpus,
//! <https://groups.inf.ed.ac.uk/ami/corpus/>, CC BY 4.0, as 16 kHz one-channel samples of 16 bits. The times of
//! the words are those of its transcript.

use senses::murmur::hesitating;

const UMS: [(f64, f64); 3] = [(0.51, 0.86), (3.48, 3.92), (5.28, 5.98)];
const WORDS: [(&str, f64, f64); 17] = [
    ("hard", 0.86, 1.11),
    ("to", 1.11, 1.20),
    ("find", 1.20, 1.51),
    ("the", 1.51, 1.59),
    ("ones", 1.59, 1.94),
    ("you", 1.94, 2.22),
    ("you", 2.22, 2.38),
    ("really", 2.38, 3.48),
    ("want", 3.92, 4.13),
    ("to", 4.13, 4.26),
    ("use", 4.26, 4.74),
    ("and", 4.74, 5.28),
    ("and", 5.98, 6.09),
    ("it's", 6.09, 6.26),
    ("just", 6.26, 6.46),
    ("confusing", 6.46, 7.01),
    ("it", 7.01, 7.11),
];
/// What whisper made of it: its ums begin in the word before and end in the word after.
const HEARD_UMS: [(f64, f64); 3] = [(0.54, 0.86), (3.41, 4.02), (5.236, 5.93)];
const HEARD: [(f64, f64); 17] = [
    (0.86, 1.076),
    (1.156, 1.316),
    (1.344, 1.456),
    (1.491, 1.596),
    (1.644, 1.836),
    (1.921, 2.176),
    (2.25, 2.696),
    (4.02, 4.076),
    (4.149, 4.296),
    (4.376, 4.616),
    (4.761, 5.196),
    (6.01, 6.096),
    (6.143, 6.256),
    (6.284, 6.396),
    (6.446, 6.896),
    (7.156, 7.156),
    (7.233, 7.63),
];

fn shared(a: (f64, f64), of: &[(f64, f64)]) -> f64 {
    of.iter()
        .map(|b| (a.1.min(b.1) - a.0.max(b.0)).max(0.0))
        .sum()
}

#[test]
fn the_ums_go_and_every_word_stays_whole() {
    let pcm: Vec<f32> = include_bytes!("hesitating.s16")
        .as_chunks()
        .0
        .iter()
        .map(|b| i16::from_le_bytes(*b) as f32 / 32768.0)
        .collect();
    let gone = hesitating(&pcm, &HEARD_UMS, &HEARD);
    for um in UMS {
        assert!(shared(um, &gone) > 0.5 * (um.1 - um.0), "{um:?}: {gone:?}");
    }
    for (word, a, b) in WORDS {
        let lost = shared((a, b), &gone);
        assert!(lost < 0.03, "{word} loses {lost:.2} s: {gone:?}");
    }
    // as whisper has them, they take from the words
    let taken = |ums: &[(f64, f64)]| -> f64 { WORDS.iter().map(|w| shared((w.1, w.2), ums)).sum() };
    assert!(taken(&HEARD_UMS) > 0.2);
}
