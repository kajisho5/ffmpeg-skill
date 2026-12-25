//! Doubles: films that stand in for real ones while a command is tried. Every picture of a double is one
//! flat colour, and the colour is the picture's number; the sound is two tones whose pitch is the time.
//! Whatever is done to a double, the colours and the pitch that come out say what went where.
//!
//! The pictures are not encoded, they are written: a picture that is all skipped blocks with a weight on
//! what was there before is a flat colour in fifteen bytes, whatever its size. An hour is written in the
//! time a program needs to start.

use crate::film::{UNTURNED, atom, atoms, numbers};
use crate::mel::{C, fft};
use std::io::{self, Seek, SeekFrom, Write};

// ---- colours ----------------------------------------------------------------------------------

/// Between two steps of brightness or colour lie three more: what a conversion to red, green and blue and
/// back rounds off does not reach the next one.
const STEP: usize = 4;
const FIRST: usize = 20;
/// Steps on each of the three scales.
const STEPS: usize = 54;

/// The colours that count: every one can be shown in red, green and blue, whichever way it is converted.
/// The next number is a colour far away: where two pictures are mixed, the colours in between are numbers
/// that jump about, and nobody takes them for a film that goes on.
pub struct Colours {
    all: Vec<[u8; 3]>,
    number: Vec<u32>,
    /// How far the next one is, and the way back.
    leap: (usize, usize),
}

fn shown(yuv: [usize; 3]) -> bool {
    let y = (yuv[0] as f64 - 16.0) / 219.0;
    let (u, v) = (
        (yuv[1] as f64 - 128.0) / 224.0,
        (yuv[2] as f64 - 128.0) / 224.0,
    );
    [(0.299, 0.114), (0.2126, 0.0722), (0.2627, 0.0593)]
        .iter()
        .all(|(r, b)| {
            let g = 1.0 - r - b;
            let red = y + 2.0 * (1.0 - r) * v;
            let blue = y + 2.0 * (1.0 - b) * u;
            let green = (y - r * red - b * blue) / g;
            [red, green, blue].iter().all(|c| (0.02..=0.98).contains(c))
        })
}

impl Default for Colours {
    fn default() -> Colours {
        let level = |i: usize| FIRST + STEP * i;
        let (mut all, mut number) = (vec![], vec![u32::MAX; STEPS.pow(3)]);
        for v in 0..STEPS {
            for u in 0..STEPS {
                for y in 0..STEPS {
                    let c = [level(y), level(u), level(v)];
                    if shown(c) {
                        number[(v * STEPS + u) * STEPS + y] = all.len() as u32;
                        all.push(c.map(|c| c as u8));
                    }
                }
            }
        }
        // the golden part of them, or the next step up that comes by all of them
        let n = all.len();
        let back = |leap: usize| (1..n).find(|b| leap * b % n == 1);
        let leap = (n * 618 / 1000..n).find_map(|l| Some((l, back(l)?)));
        Colours {
            leap: leap.unwrap_or((1, 1)),
            all,
            number,
        }
    }
}

impl Colours {
    pub fn count(&self) -> usize {
        self.all.len()
    }

    pub fn of(&self, number: usize) -> [u8; 3] {
        self.all[number % self.all.len() * self.leap.0 % self.all.len()]
    }

    /// The number of a colour, or of the one it was before it was rounded.
    pub fn read(&self, yuv: [u8; 3]) -> Option<usize> {
        let step = |c: u8| {
            let i = (c as usize + STEP / 2).checked_sub(FIRST)? / STEP;
            (i < STEPS).then_some(i)
        };
        let [y, u, v] = yuv.map(step);
        let n = self.number[(v? * STEPS + u?) * STEPS + y?];
        (n != u32::MAX).then(|| n as usize * self.leap.1 % self.all.len())
    }
}

// ---- pictures ---------------------------------------------------------------------------------

/// What a film says about its pictures.
#[derive(Clone)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    /// Shape of a pixel.
    pub sar: (u32, u32),
    /// Degrees clockwise it is turned by when it is shown.
    pub turned: i64,
    /// Primaries, transfer and matrix by their numbers; 2 where nothing is said.
    pub tags: [u8; 3],
}

pub struct Picture {
    /// In ticks of the track's clock.
    pub at: i64,
    pub key: bool,
    pub colour: [u8; 3],
}

/// Bits one after the other, as H.264 writes its headers.
#[derive(Default)]
struct Bits {
    out: Vec<u8>,
    now: u64,
    held: u32,
}

impl Bits {
    fn put(&mut self, value: u32, bits: u32) {
        self.now = self.now << bits | value as u64;
        self.held += bits;
        while self.held >= 8 {
            self.held -= 8;
            self.out.push((self.now >> self.held) as u8);
        }
        self.now &= (1 << self.held) - 1;
    }

