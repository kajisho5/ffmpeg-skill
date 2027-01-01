//! sung FOLDER SONG.f32 LYRICS.txt: where each letter of a song's words is sung, as JSON (to measure it).
//! SONG.f32: 44.1 kHz stereo; FOLDER: what `setup lyrics` fetches.
use senses::sung;
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let t = std::time::Instant::now();
    let raw = std::fs::read(&a[2]).unwrap();
    let of = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let both = raw.as_chunks::<8>().0.iter();
    let (l, r): (Vec<f32>, Vec<f32>) = both.map(|b| (of(&b[..4]), of(&b[4..]))).unzip();
    let text = sung::letters(&std::fs::read_to_string(&a[3]).unwrap());
    let song = sung::sung(std::path::Path::new(&a[1]), (&l, &r), &text, |_| {}).unwrap();
    eprintln!(
        "{:.1} s of song in {:.1} s, {} of {} lines doubtful",
        l.len() as f64 / 44100.0,
        t.elapsed().as_secs_f64(),
        song.doubtful.iter().filter(|d| **d).count(),
        song.doubtful.len()
    );
    let words = song.letters.iter().map(|l| {
        serde_json::json!({"caption": l.letter.text, "start": l.start, "end": l.end,
            "line": l.letter.line, "doubt": song.doubtful[l.letter.line]})
    });
    println!(
        "{}",
        serde_json::json!({"words": words.collect::<Vec<_>>()})
    );
}
