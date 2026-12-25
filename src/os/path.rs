//! The path rules of both kinds of system (os.path and pathlib, as text), compiled everywhere so
//! the Windows ones are tested on Linux, and the functions the tools call, which use this
//! system's.

use super::WINDOWS;

/// The path rules of one system: os.path (posixpath, ntpath) and pathlib, as text.
#[derive(Clone, Copy, PartialEq)]
pub enum Rules {
    Posix,
    Nt,
}

/// This system's rules.
pub const HERE: Rules = if WINDOWS { Rules::Nt } else { Rules::Posix };

impl Rules {
    pub fn sep(self) -> char {
        match self {
            Rules::Posix => '/',
            Rules::Nt => '\\',
        }
    }

    pub fn is_sep(self, c: char) -> bool {
        c == '/' || (self == Rules::Nt && c == '\\')
    }

    /// The path with this system's own separator only.
    fn own(self, p: &str) -> String {
        match self {
            Rules::Posix => p.to_string(),
            Rules::Nt => p.replace('/', "\\"),
        }
    }

    /// os.path.splitdrive(p): `C:` or `\\host\share`, and the rest.
    pub fn splitdrive(self, p: &str) -> (&str, &str) {
        if self == Rules::Posix {
            return ("", p);
        }
        let b = self.own(p).into_bytes();
        let find = |from: usize| {
            b.get(from..)
                .and_then(|r| r.iter().position(|c| *c == b'\\'))
                .map(|i| from + i)
        };
        if b.starts_with(b"\\\\") {
            let unc = b.len() >= 8 && b[..8].eq_ignore_ascii_case(b"\\\\?\\UNC\\");
            let end = find(if unc { 8 } else { 2 }).and_then(|i| find(i + 1));
            return p.split_at(end.unwrap_or(p.len()));
        }
        match p.char_indices().nth(1) {
            Some((i, ':')) => p.split_at(i + 1),
            _ => ("", p),
        }
    }

    /// os.path.isabs(p)
    pub fn isabs(self, p: &str) -> bool {
        match self {
            Rules::Posix => p.starts_with('/'),
            Rules::Nt => {
                let c: Vec<char> = p.chars().take(3).collect();
                let sep = |i: usize| c.get(i).is_some_and(|c| self.is_sep(*c));
                sep(0) || (c.get(1) == Some(&':') && sep(2))
            }
        }
    }

    /// os.path.split(p)
    pub fn split(self, p: &str) -> (String, &str) {
        let (drive, rest) = self.splitdrive(p);
        let at = rest.rfind(|c| self.is_sep(c)).map_or(0, |i| i + 1);
        let (head, tail) = rest.split_at(at);
        let bare = head.trim_end_matches(|c| self.is_sep(c));
        let head = if bare.is_empty() { head } else { bare };
        (format!("{drive}{head}"), tail)
    }

    /// os.path.splitext(p)[1]: ".mp4", or "" (the leading dots of a name are not an extension).
    pub fn ext(self, p: &str) -> &str {
        let name = p.rsplit(|c| self.is_sep(c)).next().unwrap_or(p);
        let bare = name.trim_start_matches('.');
        bare.rfind('.').map_or("", |i| &bare[i..])
    }

    /// os.path.join(a, b)
    pub fn join(self, a: &str, b: &str) -> String {
        if self == Rules::Posix {
            return if b.starts_with('/') {
                b.to_string()
            } else if a.is_empty() || a.ends_with('/') {
                format!("{a}{b}")
            } else {
                format!("{a}/{b}")
            };
        }
        let sep = |c: char| self.is_sep(c);
        let ((mut drive, path), (b_drive, b_path)) = (self.splitdrive(a), self.splitdrive(b));
        let mut path = path.to_string();
        if b_path.starts_with(sep) {
            if !b_drive.is_empty() || drive.is_empty() {
                drive = b_drive;
            }
            path = b_path.to_string();
        } else if !b_drive.is_empty() && b_drive.to_lowercase() != drive.to_lowercase() {
            (drive, path) = (b_drive, b_path.to_string());
        } else {
            if !b_drive.is_empty() {
                drive = b_drive;
            }
            if !path.is_empty() && !path.ends_with(sep) {
                path.push('\\');
            }
            path.push_str(b_path);
        }
        if !path.is_empty() && !path.starts_with(sep) && !drive.is_empty() && !drive.ends_with(':')
        {
            return format!("{drive}\\{path}");
        }
        format!("{drive}{path}")
    }