    /// A number of any size, small ones short.
    fn ue(&mut self, value: u32) {
        let bits = 32 - (value + 1).leading_zeros();
        self.put(0, bits - 1);
        self.put(value + 1, bits);
    }

    fn se(&mut self, value: i32) {
        self.ue(if value > 0 {
            2 * value as u32 - 1
        } else {
            2 * value.unsigned_abs()
        });
    }

    /// One unit of the stream, its kind in front; three bytes that could be taken for the start of another
    /// one get a 3 between them.
    fn unit(mut self, kind: u8) -> Vec<u8> {
        self.put(1, 1);
        if self.held > 0 {
            self.put(0, 8 - self.held);
        }
        let (mut out, mut zeros) = (vec![kind], 0);
        for b in self.out {
            if zeros == 2 && b <= 3 {
                out.push(3);
                zeros = 0;
            }
            zeros = if b == 0 { zeros + 1 } else { 0 };
            out.push(b);
        }
        out
    }
}

fn blocks(size: u32) -> u32 {
    size.div_ceil(16)
}

/// The two headers: how large the pictures are, and that they carry weights.
fn headers(s: &Screen) -> (Vec<u8>, Vec<u8>) {
    let mut b = Bits::default();
    // Main profile; the level holds any size
    b.put(77, 8);
    b.put(0, 8);
    b.put(LEVEL as u32, 8);
    b.ue(0);
    b.ue(COUNTED - 4);
    // shown in the order they are written
    b.ue(2);
    b.ue(1);
    b.put(0, 1);
    b.ue(blocks(s.width) - 1);
    b.ue(blocks(s.height) - 1);
    b.put(0b11, 2);
    let (right, below) = (
        (blocks(s.width) * 16 - s.width) / 2,
        (blocks(s.height) * 16 - s.height) / 2,
    );
    b.put((right + below > 0) as u32, 1);
    if right + below > 0 {
        for v in [0, right, 0, below] {
            b.ue(v);
        }
    }
    b.put(1, 1);
    b.put(1, 1);
    b.put(255, 8);
    b.put(s.sar.0, 16);
    b.put(s.sar.1, 16);
    b.put(0, 1);
    // no format named, TV range, the three tags
    b.put(1, 1);
    b.put(0b10101, 5);
    for t in s.tags {
        b.put(t as u32, 8);
    }
    // no place of the colours, no clock, nothing about buffers but that no picture waits for another
    b.put(0b00000, 5);
    b.put(1, 1);
    b.put(1, 1);
    for v in [0, 0, 10, 10, 0, 1] {
        b.ue(v);
    }
    let first = b.unit(0x67);
    let mut b = Bits::default();
    b.ue(0);
    b.ue(0);
    b.put(0b00, 2);
    b.ue(0);
    b.ue(0);
    b.ue(0);
    // weights on what was there before
    b.put(0b100, 3);
    b.se(QUANT - 26);
    b.se(0);
    // colour is quantised six steps finer, so that a level is a level there too
    b.se(-6);
    b.put(0b100, 3);
    (first, b.unit(0x68))
}

const LEVEL: u8 = 52;
/// Bits of the counter in every picture.
const COUNTED: u32 = 8;
/// At this strength one level in the file is one level of brightness.
const QUANT: i32 = 28;

/// One level that is not 0, alone in its block.
fn level(b: &mut Bits, value: i32, colour: bool) {
    let one = value.abs() == 1;
    match (colour, one) {
        (false, false) => b.put(0b000101, 6),
        (false, true) => b.put(0b01, 2),
        (true, false) => b.put(0b000111, 6),
        (true, true) => b.put(0b1, 1),
    }
    if one {
        b.put((value < 0) as u32, 1);
    } else {
        let code = if value > 0 {
            2 * value - 4
        } else {
            -2 * value - 3
        } as u32;
        match code {
            0..14 => b.put(1, code + 1),
            14..30 => {
                b.put(1, 15);
                b.put(code - 14, 4);
            }
            _ => {
                b.put(1, 16);
                b.put(code - 30, 12);
            }
        }
    }
    // nothing in front of it
    b.put(1, 1);
}

/// A picture that needs no other: the first block says the colour, all others take it over.
fn key(s: &Screen, colour: [u8; 3], n: u32) -> Vec<u8> {
    let mut b = Bits::default();
    b.ue(0);
    b.ue(7);
    b.ue(0);
    b.put(0, COUNTED);
    b.ue(n & 1);
    b.put(0b00, 2);
    b.se(0);
    b.ue(1);
    let [y, u, v] = colour.map(|c| c as i32 - 128);
    let tinted = u != 0 || v != 0;
    b.ue(if tinted { 7 } else { 3 });
    b.ue(0);
    b.se(0);
    match y {
        0 => b.put(1, 1),
        y => level(&mut b, y, false),
    }
    if tinted {
        for c in [u, v] {
            match c {
                0 => b.put(0b01, 2),
                c => level(&mut b, c, true),
            }
        }
    }
    for _ in 1..blocks(s.width) * blocks(s.height) {
        b.put(0b0010_0111, 8);
    }
    b.unit(0x65)
}

