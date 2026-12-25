//! Films one behind the other as one film, without encoding anything: the pictures are taken over as they lie in
//! the files, and one index is written for all of them. ffmpeg can do that too, but it works out anew when each
//! picture is shown, and at a join it may be one picture off. Here every picture is exactly where it was made
//! for. Only for films this program had ffmpeg make with the same options: one video track, a steady rate.

use crate::film::{atom, numbers};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

fn number(b: &[u8], at: usize) -> io::Result<u32> {
    let four = b.get(at..at + 4).and_then(|b| b.try_into().ok());
    four.map(u32::from_be_bytes)
        .ok_or_else(|| bad("a box ends too soon"))
}

/// The boxes that lie in `b`, each with its kind and what is in it.
fn boxes(b: &[u8]) -> io::Result<Vec<([u8; 4], &[u8])>> {
    let (mut all, mut at) = (vec![], 0);
    while at + 8 <= b.len() {
        let size = number(b, at)? as usize;
        let kind = [b[at + 4], b[at + 5], b[at + 6], b[at + 7]];
        let inside = b
            .get(at + 8..at + size.max(8))
            .ok_or_else(|| bad("a box is longer than the file"))?;
        all.push((kind, inside));
        at += size.max(8);
    }
    Ok(all)
}

fn find<'a>(b: &'a [u8], path: &[&[u8; 4]]) -> io::Result<&'a [u8]> {
    let mut here = b;
    for kind in path {
        let inside = boxes(here)?.into_iter().find(|x| x.0 == **kind);
        here = inside
            .map(|x| x.1)
            .ok_or_else(|| bad(&format!("there is no {}", String::from_utf8_lossy(*kind))))?;
    }
    Ok(here)
}

/// Pairs of numbers behind a count, as most tables are.
fn pairs(b: &[u8]) -> io::Result<Vec<(u32, u32)>> {
    let n = number(b, 4)? as usize;
    (0..n)
        .map(|i| Ok((number(b, 8 + 8 * i)?, number(b, 12 + 8 * i)?)))
        .collect()
}

/// One film: its index as it is, and what the pictures need to be found and shown.
struct Part {
    file: File,
    index: Vec<u8>,
    /// Where each picture lies, and how long it is.
    lies: Vec<(u64, u32)>,
    /// Ticks one is shown for.
    each: u32,
    /// How much later than it is read a picture is shown: so many in a row, so many ticks.
    later: Vec<(u32, u32)>,
    keys: Vec<u32>,
}

const TABLE: [&[u8; 4]; 4] = [b"trak", b"mdia", b"minf", b"stbl"];

fn open(path: &str) -> io::Result<Part> {
    let mut file = File::open(path)?;
    let end = file.metadata()?.len();
    let (mut at, mut index) = (0u64, None);
    while at + 8 <= end {
        file.seek(SeekFrom::Start(at))?;
        let mut head = [0u8; 16];
        let n = (end - at).min(16) as usize;
        file.read_exact(&mut head[..n])?;
        let size = match number(&head, 0)? {
            0 => end - at,
            1 => u64::from_be_bytes(head[8..16].try_into().unwrap_or_default()),
            s => s as u64,
        };
        if &head[4..8] == b"moov" {
            let mut all = vec![0u8; (size - 8) as usize];
            file.seek(SeekFrom::Start(at + 8))?;
            file.read_exact(&mut all)?;
            index = Some(all);
        }
        at += size.max(8);
    }
    let index = index.ok_or_else(|| bad("the file has no index"))?;
    if boxes(&index)?.iter().filter(|b| &b.0 == b"trak").count() != 1 {
        return Err(bad("there is more than one track in it"));
    }
    let table = find(&index, &TABLE)?;
    let sizes = find(table, &[b"stsz"])?;
    let (one, n) = (number(sizes, 4)?, number(sizes, 8)? as usize);
    let size = |i: usize| {
        if one > 0 {
            Ok(one)
        } else {
            number(sizes, 12 + 4 * i)
        }
    };
    let long = find(table, &[b"co64"]).is_ok();
    let places = find(table, &[if long { b"co64" } else { b"stco" }])?;
    let place = |i: usize| -> io::Result<u64> {
        match long {
            true => {
                Ok((number(places, 8 + 8 * i)? as u64) << 32 | number(places, 12 + 8 * i)? as u64)
            }
            false => Ok(number(places, 8 + 4 * i)? as u64),
        }
    };
    // so many pictures in each chunk, from this chunk on
    let held = find(table, &[b"stsc"])?;
    let runs: Vec<(u32, u32)> = (0..number(held, 4)? as usize)
        .map(|i| Ok((number(held, 8 + 12 * i)?, number(held, 12 + 12 * i)?)))
        .collect::<io::Result<_>>()?;
    let mut lies = Vec::with_capacity(n);
    for c in 0..number(places, 4)? {
        let many = runs.iter().rfind(|r| r.0 <= c + 1).map_or(0, |r| r.1);
        let mut at = place(c as usize)?;
        for _ in 0..many {
            if lies.len() == n {
                break;
            }
            let s = size(lies.len())?;
            lies.push((at, s));
            at += s as u64;
        }
    }
    let times = pairs(find(table, &[b"stts"])?)?;
    let [(many, each)] = times[..] else {
        return Err(bad("its pictures are not shown for the same time"));
    };
    if many as usize != n || lies.len() != n {
        return Err(bad("its tables do not agree"));
    }
    let later = match find(table, &[b"ctts"]) {
        Ok(b) => pairs(b)?,
        Err(_) => vec![(n as u32, 0)],
    };
    let keys = match find(table, &[b"stss"]) {
        Ok(b) => (0..number(b, 4)? as usize)
            .map(|i| number(b, 8 + 4 * i))
            .collect::<io::Result<_>>()?,
        Err(_) => (1..=n as u32).collect(),
    };
    Ok(Part {
        file,
        index,
        lies,
        each,
        later,
        keys,
    })
}