    /// os.path.normpath(p)
    pub fn normpath(self, p: &str) -> String {
        let p = self.own(p);
        let sep = self.sep();
        let (drive, rest) = self.splitdrive(&p);
        let bare = rest.trim_start_matches(sep);
        let slashes = rest.len() - bare.len();
        // POSIX keeps exactly two leading slashes as they are
        let root = match slashes {
            0 => String::new(),
            2 if self == Rules::Posix => "//".into(),
            _ => sep.to_string(),
        };
        let mut parts: Vec<&str> = vec![];
        for c in bare.split(sep) {
            match c {
                "" | "." => {}
                ".." => match parts.last() {
                    Some(l) if *l != ".." => {
                        parts.pop();
                    }
                    None if !root.is_empty() => {}
                    _ => parts.push(c),
                },
                c => parts.push(c),
            }
        }
        let out = format!("{drive}{root}{}", parts.join(&sep.to_string()));
        if out.is_empty() { ".".into() } else { out }
    }

    /// PurePath(p): its drive and root ("" of a relative path) and its parts, empty and "." ones
    /// dropped as pathlib drops them.
    pub fn parts(self, p: &str) -> (String, Vec<String>) {
        let p = self.own(p);
        let (drive, root, rest) = match self {
            Rules::Posix => {
                let bare = p.trim_start_matches('/');
                let root = match p.len() - bare.len() {
                    0 => "",
                    2 => "//",
                    _ => "/",
                };
                (String::new(), root, bare)
            }
            Rules::Nt => nt_root(&p),
        };
        let parts = rest
            .split(self.sep())
            .filter(|s| !s.is_empty() && *s != ".")
            .map(String::from)
            .collect();
        (format!("{drive}{root}"), parts)
    }

    fn unparts(self, anchor: &str, parts: &[String]) -> String {
        let out = format!("{anchor}{}", parts.join(&self.sep().to_string()));
        if out.is_empty() { ".".into() } else { out }
    }

    /// str(PurePath(p))
    pub fn path_str(self, p: &str) -> String {
        let (anchor, parts) = self.parts(p);
        self.unparts(&anchor, &parts)
    }

    /// PurePath(p).name
    pub fn name(self, p: &str) -> String {
        self.parts(p).1.pop().unwrap_or_default()
    }

    /// str(PurePath(p).parent)
    pub fn parent(self, p: &str) -> String {
        let (anchor, mut parts) = self.parts(p);
        parts.pop();
        self.unparts(&anchor, &parts)
    }

    /// str(PurePath(p).with_name(name))
    pub fn with_name(self, p: &str, name: &str) -> String {
        let (anchor, mut parts) = self.parts(p);
        parts.pop();
        parts.push(name.to_string());
        self.unparts(&anchor, &parts)
    }

    /// str(PurePath(a) / b)
    pub fn child(self, a: &str, b: &str) -> String {
        let ((anchor, mut parts), (own, more)) = (self.parts(a), self.parts(b));
        if own.is_empty() {
            parts.extend(more);
            return self.unparts(&anchor, &parts);
        }
        self.path_str(&self.join(a, b))
    }

    /// decision.escape_filter_path(): a path as a filter's option value, through both of
    /// ffmpeg's parses.
    pub fn filter_path(self, path: &str) -> String {
        let p = self.path_str(path);
        // On Windows a backslash is a separator, which ffmpeg takes as `/`; on POSIX it is a
        // character of the name.
        let mut p = match self {
            Rules::Nt => p.replace('\\', "/"),
            Rules::Posix => p.replace('\\', "\\\\\\\\"),
        };
        // a relative `a:b.srt` is a file, not protocol `a`; a drive's colon is no scheme
        let (anchor, _) = self.parts(&p);
        let drive = anchor.contains(':');
        if p.split('/').next().unwrap_or("").contains(':') && !self.absolute(&p) && !drive {
            p = format!("./{p}");
        }
        p = p.replace(':', "\\\\:");
        p = p.replace('\'', "\\\\\\'");
        for ch in [',', ';', '[', ']'] {
            p = p.replace(ch, &format!("\\{ch}"));
        }
        // the graph parser trims a blank at either end unless both passes keep it
        let kept = |s: &str| s.chars().map(|c| format!("\\\\{c}")).collect::<String>();
        let lead = p.len() - p.trim_start().len();
        let trail = p.trim_end().len();
        let body = p.get(lead..trail).unwrap_or("");
        format!("{}{body}{}", kept(&p[..lead]), kept(&p[trail..]))
    }