/// Colour runs from here to there across the picture, one from left to right, the other from top to bottom.
const EDGE: (f64, f64) = (88.0, 168.0);
/// Brightness that says whose map it is: the first one, and how far apart they are.
const MAPS: (u8, u8) = (80, 6);
pub const MOST_MAPS: usize = 16;

/// Which map, and which place on it, from 0 to 1, a point shows.
pub fn on_map(yuv: [u8; 3]) -> Option<(usize, f64, f64)> {
    let over = yuv[0].checked_sub(MAPS.0 - MAPS.1 / 2)?;
    let place = |c: u8| (c as f64 - EDGE.0) / (EDGE.1 - EDGE.0);
    let (x, y) = (place(yuv[1]), place(yuv[2]));
    let inside = |v: f64| (-0.03..=1.03).contains(&v);
    let which = (over / MAPS.1) as usize;
    (which < MOST_MAPS && inside(x) && inside(y)).then_some((which, x, y))
}

/// A picture whose colours say where on it they are, sample by sample.
fn map(s: &Screen, which: usize) -> Vec<u8> {
    let mut b = Bits::default();
    b.ue(0);
    b.ue(7);
    b.ue(0);
    b.put(0, COUNTED);
    b.ue(0);
    b.put(0b00, 2);
    b.se(0);
    b.ue(1);
    let bright = MAPS.0 + MAPS.1 * which as u8;
    let of = |k: u32, size: u32| {
        let part = (2 * k + 1) as f64 / size as f64;
        (EDGE.0 + (EDGE.1 - EDGE.0) * part.min(1.0)).round() as u8
    };
    for top in 0..blocks(s.height) {
        for left in 0..blocks(s.width) {
            b.ue(25);
            if b.held > 0 {
                b.put(0, 8 - b.held);
            }
            b.out.extend([bright; 256]);
            for _ in 0..8 {
                b.out.extend((0..8).map(|x| of(left * 8 + x, s.width)));
            }
            for y in 0..8 {
                b.out.extend([of(top * 8 + y, s.height); 8]);
            }
        }
    }
    b.unit(0x65)
}

/// The same picture once more.
fn again(s: &Screen, n: u32) -> Vec<u8> {
    let mut b = Bits::default();
    b.ue(0);
    b.ue(5);
    b.ue(0);
    b.put(n % (1 << COUNTED), COUNTED);
    b.put(0b00, 2);
    b.ue(0);
    b.ue(0);
    b.put(0b000, 3);
    b.se(0);
    b.ue(1);
    b.ue(blocks(s.width) * blocks(s.height));
    b.unit(0x41)
}

/// The weight and what is added that make one level out of another.
fn weight(from: u8, to: u8) -> (i32, i32) {
    let (from, to) = (from as i32, to as i32);
    let mut w = 1;
    while !(-128..=127).contains(&(to - w * from)) {
        w = if to < w * from { 0 } else { w + 1 };
    }
    (w, to - w * from)
}

/// A picture in which nothing moves and everything changes its colour.
fn next(s: &Screen, from: [u8; 3], to: [u8; 3], n: u32) -> Vec<u8> {
    let mut b = Bits::default();
    b.ue(0);
    b.ue(5);
    b.ue(0);
    b.put(n % (1 << COUNTED), COUNTED);
    b.put(0b00, 2);
    b.ue(0);
    b.ue(0);
    b.put(1, 1);
    let [y, u, v] = [0, 1, 2].map(|i| weight(from[i], to[i]));
    b.se(y.0);
    b.se(y.1);
    b.put(1, 1);
    for (w, o) in [u, v] {
        b.se(w);
        b.se(o);
    }
    b.put(0, 1);
    b.se(0);
    b.ue(1);
    b.ue(blocks(s.width) * blocks(s.height));
    b.unit(0x41)
}

// ---- sound ------------------------------------------------------------------------------------

/// Sounds that can be told apart while they are heard together. A fifth one uses the first voice again,
/// further along its tape.
pub const VOICES: usize = 4;
/// How loud each of the two tones is.
pub const LOUD: f64 = 0.1;

/// The sound of a double: one tone climbs slowly over the whole tape and says roughly when it is, the
/// other climbs the same step again and again and says it to the hundredth of a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    pub voice: usize,
    /// Seconds of the tape all sounds with this voice share.
    pub tape: f64,
}

