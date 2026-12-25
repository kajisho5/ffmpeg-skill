//! loss WIDE HIGH: brightness of 8 bits on stdin, each picture followed by what became of it; how near every
//! one is, and the mean.
use std::io::Read;
fn main() {
    let a: Vec<usize> = std::env::args()
        .skip(1)
        .map(|a| a.parse().unwrap())
        .collect();
    let mut loss = senses::loss::Loss::new(a[0], a[1]);
    let mut both = vec![0u8; 2 * a[0] * a[1]];
    let mut all = vec![];
    while std::io::stdin().read_exact(&mut both).is_ok() {
        let (was, after) = both.split_at(a[0] * a[1]);
        all.push(loss.next(was, after));
    }
    let mean = all.iter().sum::<f64>() / all.len().max(1) as f64;
    let least = all.iter().copied().fold(f64::INFINITY, f64::min);
    println!("{mean:.2} {least:.2} {}", all.len());
}
