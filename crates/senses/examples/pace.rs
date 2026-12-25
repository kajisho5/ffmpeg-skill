//! pace MODEL_FOLDER FILE.f32: the words, the detector's stretches, the edges, what is kept.
use editing::pace;
use senses::{voice, whisper::Listener};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let raw = std::fs::read(&a[2]).unwrap();
    let pcm: Vec<f32> = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    let l = Listener::open(std::path::Path::new(&a[1])).unwrap();
    let h = l.listen(&pcm, None, |_, _| {}).unwrap();
    let c = voice::chances(&pcm);
    let show = |v: &[(f64, f64)]| {
        v.iter()
            .map(|s| format!("{:.2}-{:.2}", s.0, s.1))
            .collect::<Vec<_>>()
            .join(" ")
    };
    println!(
        "words  {}",
        h.words
            .iter()
            .map(|w| format!("{:.2}-{:.2} {}", w.start, w.end, w.text))
            .collect::<Vec<_>>()
            .join(" | ")
    );
    println!(
        "chance {}",
        c.iter()
            .enumerate()
            .map(|(i, p)| if i % 31 == 0 {
                format!("[{:.0}]{:.0}", i as f64 * 0.032, p * 9.0)
            } else {
                format!("{:.0}", p * 9.0)
            })
            .collect::<String>()
    );
    println!("voice  {}", show(&voice::spans(&c, 0.15, 0.06)));
    let s = pace::speech(&pcm, &c, &h.words);
    println!("speech {}", show(&s));
    println!("worded {}", show(&pace::worded(s, &h.words)));
}