    /// PurePath(p).as_uri() of an absolute path: file:///C:/a%20b for a path on a drive.
    pub fn uri(self, p: &str) -> String {
        let p = self.path_str(p);
        let quoted = |p: &str| -> String {
            p.bytes()
                .map(|b| match b {
                    b if b.is_ascii_alphanumeric() || b"_.-~/".contains(&b) => (b as char).into(),
                    b => format!("%{b:02X}"),
                })
                .collect()
        };
        if self == Rules::Posix {
            return format!("file://{}", quoted(&p));
        }
        let p = p.replace('\\', "/");
        match p.split_once(':') {
            Some((drive, rest)) if drive.len() == 1 => {
                format!("file:///{drive}:/{}", quoted(rest.trim_start_matches('/')))
            }
            _ => format!("file:{}", quoted(&p)),
        }
    }

    /// PurePath(p).is_absolute(): on Windows a drive and a root.
    pub fn absolute(self, p: &str) -> bool {
        match self {
            Rules::Posix => p.starts_with('/'),
            Rules::Nt => {
                let p = self.own(p);
                let (drive, root, _) = nt_root(&p);
                !drive.is_empty() && !root.is_empty()
            }
        }
    }

    /// A value ffmpeg opens through a protocol by its scheme: two letters or more on Windows,
    /// where one is a drive.
    pub fn has_scheme(self, v: &str) -> bool {
        let Some((scheme, _)) = v.split_once(':') else {
            return false;
        };
        let least = if self == Rules::Nt { 2 } else { 1 };
        scheme.len() >= least
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    }
}

/// pathlib._WindowsFlavour.splitroot(): (drive, root, the rest), of a path with `\` only.
fn nt_root(p: &str) -> (String, &'static str, &str) {
    let (prefix, part) = match p.strip_prefix("\\\\?\\") {
        Some(rest) => match rest.strip_prefix("UNC\\") {
            // the share's own `\\` is the end of the prefix and the start of the rest
            Some(_) => ("\\\\?\\UNC", format!("\\{}", &rest[3..])),
            None => ("\\\\?\\", rest.to_string()),
        },
        None => ("", p.to_string()),
    };
    // where `part` starts in `p` (it may hold one `\` that is not there)
    let back = |n: usize| &p[p.len() - n..];
    if part.starts_with("\\\\") && !part[2..].starts_with('\\') {
        let find = |from: usize| part[from..].find('\\').map(|i| from + i);
        if let Some(i) = find(2) {
            let end = find(i + 1);
            if end != Some(i + 1) {
                let end = end.unwrap_or(part.len());
                let drive = if prefix.is_empty() {
                    part[..end].to_string()
                } else {
                    format!("{prefix}{}", &part[1..end])
                };
                return (drive, "\\", back(part.len().saturating_sub(end + 1)));
            }
        }
    }
    let b = part.as_bytes();
    let lettered = b.len() > 1 && b[1] == b':' && b[0].is_ascii_alphabetic();
    let rest = if lettered { &part[2..] } else { &part[..] };
    let drive = format!("{prefix}{}", if lettered { &part[..2] } else { "" });
    let bare = rest.trim_start_matches('\\');
    let root = if bare.len() < rest.len() { "\\" } else { "" };
    (drive, root, back(bare.len()))
}

// ---- os.path and pathlib here ------------------------------------------------------------------

/// os.path.splitext(p)[1]: ".mp4", or "" (a leading dot of the name is not an extension).
pub fn ext_of(p: &str) -> String {
    HERE.ext(p).to_string()
}

