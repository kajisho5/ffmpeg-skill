//! sung FOLDER VOICE.f32 LYRICS.txt: where each letter of a song's text is sung, as JSON (to measure it).
use senses::sung::{Ear, letters};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = std::time::Instant::now();
    let ear = Ear::open(std::path::Path::new(&a[1])).unwrap();
    let raw = std::fs::read(&a[2]).unwrap();
    let mix: Option<Vec<f32>> = a.get(4).map(|m| {
        std::fs::read(m)
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect()
    });
    let pcm: Vec<f32> = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    let text = letters(&std::fs::read_to_string(&a[3]).unwrap());
    let song = ear
        .follow(
            mix.as_deref().unwrap_or(&pcm),
            &pcm,
            &text,
            |_| {},
            &rten::RunOptions::default(),
        )
        .unwrap();
    eprintln!(
        "{:.1} s of song in {:.1} s, {} of {} lines doubtful",
        pcm.len() as f64 / 16000.0,
        t.elapsed().as_secs_f64(),
        song.doubtful.iter().filter(|d| **d).count(),
        song.doubtful.len()
    );
    let words: Vec<_> = song
        .letters
        .iter()
        .map(|l| {
            serde_json::json!({"caption": l.letter.text, "start": l.start, "end": l.end,
        "line": l.letter.line, "doubt": song.doubtful[l.letter.line]})
        })
        .collect();
    println!("{}", serde_json::json!({"words": words}));
}