/// What becomes of a box: another one, nothing at all, or `None` where it stays as it is.
type Changed = io::Result<Option<Vec<u8>>>;

/// A box with some of those in it replaced.
fn with(b: &[u8], change: &dyn Fn(&[u8; 4], &[u8]) -> Changed) -> io::Result<Vec<u8>> {
    let mut out = vec![];
    for (kind, inside) in boxes(b)? {
        match change(&kind, inside)? {
            Some(new) => out.extend(new),
            None => out.extend(atom(&kind, inside)),
        }
    }
    Ok(out)
}

/// A header of version 0 with another length: `at` says where in it that stands.
fn lasting(b: &[u8], at: usize, long: u32) -> io::Result<Vec<u8>> {
    if b.first() != Some(&0) {
        return Err(bad("a header of another kind"));
    }
    let mut out = b.to_vec();
    out.get_mut(at..at + 4)
        .ok_or_else(|| bad("a header ends too soon"))?
        .copy_from_slice(&long.to_be_bytes());
    Ok(out)
}

/// How the pictures are written: everything the decoder is told, without the rate that was measured, which is
/// another one for every film.
fn described(p: &Part) -> io::Result<Vec<u8>> {
    const FIELDS: usize = 78;
    let all = find(find(&p.index, &TABLE)?, &[b"stsd"])?;
    let head = all
        .get(..8)
        .ok_or_else(|| bad("nothing says how it is written"))?;
    let mut out = head.to_vec();
    for (kind, inside) in boxes(&all[8..])? {
        let fields = inside
            .get(..FIELDS)
            .ok_or_else(|| bad("its pictures are not described"))?;
        let mut one = fields.to_vec();
        for (kind, inside) in boxes(&inside[FIELDS..])? {
            if &kind != b"btrt" {
                one.extend(atom(&kind, inside));
            }
        }
        out.extend(atom(&kind, &one));
    }
    Ok(out)
}