pub fn dirname(p: &str) -> String {
    HERE.split(p).0
}

pub fn basename(p: &str) -> String {
    HERE.split(p).1.to_string()
}

pub fn path_join(a: &str, b: &str) -> String {
    HERE.join(a, b)
}

pub fn isabs(p: &str) -> bool {
    HERE.isabs(p)
}

/// str(Path(p)): the path as pathlib normalises it ("." for an empty one).
pub fn path_str(p: &str) -> String {
    HERE.path_str(p)
}

/// str(Path(a) / b)
pub fn path_child(a: &str, b: &str) -> String {
    HERE.child(a, b)
}

/// What sorted() compares two Paths by: their parts, without case on Windows.
pub fn path_key(p: &str) -> Vec<String> {
    let (anchor, mut parts) = HERE.parts(p);
    if !anchor.is_empty() {
        parts.insert(0, anchor);
    }
    if WINDOWS {
        parts.iter_mut().for_each(|x| *x = x.to_lowercase());
    }
    parts
}

pub fn path_name(p: &str) -> String {
    HERE.name(p)
}

pub fn path_suffix(p: &str) -> String {
    let name = path_name(p);
    match name.rfind('.') {
        Some(i) if i > 0 && i < name.len() - 1 => name[i..].to_string(),
        _ => String::new(),
    }
}

pub fn path_stem(p: &str) -> String {
    let name = path_name(p);
    name[..name.len() - path_suffix(p).len()].to_string()
}

pub fn path_parent(p: &str) -> String {
    HERE.parent(p)
}

pub fn path_with_name(p: &str, name: &str) -> String {
    HERE.with_name(p, name)
}

/// os.getcwd()
pub fn getcwd() -> String {
    std::env::current_dir()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_else(|_| HERE.sep().to_string())
}

/// os.path.abspath: absolute and normalised, links not followed.
/// os.path.normcase(p): where case does not tell two names apart, one case of them.
pub fn normcase(p: &str) -> String {
    if WINDOWS {
        p.replace('/', "\\").to_lowercase()
    } else {
        p.to_string()
    }
}

pub fn abspath(p: &str) -> String {
    let norm = HERE.normpath(p);
    if WINDOWS && let Ok(full) = std::path::absolute(&norm) {
        return full.to_string_lossy().into_owned(); // GetFullPathNameW, as ntpath asks it
    }
    if isabs(&norm) {
        return norm;
    }
    HERE.normpath(&path_join(&getcwd(), p))
}

/// os.path.realpath: links followed as far as the path exists, what is missing kept as written.
#[cfg(unix)]
pub fn realpath(p: &str) -> String {
    // posixpath._joinrealpath(). Not canonicalize(): macOS's realpath(3) also gives each name in
    // the case the disk has it, which Python leaves as it was typed.
    use std::collections::HashMap;
    fn walk(
        start: String,
        rest: &str,
        seen: &mut HashMap<String, Option<String>>,
    ) -> (String, bool) {
        let mut path = if rest.starts_with('/') {
            "/".to_string()
        } else {
            start
        };
        let mut left: Vec<&str> = rest.split('/').rev().collect();
        while let Some(name) = left.pop() {
            match name {
                "" | "." => continue,
                ".." => {
                    path = Rules::Posix.split(&path).0;
                    continue;
                }
                _ => {}
            }
            let new = Rules::Posix.join(&path, name);
            let Ok(target) = std::fs::read_link(&new) else {
                path = new; // no link, or nothing there
                continue;
            };
            match seen.get(&new) {
                Some(Some(done)) => {
                    path = done.clone();
                    continue;
                }
                Some(None) => {
                    // a loop: what is resolved, then the rest as it was
                    left.reverse();
                    return (Rules::Posix.join(&new, &left.join("/")), false);
                }
                None => {}
            }
            seen.insert(new.clone(), None);
            let (to, ok) = walk(path, &target.to_string_lossy(), seen);
            if !ok {
                left.reverse();
                return (Rules::Posix.join(&to, &left.join("/")), false);
            }
            seen.insert(new, Some(to.clone()));
            path = to;
        }
        (path, true)
    }
    abspath(&walk(getcwd(), p, &mut HashMap::new()).0)
}

