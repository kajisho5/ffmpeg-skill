//! double WIDE HIGH FPS SECONDS OUT: a film of numbers, to see that ffmpeg reads it.
use senses::double::*;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let n = |i: usize| a[i].parse::<f64>().unwrap();
    let began = std::time::Instant::now();
    let c = Colours::default();
    let (fps, count) = (n(2) as i64, (n(2) * n(3)) as usize);
    let pictures = (0..count)
        .map(|i| Picture {
            at: i as i64,
            key: i % 250 == 0,
            colour: c.of(i),
        })
        .collect();
    let screen = Screen {
        width: n(0) as u32,
        height: n(1) as u32,
        sar: (1, 1),
        turned: 0,
        tags: [1, 1, 1],
    };
    let voice = Voice {
        voice: 0,
        tape: n(3),
    };
    let sound = Sound {
        rate: 48000,
        channels: 2,
        samples: (n(3) * 48000.0) as u64,
        voice,
        from: 0.0,
    };
    #[allow(clippy::disallowed_methods)]
    let mut out = std::io::BufWriter::new(std::fs::File::create(&a[4]).unwrap());
    write(
        &mut out,
        &[
            Track::Pictures {
                screen,
                clock: fps as u32,
                pictures,
                end: count as i64,
                map: a.get(5).map(|m| m.parse().unwrap()),
            },
            Track::Sound { sound, at: 0.0 },
        ],
    )
    .unwrap();
    println!(
        "{} colours, written in {:.3} s",
        c.count(),
        began.elapsed().as_secs_f64()
    );
}
