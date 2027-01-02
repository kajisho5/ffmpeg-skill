//! The one door every file goes through. A file somebody asked for is written whole under a hidden name beside
//! its place and takes its own name last, so that nobody ever finds half of one; a file of the run's own goes
//! into a folder of the run's own. clippy.toml refuses the ways around this in the rest of the program.
#![allow(clippy::disallowed_methods)]

use crate::os::{new_file, path_join, text_mode};
use crate::runner::{basename, dirname, ext_of, no_room, realpath};
use crate::state::{DieOpts, die_with};
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::sync::Mutex;

/// `from`, which is whole, takes the name `to`: at once, or across filesystems as a copy beside it that does.
pub fn put(from: &str, to: &str) -> io::Result<()> {
    let first = match std::fs::rename(from, to) {
        Ok(()) => return Ok(()),
        Err(e) => e,
    };
    if !Path::new(from).is_file() || Path::new(to).is_dir() {
        return Err(first);
    }
    copy(from, to)?;
    // the whole file is at `to` now, and a name left over at `from` does not take that back
    let _ = std::fs::remove_file(from);
    Ok(())
}

/// The bytes of `from` at `to`, whole. Not its mode: `to` is a new file of this run.
pub fn copy(from: &str, to: &str) -> io::Result<()> {
    let mut read = File::open(from)?;
    whole(to, |f| io::copy(&mut read, f).map(drop))
}

/// The part of a hidden name that says whose it is. A name may be 255 bytes long, and a hidden one says more than
/// the one it stands for: of a long one the beginning, and a word for the whole of it.
pub fn hidden_stem(stem: &str) -> String {
    const MOST: usize = 190;
    if stem.len() <= MOST {
        return stem.into();
    }
    let mut to = MOST - 17;
    while !stem.is_char_boundary(to) {
        to -= 1;
    }
    let word = crate::py::sha256_hex(stem.as_bytes());
    format!("{}-{}", &stem[..to], &word[..16])
}

/// An empty file beside `to` under a hidden name of this run, with its extension; what went wrong with the name
/// that was tried.
pub fn reserve(to: &str, tag: Option<&str>) -> Result<String, (String, io::Error)> {
    let (d, base) = (dirname(to), basename(to));
    let ext = ext_of(&base);
    let stem = hidden_stem(&base[..base.len() - ext.len()]);
    let tag = tag.map_or(String::new(), |t| format!("{t}-"));
    let mut n = 1;
    loop {
        let more = if n > 1 {
            format!("-{n}")
        } else {
            String::new()
        };
        let name = format!(".{stem}.ffskill-{tag}{}{more}{ext}", std::process::id());
        let path = path_join(&d, &name);
        let mut o = std::fs::OpenOptions::new();
        match new_file(o.write(true).create_new(true), 0o666, false).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err((path, e)),
        }
    }
}

/// An empty file where none is.
pub fn empty(path: &str) -> io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    new_file(o.write(true).create_new(true), 0o666, false)
        .open(path)
        .map(drop)
}

/// Write `to`, and give it its name when `make` is through.
pub fn whole(to: &str, make: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    if Path::new(to).is_dir() {
        return Err(io::Error::from(io::ErrorKind::IsADirectory));
    }
    let hidden = reserve(to, None).map_err(|e| e.1)?;
    let done = File::create(&hidden)
        .and_then(|mut f| make(&mut f))
        .and_then(|()| std::fs::rename(&hidden, to));
    if done.is_err() {
        let _ = std::fs::remove_file(&hidden);
    }
    done
}

pub fn whole_bytes(to: &str, bytes: &[u8]) -> io::Result<()> {
    whole(to, |f| f.write_all(bytes))
}

pub fn whole_text(to: &str, text: &str) -> io::Result<()> {
    whole_bytes(to, text_mode(text).as_bytes())
}

/// `from` takes the place of a text that is there already: where that is a link the file it leads to, and who may
/// read it stays as it was.
pub fn renew(from: &str, to: &str) -> io::Result<()> {
    let to = realpath(to);
    if let Ok(m) = std::fs::metadata(&to) {
        let _ = std::fs::set_permissions(from, m.permissions());
    }
    put(from, &to)
}

/// These bytes under the first of `names` nobody has, also when another run is looking for one: that name.
pub fn first_free(names: impl Iterator<Item = String>, bytes: &[u8]) -> io::Result<String> {
    let mut names = names.peekable();
    let about = names.peek().cloned().unwrap_or_default();
    let hidden = reserve(&about, None).map_err(|e| e.1)?;
    let taken = |x: &io::Error| x.kind() == io::ErrorKind::AlreadyExists;
    let place = |name: &str| match put_new(&hidden, name) {
        Err(x) if !taken(&x) => {
            // no hard links here: the name is taken empty, and the file put over it
            File::options().write(true).create_new(true).open(name)?;
            put(&hidden, name).inspect_err(|_| {
                let _ = std::fs::remove_file(name);
            })
        }
        done => done,
    };
    let mut done = std::fs::write(&hidden, bytes).map(|()| about);
    if done.is_ok() {
        done = Err(io::Error::from(io::ErrorKind::AlreadyExists));
        for name in names {
            done = place(&name).map(|()| name);
            if !done.as_ref().is_err_and(taken) {
                break;
            }
        }
    }
    let _ = std::fs::remove_file(&hidden);
    done
}

