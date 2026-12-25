//! Pictures with see-through parts as a video file ffmpeg and every editing program can lay over
//! another one: a QuickTime movie of PNG frames, each shown for as many frames as it is needed. One
//! caption that stays two seconds is one picture, not sixty.

use std::io::{self, Read, Seek, SeekFrom, Write};
use tiny_skia::Pixmap;

pub struct Film<W: Write + Seek> {
    out: W,
    width: u16,
    height: u16,
    /// Frames per second as a fraction.
    rate: (u32, u32),
    data_at: u64,
    at: u64,
    pictures: Vec<Shown>,
}

/// One picture of a film: where it lies in the file, how long it is, for how many frames it is shown, and
/// whether there is nothing on it.
#[derive(Clone, Copy, Debug)]
struct Shown {
    at: u64,
    size: u32,
    frames: u32,
    empty: bool,
}

/// A film that is written, and what a part of it is taken from.
#[derive(Clone, Debug)]
pub struct Strip {
    pub path: String,
    width: u32,
    height: u32,
    rate: (u32, u32),
    pictures: Vec<Shown>,
}

impl Strip {
    /// The frames from `from` to before `to` as a film of their own; false, and no film, where nothing is on any
    /// of them.
    pub fn part(&self, from: u64, to: u64, out: &str) -> io::Result<bool> {
        let (mut begins, mut wanted) = (0u64, vec![]);
        for p in &self.pictures {
            let ends = begins + p.frames as u64;
            let frames = ends.min(to).saturating_sub(begins.max(from));
            if frames > 0 {
                wanted.push((*p, frames as u32));
            }
            begins = ends;
        }
        if wanted.iter().all(|(p, _)| p.empty) {
            return Ok(false);
        }
        let mut all = std::fs::File::open(&self.path)?;
        // into the run's own folder: whoever asks for it names the finished film
        #[allow(clippy::disallowed_methods)]
        let to = io::BufWriter::new(std::fs::File::create(out)?);
        let mut film = Film::new(to, self.width, self.height, self.rate)?;
        for (p, frames) in wanted {
            let mut png = vec![0; p.size as usize];
            all.seek(SeekFrom::Start(p.at))?;
            all.read_exact(&mut png)?;
            film.add(&png, frames, p.empty)?;
        }
        film.finish()?;
        Ok(true)
    }
}

pub(crate) fn atom(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut a = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    a.extend(kind);
    a.extend(body);
    a
}

pub(crate) fn atoms(kind: &[u8; 4], inside: &[Vec<u8>]) -> Vec<u8> {
    atom(kind, &inside.concat())
}

/// 32-bit numbers, one after the other.
pub(crate) fn numbers(n: &[u32]) -> Vec<u8> {
    n.iter().flat_map(|v| v.to_be_bytes()).collect()
}

pub(crate) const UNTURNED: [u32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];

impl<W: Write + Seek> Film<W> {
    /// `rate`: the frame rate of the video this will lie over, as a fraction.
    pub fn new(mut out: W, width: u32, height: u32, rate: (u32, u32)) -> io::Result<Film<W>> {
        out.write_all(&atom(b"ftyp", b"qt  \0\0\x02\0qt  "))?;
        out.write_all(&atom(b"wide", &[]))?;
        let data_at = out.stream_position()?;
        out.write_all(b"\0\0\0\0mdat")?;
        Ok(Film {
            out,
            width: width as u16,
            height: height as u16,
            rate,
            data_at,
            at: data_at + 8,
            pictures: vec![],
        })
    }

    /// The next picture, shown for `frames` frames of the video under it.
    pub fn show(&mut self, picture: &Pixmap, frames: u32) -> io::Result<()> {
        if frames == 0 {
            return Ok(());
        }
        let mut png = vec![];
        {
            let mut e = png::Encoder::new(&mut png, self.width as u32, self.height as u32);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            e.set_compression(png::Compression::Fast);
            let mut w = e.write_header().map_err(io::Error::other)?;
            w.write_image_data(&picture.clone().take_demultiplied())
                .map_err(io::Error::other)?;
        }
        self.add(&png, frames, picture.data().iter().all(|b| *b == 0))
    }