/// os.path.realpath (ntpath): the final path of what exists, the rest joined to it, without the
/// `\\?\` the system answers with unless `p` had it.
#[cfg(windows)]
pub fn realpath(p: &str) -> String {
    let norm = HERE.normpath(p);
    if norm.eq_ignore_ascii_case("nul") {
        return "\\\\.\\NUL".into();
    }
    let verbatim = norm.starts_with("\\\\?\\");
    let mut path = if verbatim || isabs(&norm) {
        norm
    } else {
        path_join(&getcwd(), &norm)
    };
    let mut tail = String::new();
    let found = loop {
        if let Ok(r) = std::fs::canonicalize(&path) {
            let r = r.to_string_lossy().into_owned();
            break if tail.is_empty() {
                r
            } else {
                path_join(&r, &tail)
            };
        }
        let (head, name) = HERE.split(&path);
        if let Ok(to) = std::fs::read_link(&path) {
            // a link to nothing: what it names
            let to = path_join(&head, &to.to_string_lossy());
            break HERE.normpath(&if tail.is_empty() {
                to
            } else {
                path_join(&to, &tail)
            });
        }
        if name.is_empty() {
            break format!("{head}{tail}");
        }
        tail = if tail.is_empty() {
            name.to_string()
        } else {
            path_join(name, &tail)
        };
        if head.is_empty() {
            break tail;
        }
        path = head;
    };
    if verbatim {
        return found;
    }
    if let Some(share) = found.strip_prefix("\\\\?\\UNC\\") {
        return format!("\\\\{share}");
    }
    found
        .strip_prefix("\\\\?\\")
        .map(String::from)
        .unwrap_or(found)
}
#[cfg(test)]
mod tests {
    use super::Rules::{self, Nt, Posix};