/// `from` as `to`, unless something came to be there.
pub fn put_new(from: &str, to: &str) -> io::Result<()> {
    std::fs::hard_link(from, to)
}

/// `from` as `to` as well, without its bytes twice where the filesystem can.
pub fn share(from: &str, to: &str) -> io::Result<()> {
    std::fs::hard_link(from, to).or_else(|_| copy(from, to))
}

/// Say that a file is as old as `time`, where that can be said; not a byte of it changes.
pub fn dated(path: &Path, time: std::time::SystemTime) {
    if let Ok(f) = File::options().append(true).open(path) {
        let _ = f.set_modified(time);
    }
}

/// The folders this run made for itself, wherever they are.
static OWN: Mutex<Vec<String>> = Mutex::new(vec![]);

pub fn own_folder(path: &str) {
    let full = crate::runner::abspath(path);
    OWN.lock().unwrap_or_else(|e| e.into_inner()).push(full);
}

/// The folder of the run's own that `path` lies in.
pub(crate) fn folder_of(path: &str) -> Option<String> {
    let folders = OWN.lock().unwrap_or_else(|e| e.into_inner());
    let found = folders.iter().find(|d| Path::new(path).starts_with(d))?;
    Some(Path::new(found).to_string_lossy().into_owned())
}

/// A file nobody but this run looks for: in a folder of its own, or under a hidden name of its own.
pub(crate) fn is_own(path: &str) -> bool {
    let full = crate::runner::abspath(path);
    let folders = OWN.lock().unwrap_or_else(|e| e.into_inner());
    folders.iter().any(|d| Path::new(&full).starts_with(d))
        || full.contains("ffskill")
        || full.starts_with(&crate::os::temp_root())
        || realpath(&full).starts_with(&realpath(&crate::os::temp_root()))
        || crate::cache::folder().is_some_and(|c| Path::new(&full).starts_with(c))
}

/// A file of the run's own, to be written bit by bit.
pub fn own_file(path: &str) -> io::Result<File> {
    debug_assert!(
        is_own(path),
        "{path} is no file of the run's own: files::whole writes it"
    );
    File::create(path)
}

pub fn own(path: &str, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    own_file(path)?.write_all(bytes.as_ref())
}

/// A text ffmpeg is to read. Without it the run cannot go on.
pub fn own_text(path: &str, text: impl AsRef<str>) {
    own(path, text_mode(text.as_ref())).unwrap_or_else(|e| no_room(&e));
}

/// The end of a run whose finished file cannot take its name.
pub fn not_placed(to: &str, e: &io::Error) -> ! {
    let why = crate::os::strerror(e);
    die_with(
        "output",
        format!("could not write {to}: {why}"),
        DieOpts::default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_has_its_name_when_it_is_whole() {
        let d = crate::os::mkdtemp(&crate::os::temp_root(), "ffskill-files-").unwrap();
        let at = |n: &str| format!("{d}/{n}");
        let names = || {
            let all = std::fs::read_dir(&d).unwrap().flatten();
            let mut all: Vec<_> = all.map(|e| e.file_name().into_string().unwrap()).collect();
            all.sort();
            all
        };
        whole_text(&at("a.txt"), "one").unwrap();
        // what goes wrong on the way leaves the old one, and nothing beside it
        let half = whole(&at("a.txt"), |f| {
            f.write_all(b"tw")?;
            assert_eq!(std::fs::read(at("a.txt")).unwrap(), b"one");
            Err(io::Error::other("full"))
        });
        assert!(half.is_err());
        assert_eq!(
            (std::fs::read(at("a.txt")).unwrap(), names()),
            (b"one".to_vec(), vec!["a.txt".to_string()])
        );
        own(&at("b.txt"), "two").unwrap();
        put(&at("b.txt"), &at("a.txt")).unwrap();
        assert_eq!(
            (std::fs::read(at("a.txt")).unwrap(), names()),
            (b"two".to_vec(), vec!["a.txt".to_string()])
        );
        std::fs::create_dir(at("folder")).unwrap();
        assert!(
            whole_text(&at("folder"), "x").is_err() && put(&at("a.txt"), &at("folder")).is_err()
        );
        assert!(put_new(&at("a.txt"), &at("a.txt")).is_err());
        copy(&at("a.txt"), &at("c.txt")).unwrap();
        share(&at("a.txt"), &at("d.txt")).unwrap();
        assert_eq!(names(), ["a.txt", "c.txt", "d.txt", "folder"]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