impl Voice {
    /// Where the slow tone starts, and how far it climbs in a second.
    pub fn slow(&self) -> (f64, f64) {
        (500.0 + 700.0 * self.voice as f64, 500.0 / self.tape)
    }

    /// Seconds after which the quick tone starts again.
    pub fn again(&self) -> f64 {
        (self.tape / 300.0).max(4.0)
    }

    pub fn quick(&self) -> (f64, f64) {
        (3500.0 + 1000.0 * self.voice as f64, 800.0 / self.again())
    }
}

pub struct Sound {
    pub rate: u32,
    pub channels: u16,
    pub samples: u64,
    pub voice: Voice,
    /// Where on the tape it starts, in seconds.
    pub from: f64,
}

/// Turns of a tone, as a fraction of 2^64.
fn turns(t: f64) -> u64 {
    ((t - t.floor()) * 2f64.powi(64)) as u64
}

impl Sound {
    /// Samples from `at` on, one channel, into `into`.
    fn fill(&self, sine: &[f32], at: u64, into: &mut [i16]) {
        let rate = self.rate as f64;
        let mut sum = vec![0f32; into.len()];
        let mut tone = |k: usize, turn: f64, hz: f64, climb: f64, until: usize| {
            let (mut phase, mut each) = (turns(turn), turns(hz / rate));
            let more = turns(climb / rate / rate);
            for s in &mut sum[k..until] {
                *s += sine[(phase >> 52) as usize];
                phase = phase.wrapping_add(each);
                each = each.wrapping_add(more);
            }
        };
        let when = |k: usize| self.from + (at + k as u64) as f64 / rate;
        let (hz, climb) = self.voice.slow();
        let t = when(0);
        tone(
            0,
            (hz + climb * t / 2.0) * t,
            hz + climb * t,
            climb,
            into.len(),
        );
        let ((hz, climb), again) = (self.voice.quick(), self.voice.again());
        let mut k = 0;
        while k < into.len() {
            let t = when(k);
            let (round, within) = ((t / again).floor(), t.rem_euclid(again));
            let left = ((again - within) * rate).ceil().max(1.0) as usize;
            let until = (k + left).min(into.len());
            // whole turns of the rounds before do not count: each round ends where it began
            let whole = (round * (hz + climb * again / 2.0) * again).fract();
            tone(
                k,
                whole + (hz + climb * within / 2.0) * within,
                hz + climb * within,
                climb,
                until,
            );
            k = until;
        }
        for (s, i) in sum.iter().zip(into) {
            *i = (s * LOUD as f32 * 32767.0) as i16;
        }
    }
}

/// So many samples a second are listened to, one channel.
pub const HEARD_RATE: u32 = 16_000;
/// ... and so many at once: what is heard is what sounds in the middle of them.
pub const HEARD: usize = 2048;

/// A sound of a double, found again in another sound.
#[derive(Clone, Copy, Debug)]
pub struct Heard {
    pub voice: usize,
    /// Seconds of the tape.
    pub tape: f64,
    /// Times as loud as it was.
    pub loud: f64,
}

pub struct Ear {
    window: Vec<f32>,
    turns: Vec<C>,
    /// How long the tape of each voice is; 0 for one that is not used.
    tapes: [f64; VOICES],
}

impl Ear {
    pub fn new(tapes: [f64; VOICES]) -> Ear {
        let turn = |i: usize| std::f64::consts::TAU * i as f64 / HEARD as f64;
        Ear {
            window: (0..HEARD)
                .map(|i| (0.5 - 0.5 * turn(i).cos()) as f32)
                .collect(),
            turns: (0..HEARD)
                .map(|i| (turn(i).cos() as f32, -turn(i).sin() as f32))
                .collect(),
            tapes,
        }
    }

    /// Tones between two pitches: how high, and how loud, the loudest first.
    fn tones(&self, loud: &[f64], from: f64, to: f64) -> Vec<(f64, f64)> {
        let bin = HEARD_RATE as f64 / HEARD as f64;
        let (a, b) = ((from / bin) as usize, (to / bin) as usize);
        let most = loud[a..=b].iter().copied().fold(0.0, f64::max);
        let mut all = vec![];
        for k in a.max(1)..=b {
            let [l, m, r] = [loud[k - 1], loud[k], loud[k + 1]];
            if m < 0.001 || m < most / 20.0 || m < l || m <= r {
                continue;
            }
            // between the steps: the top of the curve through the three
            let [x, y, z] = [l, m, r].map(|v| v.max(1e-9).ln());
            let off = 0.5 * (x - z) / (x - 2.0 * y + z);
            let top = (y - 0.25 * (x - z) * off).exp();
            all.push(((k as f64 + off) * bin, top));
        }
        all.sort_by(|a, b| b.1.total_cmp(&a.1));
        all.truncate(4);
        all
    }