    /// (rules, path, os.path.dirname, os.path.splitext()[1], os.path.normpath,
    /// Path().with_name("n.srt"), os.path.join(path, "l.txt"), escape_filter_path)
    type Row = (Rules, [&'static str; 7]);

    // what Python 3.11's ntpath, posixpath and pathlib and ffmpeg-skill's escape_filter_path()
    // answer; 36,000 random paths agreed too when this was written
    const ROWS: [Row; 16] = [
        (
            Nt,
            [
                r"C:\a b\..\clip.mp4",
                r"C:\a b\..",
                ".mp4",
                r"C:\clip.mp4",
                r"C:\a b\..\n.srt",
                r"C:\a b\..\clip.mp4\l.txt",
                r"C\\:/a b/../clip.mp4",
            ],
        ),
        (
            Nt,
            [
                "C:/subs/en.srt",
                "C:/subs",
                ".srt",
                r"C:\subs\en.srt",
                r"C:\subs\n.srt",
                r"C:/subs/en.srt\l.txt",
                r"C\\:/subs/en.srt",
            ],
        ),
        (
            Nt,
            [
                "C:clip.mp4",
                "C:",
                ".mp4",
                "C:clip.mp4",
                "C:n.srt",
                r"C:clip.mp4\l.txt",
                r"C\\:clip.mp4",
            ],
        ),
        (
            Nt,
            [
                r"sub/dir\x.mov",
                "sub/dir",
                ".mov",
                r"sub\dir\x.mov",
                r"sub\dir\n.srt",
                r"sub/dir\x.mov\l.txt",
                "sub/dir/x.mov",
            ],
        ),
        (
            Nt,
            [
                r".\-take.mp4",
                ".",
                ".mp4",
                "-take.mp4",
                "n.srt",
                r".\-take.mp4\l.txt",
                "-take.mp4",
            ],
        ),
        (
            Nt,
            [
                r"\\host\share\a\b.wav",
                r"\\host\share\a",
                ".wav",
                r"\\host\share\a\b.wav",
                r"\\host\share\a\n.srt",
                r"\\host\share\a\b.wav\l.txt",
                "//host/share/a/b.wav",
            ],
        ),
        (
            Nt,
            [
                r"\\?\C:\long\x.mkv",
                r"\\?\C:\long",
                ".mkv",
                r"\\?\C:\long\x.mkv",
                r"\\?\C:\long\n.srt",
                r"\\?\C:\long\x.mkv\l.txt",
                r"//?/C\\:/long/x.mkv",
            ],
        ),
        (
            Nt,
            [
                "ab:c/it's.srt",
                "ab:c",
                ".srt",
                r"ab:c\it's.srt",
                r"ab:c\n.srt",
                r"ab:c/it's.srt\l.txt",
                r"./ab\\:c/it\\\'s.srt",
            ],
        ),
        (Nt, [r"C:\", r"C:\", "", r"C:\", "", r"C:\l.txt", r"C\\:/"]),
        (
            Posix,
            [
                "/a b/../clip.mp4",
                "/a b/..",
                ".mp4",
                "/clip.mp4",
                "/a b/../n.srt",
                "/a b/../clip.mp4/l.txt",
                "/a b/../clip.mp4",
            ],
        ),
        (
            Posix,
            [
                "./-take.mp4",
                ".",
                ".mp4",
                "-take.mp4",
                "n.srt",
                "./-take.mp4/l.txt",
                "-take.mp4",
            ],
        ),
        (
            Posix,
            [
                "//host/x",
                "//host",
                "",
                "//host/x",
                "//host/n.srt",
                "//host/x/l.txt",
                "//host/x",
            ],
        ),
        (
            Posix,
            [
                r"a\b:c.srt",
                "",
                ".srt",
                r"a\b:c.srt",
                "n.srt",
                r"a\b:c.srt/l.txt",
                r"./a\\\\b\\:c.srt",
            ],
        ),
        (
            Posix,
            [
                "ab:c/it's.srt",
                "ab:c",
                ".srt",
                "ab:c/it's.srt",
                "ab:c/n.srt",
                "ab:c/it's.srt/l.txt",
                r"./ab\\:c/it\\\'s.srt",
            ],
        ),
        (Posix, ["/", "/", "", "/", "", "/l.txt", "/"]),
        (
            Posix,
            [
                ".hidden",
                "",
                "",
                ".hidden",
                "n.srt",
                ".hidden/l.txt",
                ".hidden",
            ],
        ),
    ];

    #[test]
    fn paths_read_as_python_reads_them() {
        for (r, [p, dir, ext, norm, named, joined, filter]) in ROWS {
            assert_eq!(r.split(p).0, dir, "{p}");
            assert_eq!(r.ext(p), ext, "{p}");
            assert_eq!(r.normpath(p), norm, "{p}");
            if !named.is_empty() {
                assert_eq!(r.with_name(p, "n.srt"), named, "{p}");
            }
            assert_eq!(r.join(p, "l.txt"), joined, "{p}");
            assert_eq!(r.filter_path(p), filter, "{p}");
        }
    }

    #[test]
    fn a_drive_is_no_protocol() {
        assert!(!Nt.has_scheme(r"C:\a.mp4") && Posix.has_scheme("x:y.mp4"));
        assert!(Nt.has_scheme("http://a") && !Posix.has_scheme("./x:y.mp4"));
        assert!(Nt.isabs(r"C:\a") && !Nt.isabs("C:a") && !Posix.isabs(r"\a"));
        assert_eq!(Nt.uri(r"C:\a b.mp4"), "file:///C:/a%20b.mp4");
        assert_eq!(Nt.join(r"C:\a", r"D:\b"), r"D:\b");
    }

    #[cfg(unix)]
    #[test]
    fn realpath_follows_links_and_keeps_what_is_missing() {
        use super::realpath;
        let dir = realpath(&crate::os::mkdtemp(&crate::os::temp_root(), "ffskill_os_").unwrap());
        let at = |p: &str| format!("{dir}/{p}");
        std::fs::create_dir(at("real")).unwrap();
        std::os::unix::fs::symlink("real", at("link")).unwrap();
        std::os::unix::fs::symlink("gone/x", at("broken")).unwrap();
        std::os::unix::fs::symlink("loop", at("loop")).unwrap();
        assert_eq!(realpath(&at("link/../a/./b")), at("a/b"));
        assert_eq!(realpath(&at("link/new.mp4")), at("real/new.mp4"));
        assert_eq!(realpath(&at("broken")), at("gone/x"));
        assert_eq!(realpath(&at("loop/y")), at("loop/y"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
