//! apart FOLDER IN.f32 OUT.f32: the voice of a song, from 44.1 kHz stereo f32 samples to one channel.
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let m = senses::apart::Apart::open(std::path::Path::new(&a[1])).unwrap();
    let raw = std::fs::read(&a[2]).unwrap();
    let both = raw.as_chunks::<8>().0.iter();
    let of = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let (l, r): (Vec<f32>, Vec<f32>) = both.map(|b| (of(&b[..4]), of(&b[4..]))).unzip();
    let t = std::time::Instant::now();
    let v = m
        .voice(&l, &r, |_| {}, &rten::RunOptions::default())
        .unwrap();
    eprintln!(
        "{:.1} s of song in {:.1} s",
        l.len() as f64 / 44100.0,
        t.elapsed().as_secs_f64()
    );
    std::fs::write(
        &a[3],
        v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>(),
    )
    .unwrap();
}