    /// What sounds in the middle of these samples.
    pub fn read(&self, sound: &[f32]) -> Vec<Heard> {
        let x: Vec<C> = sound
            .iter()
            .zip(&self.window)
            .map(|(s, w)| (s * w, 0.0))
            .collect();
        let mut out = vec![(0.0, 0.0); HEARD];
        fft(&x, 0, 1, &mut out, &self.turns);
        let loud: Vec<f64> = out[..HEARD / 2]
            .iter()
            .map(|c| (c.0 as f64).hypot(c.1 as f64) * 4.0 / HEARD as f64)
            .collect();
        let mut all: Vec<Heard> = vec![];
        for (voice, tape) in self.tapes.iter().enumerate().filter(|t| *t.1 > 0.0) {
            let v = Voice { voice, tape: *tape };
            let ((low, slow), (high, quick), again) = (v.slow(), v.quick(), v.again());
            let fine = self.tones(&loud, high - 20.0, high + 820.0);
            // as sure as the slow tone is about the time
            let near = (0.1 + 1.5 / slow).min(again / 3.0);
            for (hz, l) in self.tones(&loud, low - 8.0, low + 508.0) {
                let rough = (hz - low) / slow;
                let say = |f: &(f64, f64)| {
                    let within = (f.0 - high) / quick;
                    within + ((rough - within) / again).round() * again
                };
                // the quick tone just starts again: both of its ends are heard, and neither says when
                let pitch = |f: &(f64, f64)| f.0;
                let high = fine.iter().map(pitch).fold(0.0, f64::max);
                let low = fine.iter().map(pitch).fold(f64::INFINITY, f64::min);
                let starts = high - low > 650.0;
                let best = fine
                    .iter()
                    .filter(|_| !starts)
                    .map(say)
                    .min_by(|a, b| (a - rough).abs().total_cmp(&(b - rough).abs()))
                    .filter(|t| (t - rough).abs() <= near);
                // where the high tones are gone, the low one has to do, if it is sure enough
                if best.is_some() || fine.is_empty() || starts && near < 0.25 {
                    all.push(Heard {
                        voice,
                        tape: best.unwrap_or(rough),
                        loud: l / LOUD,
                    });
                }
            }
        }
        all
    }
}

// ---- the file ---------------------------------------------------------------------------------

pub enum Track {
    Pictures {
        screen: Screen,
        /// Ticks in a second.
        clock: u32,
        pictures: Vec<Picture>,
        /// When the last one ends.
        end: i64,
        /// All of them are this map instead, and say where, not when.
        map: Option<usize>,
    },
    Sound {
        sound: Sound,
        /// Seconds into the film it starts at.
        at: f64,
    },
}

/// What the index of the file says about one track.
struct Index {
    clock: u32,
    kind: [u8; 4],
    /// Ticks from its first sample to its end, and from the start of the film to its first sample.
    long: u64,
    before: i64,
    /// How many samples have the same length, and that length in ticks.
    times: Vec<(u32, u32)>,
    /// One size for all, or 0 and one for each.
    each: u32,
    sizes: Vec<u32>,
    samples: u32,
    /// Samples in every chunk but the last one, and where the chunks start.
    held: u32,
    places: Vec<u64>,
    keys: Vec<u32>,
    entry: Vec<u8>,
    size: (u32, u32),
    turned: i64,
}

/// Samples of sound in one chunk of the file.
const CHUNK: u64 = 4096;

/// Write the film: what the tracks hold, then where it stands.
pub fn write<W: Write + Seek>(out: &mut W, tracks: &[Track]) -> io::Result<()> {
    out.write_all(&atom(b"ftyp", b"qt  \0\0\x02\0qt  "))?;
    let start = out.stream_position()?;
    out.write_all(&[0, 0, 0, 1])?;
    out.write_all(b"mdat\0\0\0\0\0\0\0\0")?;
    let mut at = start + 16;
    let mut all = vec![];
    for t in tracks {
        all.push(match t {
            Track::Pictures {
                screen,
                clock,
                pictures,
                end,
                map,
            } => painted(out, &mut at, screen, *clock, pictures, *end, *map)?,
            Track::Sound { sound, at: when } => sung(out, &mut at, sound, *when)?,
        });
    }
    out.seek(SeekFrom::Start(start + 8))?;
    out.write_all(&(at - start).to_be_bytes())?;
    out.seek(SeekFrom::Start(at))?;
    out.write_all(&index(&all))?;
    out.flush()
}