/// Put the films into one, and say how many pictures it has.
pub fn splice(parts: &[String], to: &str) -> io::Result<u64> {
    let mut all = parts
        .iter()
        .map(|p| open(p))
        .collect::<io::Result<Vec<_>>>()?;
    let first = all
        .first()
        .ok_or_else(|| bad("there is nothing to put together"))?;
    // where in its first picture's time a film begins: later when pictures are not written in their order
    let begins =
        |p: &Part| find(&p.index, &[b"trak", b"edts", b"elst"]).and_then(|e| number(e, 12));
    let (own, each, start) = (described(first)?, first.each, begins(first).ok());
    for p in &all {
        if described(p)? != own || p.each != each || begins(p).ok() != start {
            return Err(bad("the films are not made alike"));
        }
    }
    // into the run's own folder: whoever asks for it names the finished film
    #[allow(clippy::disallowed_methods)]
    let mut out = io::BufWriter::new(File::create(to)?);
    out.write_all(&atom(b"ftyp", b"isom\0\0\x02\0isomiso2avc1mp41"))?;
    let start = out.stream_position()?;
    out.write_all(&[0, 0, 0, 1])?;
    out.write_all(b"mdat\0\0\0\0\0\0\0\0")?;
    let mut at = start + 16;
    let (mut sizes, mut places, mut held) = (vec![], vec![], vec![]);
    let (mut later, mut keys): (Vec<(u32, u32)>, Vec<u32>) = (vec![], vec![]);
    for (k, p) in all.iter_mut().enumerate() {
        places.push(at);
        held.extend([k as u32 + 1, p.lies.len() as u32, 1]);
        keys.extend(p.keys.iter().map(|k| k + sizes.len() as u32));
        for (from, size) in &p.lies {
            p.file.seek(SeekFrom::Start(*from))?;
            io::copy(&mut (&p.file).take(*size as u64), &mut out)?;
            sizes.push(*size);
            at += *size as u64;
        }
        for l in &p.later {
            match later.last_mut() {
                Some(o) if o.1 == l.1 => o.0 += l.0,
                _ => later.push(*l),
            }
        }
    }
    out.seek(SeekFrom::Start(start + 8))?;
    out.write_all(&(at - start).to_be_bytes())?;
    out.seek(SeekFrom::Start(at))?;
    let first = &all[0];
    let clock = number(find(&first.index, &[b"trak", b"mdia", b"mdhd"])?, 12)?;
    let film = number(find(&first.index, &[b"mvhd"])?, 12)?;
    let long = sizes.len() as u64 * each as u64;
    let shown = ((long as f64 / clock as f64) * film as f64).round() as u32;
    let n = sizes.len() as u32;
    let list = |head: &[u32], rest: Vec<u32>| numbers(&[head, &rest].concat());
    let flat = |p: &[(u32, u32)]| p.iter().flat_map(|(a, b)| [*a, *b]).collect::<Vec<u32>>();
    let table = |kind: &[u8; 4], _: &[u8]| -> Changed {
        Ok(match kind {
            b"stsd" => Some(atom(kind, &own)),
            b"stts" => Some(atom(kind, &numbers(&[0, 1, n, each]))),
            b"ctts" => Some(atom(kind, &list(&[0, later.len() as u32], flat(&later)))),
            b"stss" => Some(atom(kind, &list(&[0, keys.len() as u32], keys.clone()))),
            b"stsz" => Some(atom(kind, &list(&[0, 0, n], sizes.clone()))),
            b"stsc" => Some(atom(kind, &list(&[0, held.len() as u32 / 3], held.clone()))),
            b"stco" | b"co64" => {
                let mut b = numbers(&[0, places.len() as u32]);
                b.extend(places.iter().flat_map(|p| p.to_be_bytes()));
                Some(atom(b"co64", &b))
            }
            // which pictures belong together: worked out for one film, and nothing needs it
            b"sgpd" | b"sbgp" | b"sdtp" => Some(vec![]),
            _ => None,
        })
    };
    let inner = |kind: &[u8; 4], b: &[u8]| -> Changed {
        Ok(match kind {
            b"stbl" => Some(atom(kind, &with(b, &table)?)),
            _ => None,
        })
    };
    let media = |kind: &[u8; 4], b: &[u8]| -> Changed {
        Ok(match kind {
            b"mdhd" => Some(atom(kind, &lasting(b, 16, long as u32)?)),
            b"minf" => Some(atom(kind, &with(b, &inner)?)),
            _ => None,
        })
    };
    let edits = |kind: &[u8; 4], b: &[u8]| -> Changed {
        Ok(match kind {
            b"elst" => Some(atom(kind, &lasting(b, 8, shown)?)),
            _ => None,
        })
    };
    let track = |kind: &[u8; 4], b: &[u8]| -> Changed {
        Ok(match kind {
            b"tkhd" => Some(atom(kind, &lasting(b, 20, shown)?)),
            b"edts" => Some(atom(kind, &with(b, &edits)?)),
            b"mdia" => Some(atom(kind, &with(b, &media)?)),
            _ => None,
        })
    };
    let movie = |kind: &[u8; 4], b: &[u8]| -> Changed {
        Ok(match kind {
            b"mvhd" => Some(atom(kind, &lasting(b, 16, shown)?)),
            b"trak" => Some(atom(kind, &with(b, &track)?)),
            _ => Some(vec![]),
        })
    };
    let index = with(&first.index, &movie)?;
    out.write_all(&atom(b"moov", &index))?;
    out.flush()?;
    Ok(n as u64)
}
