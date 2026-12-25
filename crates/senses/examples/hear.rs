//! hear MODEL_FOLDER FILE.f32 [LANGUAGE [BEFORE [BY WORDS]]]: the words in raw 16 kHz mono f32 samples, and
//! the stretches of speech, as JSON. The text BEFORE is taken for said just before, the WORDS (between
//! commas) are preferred BY that much; LANGUAGE `-` finds it out.
use editing::pace;
use senses::voice;
use senses::whisper::{Listener, Manner, Track};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let l = Listener::open(std::path::Path::new(&a[1])).unwrap();
    let raw = std::fs::read(&a[2]).unwrap();
    let samples = raw.as_chunks::<4>().0.iter();
    let pcm: Vec<f32> = samples.map(|b| f32::from_le_bytes(*b)).collect();
    let t = std::time::Instant::now();
    let language = a.get(3).map(String::as_str).filter(|l| *l != "-");
    let words = a.get(6).map_or("", String::as_str).split(',');
    let how = |_: &str| Manner {
        before: a.get(4).cloned().unwrap_or_default(),
        rather: words.clone().map(String::from).collect(),
        by: a.get(5).and_then(|b| b.parse().ok()).unwrap_or(0.0),
    };
    let chances = voice::chances(&pcm);
    let voiced = t.elapsed().as_secs_f64();
    let track = Track {
        pcm: &pcm,
        chances: &chances,
        within: &[],
    };
    let h = l.listen_so(track, language, how, |_, _| {}).unwrap();
    let took = t.elapsed().as_secs_f64();
    let said = pace::speech(&pcm, &chances, &h.words);
    let words = h.words.iter();
    let words = words.map(|w| serde_json::json!([w.text, w.start, w.end, w.sure]));
    println!(
        "{}",
        serde_json::json!({"language": h.language, "took": took, "voices": voiced, "seconds": pcm.len() as f64 / 16000.0,
            "words": words.collect::<Vec<_>>(), "speech": said})
    );
}