fn painted<W: Write>(
    out: &mut W,
    at: &mut u64,
    screen: &Screen,
    clock: u32,
    pictures: &[Picture],
    end: i64,
    which: Option<usize>,
) -> io::Result<Index> {
    let (mut sizes, mut places, mut keys) = (vec![], vec![], vec![]);
    let (mut since, mut was) = (0, [128; 3]);
    for (i, p) in pictures.iter().enumerate() {
        let unit = if let Some(m) = which {
            if i == 0 {
                keys.push(1);
                map(screen, m)
            } else {
                again(screen, i as u32)
            }
        } else if i == 0 || p.key {
            since = 0;
            keys.push(i as u32 + 1);
            key(screen, p.colour, i as u32)
        } else {
            since += 1;
            next(screen, was, p.colour, since)
        };
        was = p.colour;
        out.write_all(&(unit.len() as u32).to_be_bytes())?;
        out.write_all(&unit)?;
        sizes.push(unit.len() as u32 + 4);
        places.push(*at);
        *at += unit.len() as u64 + 4;
    }
    let first = pictures.first().map_or(0, |p| p.at);
    let ends = pictures.iter().skip(1).map(|p| p.at).chain([end]);
    let mut times: Vec<(u32, u32)> = vec![];
    for (p, e) in pictures.iter().zip(ends) {
        let long = (e - p.at).max(1) as u32;
        match times.last_mut() {
            Some((n, l)) if *l == long => *n += 1,
            _ => times.push((1, long)),
        }
    }
    let long = times.iter().map(|(n, l)| *n as u64 * *l as u64).sum();
    let (w, h) = (screen.width, screen.height);
    let mut entry = vec![0, 0, 0, 0, 0, 0, 0, 1];
    entry.extend([0; 16]);
    entry.extend((w as u16).to_be_bytes());
    entry.extend((h as u16).to_be_bytes());
    entry.extend(numbers(&[0x48_0000, 0x48_0000, 0]));
    entry.extend([0, 1]);
    entry.extend([0; 32]);
    entry.extend([0, 24, 0xff, 0xff]);
    let (sps, pps) = headers(screen);
    let mut about = vec![1, 77, 0, LEVEL, 0xff, 0xe1];
    for (i, h) in [&sps, &pps].into_iter().enumerate() {
        if i == 1 {
            about.push(1);
        }
        about.extend((h.len() as u16).to_be_bytes());
        about.extend(h.iter());
    }
    entry.extend(atom(b"avcC", &about));
    entry.extend(atom(b"pasp", &numbers(&[screen.sar.0, screen.sar.1])));
    let mut colour = b"nclc".to_vec();
    colour.extend(screen.tags.iter().flat_map(|t| [0, *t]));
    entry.extend(atom(b"colr", &colour));
    Ok(Index {
        clock,
        kind: *b"vide",
        long,
        before: first,
        times,
        each: 0,
        samples: sizes.len() as u32,
        sizes,
        held: 1,
        places,
        keys,
        entry: atom(b"avc1", &entry),
        size: (w, h),
        turned: screen.turned,
    })
}