    fn add(&mut self, png: &[u8], frames: u32, empty: bool) -> io::Result<()> {
        self.out.write_all(png)?;
        self.pictures.push(Shown {
            at: self.at,
            size: png.len() as u32,
            frames,
            empty,
        });
        self.at += png.len() as u64;
        Ok(())
    }

    /// Close the film, which lies at `path`, and have what its parts are taken from.
    pub fn strip(self, path: &str) -> io::Result<Strip> {
        let strip = Strip {
            path: path.into(),
            width: self.width as u32,
            height: self.height as u32,
            rate: self.rate,
            pictures: self.pictures.clone(),
        };
        self.finish()?;
        Ok(strip)
    }

    /// Frames shown so far.
    pub fn frames(&self) -> u64 {
        self.pictures.iter().map(|p| p.frames as u64).sum()
    }

    /// Write the index and close the file.
    pub fn finish(mut self) -> io::Result<W> {
        // ffmpeg shows the last picture of a film for a moment only, however long it is meant to stay: here it is
        // there once more, past the end
        if let Some(last) = self.pictures.last().copied() {
            self.pictures.push(Shown { frames: 1, ..last });
        }
        // the box's own size field holds 32 bits: past that its size goes into `wide`'s place
        let size = self.at - self.data_at;
        if size > u32::MAX as u64 {
            self.out.seek(SeekFrom::Start(self.data_at - 8))?;
            self.out.write_all(&[0, 0, 0, 1])?;
            self.out.write_all(b"mdat")?;
            self.out.write_all(&(size + 8).to_be_bytes())?;
        } else {
            self.out.seek(SeekFrom::Start(self.data_at))?;
            self.out.write_all(&(size as u32).to_be_bytes())?;
        }
        self.out.seek(SeekFrom::Start(self.at))?;
        let index = self.index();
        self.out.write_all(&index)?;
        self.out.flush()?;
        Ok(self.out)
    }