fn sung<W: Write>(out: &mut W, at: &mut u64, sound: &Sound, when: f64) -> io::Result<Index> {
    let sine: Vec<f32> = (0..4096)
        .map(|i| (i as f32 / 4096.0 * std::f32::consts::TAU).sin())
        .collect();
    let (wide, chunks) = (
        2 * sound.channels as u64,
        sound.samples.div_ceil(CHUNK) as usize,
    );
    let places = (0..chunks as u64).map(|c| *at + c * CHUNK * wide).collect();
    let hands = std::thread::available_parallelism().map_or(1, |n| n.get());
    // a stretch for every hand, written in their order
    let stretch = 64 * CHUNK;
    let mut from = 0;
    while from < sound.samples {
        let parts: Vec<Vec<u8>> = std::thread::scope(|s| {
            let work = |k: usize| {
                let a = from + k as u64 * stretch;
                let b = (a + stretch).min(sound.samples);
                let sine = &sine;
                (a < b).then(|| {
                    s.spawn(move || {
                        let mut one = vec![0i16; (b - a) as usize];
                        sound.fill(sine, a, &mut one);
                        let mut bytes = Vec::with_capacity(one.len() * wide as usize);
                        for v in one {
                            for _ in 0..sound.channels {
                                bytes.extend(v.to_le_bytes());
                            }
                        }
                        bytes
                    })
                })
            };
            let all: Vec<_> = (0..hands).filter_map(work).collect();
            all.into_iter()
                .map(|t| t.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
                .collect()
        });
        for p in parts {
            out.write_all(&p)?;
        }
        from += hands as u64 * stretch;
    }
    *at += sound.samples * wide;
    let mut entry = vec![0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0];
    entry.extend(sound.channels.to_be_bytes());
    entry.extend([0, 16, 0, 0, 0, 0]);
    // a rate that does not fit is taken from the clock of the track
    let rate = u16::try_from(sound.rate).unwrap_or(0);
    entry.extend(rate.to_be_bytes());
    entry.extend([0, 0]);
    Ok(Index {
        clock: sound.rate,
        kind: *b"soun",
        long: sound.samples,
        before: (when * sound.rate as f64).round() as i64,
        times: vec![(sound.samples as u32, 1)],
        each: wide as u32,
        sizes: vec![],
        samples: sound.samples as u32,
        held: CHUNK as u32,
        places,
        keys: vec![],
        entry: atom(b"sowt", &entry),
        size: (0, 0),
        turned: 0,
    })
}

/// Ticks of the film itself in a second.
const CLOCK: u32 = 90_000;

fn index(tracks: &[Index]) -> Vec<u8> {
    let film = |t: &Index, ticks: u64| (ticks as f64 * CLOCK as f64 / t.clock as f64) as u32;
    let whole = |t: &Index| film(t, t.long) + film(t, t.before.max(0) as u64);
    let end = tracks.iter().map(whole).max().unwrap_or(0);
    let mut movie = numbers(&[0, 0, 0, CLOCK, end, 0x10000]);
    movie.extend([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    movie.extend(numbers(&UNTURNED));
    movie.extend(numbers(&[0, 0, 0, 0, 0, 0, tracks.len() as u32 + 1]));
    let mut inside = vec![atom(b"mvhd", &movie)];
    for (i, t) in tracks.iter().enumerate() {
        inside.push(track(i as u32 + 1, t, film(t, t.long), whole(t)));
    }
    atoms(b"moov", &inside)
}

fn track(id: u32, t: &Index, long: u32, whole: u32) -> Vec<u8> {
    let sound = t.kind == *b"soun";
    let mut head = numbers(&[0x0f, 0, 0, id, 0, whole, 0, 0, 0]);
    head.extend([if sound { 1 } else { 0 }, 0, 0, 0]);
    let mut shape = UNTURNED;
    let one = 0x10000u32;
    let least = one.wrapping_neg();
    let (a, b, c, d) = match t.turned.rem_euclid(360) {
        90 => (0, one, least, 0),
        180 => (least, 0, 0, least),
        270 => (0, least, one, 0),
        _ => (one, 0, 0, one),
    };
    (shape[0], shape[1], shape[3], shape[4]) = (a, b, c, d);
    head.extend(numbers(&shape));
    head.extend(numbers(&[t.size.0 << 16, t.size.1 << 16]));
    let mut inside = vec![atom(b"tkhd", &head)];
    if t.before != 0 {
        // waits before it starts, or starts somewhere inside
        let mut edits = vec![];
        if t.before > 0 {
            edits.push([whole - long, u32::MAX, one]);
        }
        edits.push([long, t.before.min(0).unsigned_abs() as u32, one]);
        let mut list = numbers(&[0, edits.len() as u32]);
        list.extend(numbers(&edits.concat()));
        inside.push(atoms(b"edts", &[atom(b"elst", &list)]));
    }
    let mut media = numbers(&[0, 0, 0, t.clock, t.long as u32]);
    media.extend([0x55, 0xc4, 0, 0]);
    let handler = |class: &[u8; 4], kind: &[u8; 4]| {
        let mut b = vec![0, 0, 0, 0];
        b.extend(class);
        b.extend(kind);
        b.extend([0; 13]);
        atom(b"hdlr", &b)
    };
    let mut described = numbers(&[0, 1]);
    described.extend(&t.entry);
    let mut times = numbers(&[0, t.times.len() as u32]);
    times.extend(t.times.iter().flat_map(|(n, l)| numbers(&[*n, *l])));
    // the last chunk of a sound holds what is left
    let chunks = t.places.len() as u32;
    let left = t.samples - t.held * chunks.saturating_sub(1);
    let mut held = vec![0, 1, 1, t.held, 1];
    if left != t.held && chunks > 1 {
        held.extend([chunks, left, 1]);
        held[1] = 2;
    } else {
        held[3] = left.max(1);
    }
    let mut sizes = numbers(&[0, t.each, t.samples]);
    sizes.extend(numbers(&t.sizes));
    let mut places = numbers(&[0, chunks]);
    places.extend(t.places.iter().flat_map(|p| p.to_be_bytes()));
    let mut table = vec![
        atom(b"stsd", &described),
        atom(b"stts", &times),
        atom(b"stsc", &numbers(&held)),
        atom(b"stsz", &sizes),
        atom(b"co64", &places),
    ];
    if !sound {
        let mut keys = numbers(&[0, t.keys.len() as u32]);
        keys.extend(numbers(&t.keys));
        table.push(atom(b"stss", &keys));
    }
    let mut reference = numbers(&[0, 1]);
    reference.extend(atom(b"alis", &[0, 0, 0, 1]));
    let first = if sound {
        atom(b"smhd", &[0; 8])
    } else {
        atom(b"vmhd", &[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0])
    };
    let info = atoms(
        b"minf",
        &[
            first,
            handler(b"dhlr", b"alis"),
            atoms(b"dinf", &[atom(b"dref", &reference)]),
            atoms(b"stbl", &table),
        ],
    );
    inside.push(atoms(
        b"mdia",
        &[atom(b"mdhd", &media), handler(b"mhlr", &t.kind), info],
    ));
    atoms(b"trak", &inside)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_says_its_number_even_when_it_was_rounded() {
        let c = Colours::default();
        assert!(c.count() > 30_000, "{}", c.count());
        for n in (0..c.count()).step_by(97) {
            let [y, u, v] = c.of(n);
            assert_eq!(c.read([y, u, v]), Some(n));
            assert_eq!(c.read([y + 1, u - 1, v + 1]), Some(n));
        }
        // black and white are no numbers
        assert_eq!(c.read([16, 128, 128]), None);
        assert_eq!(c.read([235, 128, 128]), None);
    }

    #[test]
    fn any_level_is_made_from_any_other() {
        for (from, to) in (20..=235).flat_map(|a| (20..=235).map(move |b| (a, b))) {
            let (w, o) = weight(from, to);
            assert!((0..=127).contains(&w) && (-128..=127).contains(&o));
            assert_eq!(w * from as i32 + o, to as i32);
        }
    }

    fn sound(voice: usize, tape: f64, from: f64, at: f64) -> Vec<f32> {
        let sine: Vec<f32> = (0..4096)
            .map(|i| (i as f32 / 4096.0 * std::f32::consts::TAU).sin())
            .collect();
        let s = Sound {
            rate: HEARD_RATE,
            channels: 1,
            samples: 0,
            voice: Voice { voice, tape },
            from,
        };
        let mut out = vec![0i16; HEARD];
        let first = ((at - from) * HEARD_RATE as f64) as u64 - HEARD as u64 / 2;
        s.fill(&sine, first, &mut out);
        out.iter().map(|v| *v as f32 / 32768.0).collect()
    }

    #[test]
    fn a_sound_says_when_it_was() {
        for tape in [5.0, 61.0, 900.0, 7200.0] {
            let ear = Ear::new([tape; VOICES]);
            for voice in 0..VOICES {
                for at in [0.31, 0.5, 0.77].map(|p| p * tape + 0.4) {
                    let heard = ear.read(&sound(voice, tape, 0.3, at));
                    let [h] = heard[..] else {
                        panic!("{tape} {voice} {at}: {heard:?}")
                    };
                    assert_eq!(h.voice, voice);
                    assert!(
                        (h.tape - at).abs() < 0.01,
                        "{tape} {voice}: {} {at}",
                        h.tape
                    );
                    assert!((h.loud - 1.0).abs() < 0.12, "{}", h.loud);
                }
            }
        }
    }

    #[test]
    fn sounds_that_are_heard_together_are_told_apart() {
        let ear = Ear::new([60.0, 60.0, 0.0, 0.0]);
        let (a, b, c) = (
            sound(0, 60.0, 0.0, 11.0),
            sound(0, 60.0, 0.0, 47.0),
            sound(1, 60.0, 0.0, 30.0),
        );
        let mix: Vec<f32> = (0..HEARD).map(|i| a[i] + b[i] + c[i] / 4.0).collect();
        let mut heard = ear.read(&mix);
        heard.sort_by(|a, b| a.tape.total_cmp(&b.tape));
        let said: Vec<(usize, i64, i64)> = heard
            .iter()
            .map(|h| {
                (
                    h.voice,
                    h.tape.round() as i64,
                    (h.loud * 4.0).round() as i64,
                )
            })
            .collect();
        assert_eq!(said, [(0, 11, 4), (1, 30, 1), (0, 47, 4)]);
        assert!(ear.read(&[0.0; HEARD]).is_empty());
    }

    #[test]
    fn three_bytes_that_mean_a_start_are_kept_apart() {
        let mut b = Bits::default();
        for v in [0, 0, 1, 0, 0, 0, 0, 0] {
            b.put(v, 8);
        }
        assert_eq!(b.unit(0x41), [0x41, 0, 0, 3, 1, 0, 0, 3, 0, 0, 3, 0, 0x80]);
        let mut b = Bits::default();
        for v in [0, 1, 2, 7] {
            b.ue(v);
        }
        assert_eq!(b.unit(0), [0, 0b1010_0110, 0b0010_0010]);
    }
}