    fn index(&self) -> Vec<u8> {
        let (scale, each) = self.rate;
        let length = (self.frames() * each as u64) as u32;
        let (w, h) = (self.width as u32, self.height as u32);
        let mut movie = numbers(&[0, 0, 0, scale, length, 0x10000]);
        movie.extend([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        movie.extend(numbers(&UNTURNED));
        movie.extend(numbers(&[0, 0, 0, 0, 0, 0, 2]));
        let mut track = numbers(&[0x0f, 0, 0, 1, 0, length, 0, 0, 0, 0]);
        track.extend(numbers(&UNTURNED));
        track.extend(numbers(&[w << 16, h << 16]));
        let mut media = numbers(&[0, 0, 0, scale, length]);
        media.extend([0x7f, 0xff, 0, 0]);
        let handler = |class: &[u8; 4], kind: &[u8; 4]| {
            let mut b = vec![0, 0, 0, 0];
            b.extend(class);
            b.extend(kind);
            b.extend([0; 13]);
            atom(b"hdlr", &b)
        };
        let mut picture = vec![0, 0, 0, 0, 0, 0, 0, 1];
        picture.extend(numbers(&[0, 0, 0, 512]));
        picture.extend(self.width.to_be_bytes());
        picture.extend(self.height.to_be_bytes());
        picture.extend(numbers(&[0x48_0000, 0x48_0000, 0]));
        picture.extend([0, 1, 3]);
        picture.extend(b"PNG");
        picture.extend([0; 28]);
        picture.extend([0, 32, 0xff, 0xff]);
        let mut described = numbers(&[0, 1]);
        described.extend(atom(b"png ", &picture));
        let mut times: Vec<(u32, u32)> = vec![];
        for p in &self.pictures {
            match times.last_mut() {
                Some((n, d)) if *d == p.frames * each => *n += 1,
                _ => times.push((1, p.frames * each)),
            }
        }
        let n = self.pictures.len() as u32;
        let mut stts = numbers(&[0, times.len() as u32]);
        stts.extend(times.iter().flat_map(|(n, d)| numbers(&[*n, *d])));
        let mut sizes = numbers(&[0, 0, n]);
        sizes.extend(self.pictures.iter().flat_map(|p| p.size.to_be_bytes()));
        let mut places = numbers(&[0, n]);
        places.extend(self.pictures.iter().flat_map(|p| p.at.to_be_bytes()));
        let table = atoms(
            b"stbl",
            &[
                atom(b"stsd", &described),
                atom(b"stts", &stts),
                atom(b"stsc", &numbers(&[0, 1, 1, 1, 1])),
                atom(b"stsz", &sizes),
                atom(b"co64", &places),
            ],
        );
        let mut reference = numbers(&[0, 1]);
        reference.extend(atom(b"alis", &[0, 0, 0, 1]));
        let info = atoms(
            b"minf",
            &[
                atom(b"vmhd", &[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]),
                handler(b"dhlr", b"alis"),
                atoms(b"dinf", &[atom(b"dref", &reference)]),
                table,
            ],
        );
        let media = atoms(
            b"mdia",
            &[atom(b"mdhd", &media), handler(b"mhlr", b"vide"), info],
        );
        atoms(
            b"moov",
            &[
                atom(b"mvhd", &movie),
                atoms(b"trak", &[atom(b"tkhd", &track), media]),
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn a_part_has_the_pictures_of_its_frames() {
        let at = std::env::temp_dir().join(format!("ffskill-strip-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        let name = |n: &str| at.join(n).to_string_lossy().to_string();
        #[allow(clippy::disallowed_methods)]
        let file = std::fs::File::create(name("all.mov")).unwrap();
        let mut f = Film::new(file, 16, 8, (30, 1)).unwrap();
        let mut p = Pixmap::new(16, 8).unwrap();
        f.show(&p, 10).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        f.show(&p, 20).unwrap();
        let s = f.strip(&name("all.mov")).unwrap();
        assert!(!s.part(0, 10, &name("none.mov")).unwrap());
        assert!(!at.join("none.mov").exists());
        // the same pictures for the same time are the same file, wherever they are taken from
        assert!(s.part(12, 22, &name("a.mov")).unwrap());
        assert!(s.part(15, 25, &name("b.mov")).unwrap());
        assert!(s.part(5, 15, &name("c.mov")).unwrap());
        let read = |n: &str| std::fs::read(name(n)).unwrap();
        assert_eq!(read("a.mov"), read("b.mov"));
        assert_ne!(read("a.mov"), read("c.mov"));
        std::fs::remove_dir_all(at).unwrap();
    }

    #[test]
    fn the_index_points_at_every_picture() {
        let mut f = Film::new(Cursor::new(vec![]), 16, 8, (30000, 1001)).unwrap();
        let mut p = Pixmap::new(16, 8).unwrap();
        f.show(&p, 3).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 128));
        f.show(&p, 0).unwrap();
        f.show(&p, 5).unwrap();
        assert_eq!(f.frames(), 8);
        let places: Vec<(u64, u32)> = f.pictures.iter().map(|p| (p.at, p.size)).collect();
        let file = f.finish().unwrap().into_inner();
        assert_eq!(places.len(), 2);
        for (at, size) in places {
            let png = &file[at as usize..at as usize + size as usize];
            let back = Pixmap::decode_png(png).unwrap();
            assert_eq!((back.width(), back.height()), (16, 8));
        }
        // the boxes fill the file exactly
        let (mut at, mut kinds) = (0, vec![]);
        while at < file.len() {
            let n = u32::from_be_bytes(file[at..at + 4].try_into().unwrap()) as usize;
            kinds.push(String::from_utf8_lossy(&file[at + 4..at + 8]).to_string());
            at += n;
        }
        assert_eq!(
            (at, kinds.join(" ")),
            (file.len(), "ftyp wide mdat moov".to_string())
        );
    }
}
