//! Offload a fresh card. Each file is read back independently. The summary
//! is installed last, so a partial transfer cannot be reported as complete.
use super::*;
use ffskill::stagecache::{utc_now, utc_text};
use sha2::{Digest, Sha512};
use std::fmt::Write;
use std::{fs, io::Read, path::Path};

const MANIFEST: &str = "ingest-manifest.json";
const HISTORY: &str = "ascmhl";
const CHAIN: &str = "ascmhl_chain.xml";
fn c4(hash: &[u8]) -> String {
    const DIGITS: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let mut number = [0u16; 88];
    for &byte in hash {
        let mut carry = u16::from(byte);
        for digit in number.iter_mut().rev() {
            let n = *digit * 256 + carry;
            *digit = n % 58;
            carry = n / 58;
        }
    }
    let digits: String = number.iter().map(|i| DIGITS[*i as usize] as char).collect();
    format!("c4{digits}")
}
fn check_path(p: &str, write: bool) -> Result<(), String> {
    if let Some((_, why, _)) = bounds::outside_refusal(p, write) {
        return Err(why);
    }
    if Path::new(p)
        .symlink_metadata()
        .is_ok_and(|m| m.is_symlink())
    {
        return Err(format!("symlink not accepted: {p}"));
    }
    Ok(())
}
fn walk(
    root: &str,
    parts: &mut Vec<String>,
    files: &mut BTreeMap<String, Vec<String>>,
    folders: &mut Vec<Vec<String>>,
) -> Result<(), String> {
    check_path(root, false)?;
    if parts.len() > 64 {
        return Err("source directory nesting exceeds 64".into());
    }
    for result in fs::read_dir(root).map_err(|e| format!("{root}: {e}"))? {
        let entry = result.map_err(|e| e.to_string())?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| "non-UTF-8 filename")?;
        if name.contains(['\\', ':']) || name.chars().any(char::is_control) {
            return Err(format!("invalid card path {name:?}"));
        }
        if parts.is_empty()
            && (name.eq_ignore_ascii_case(MANIFEST) || name.eq_ignore_ascii_case(HISTORY))
        {
            return Err("source already has ingest history, use the history-aware provider".into());
        }
        let path = os::path_join(root, &name);
        check_path(&path, false)?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        parts.push(name);
        if kind.is_dir() {
            folders.push(parts.clone());
            walk(&path, parts, files, folders)?;
        } else if kind.is_file() {
            if files.len() >= 100000 {
                return Err("more than 100000 source files".into());
            }
            // The manifest uses POSIX separators on every host.
            files.insert(parts.join("/"), parts.clone());
        } else {
            return Err(format!("non-regular input: {path}"));
        }
        parts.pop();
    }
    Ok(())
}
fn directory(path: &str) -> Result<(), String> {
    check_path(path, true)?;
    if !Path::new(path).is_dir() {
        fs::create_dir(path).map_err(|e| format!("{path}: {e}"))?;
    }
    Ok(())
}
fn hashes(path: &str) -> Result<(String, String, u64, String), String> {
    let err = |e| format!("{path}: {e}");
    let mut f = fs::File::open(path).map_err(err)?;
    let before = f.metadata().map_err(err)?;
    let mut sha = sha2::Sha256::new();
    let mut id = Sha512::new();
    let mut buf = vec![0u8; 128 * 1024];
    let mut count = 0;
    loop {
        let n = f.read(&mut buf).map_err(err)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        sha.update(&buf[..n]);
        id.update(&buf[..n]);
    }
    let after = fs::metadata(path).map_err(err)?;
    let modified = after.modified().map_err(err)?;
    if before.len() != count || after.len() != count || before.modified().map_err(err)? != modified
    {
        return Err(format!("file changed during read: {path}"));
    }
    Ok((
        format!("{:x}", sha.finalize()),
        c4(&id.finalize()),
        count,
        utc_text(modified),
    ))
}
// Keep the original links until the final readback, so rollback only
// removes files created by this publication and never a replacement.
struct Publication<'a> {
    dir: &'a str,
    links: Vec<(Stage, String, String)>,
    complete: bool,
}
impl Drop for Publication<'_> {
    fn drop(&mut self) {
        if self.complete {
            return;
        }
        for (_stage, tmp, path) in self.links.drain(..).rev() {
            if os::same_file(&tmp, &path) {
                let _ = fs::remove_file(path);
            }
        }
        let _ = fs::remove_dir(self.dir);
    }
}
fn install(tx: &mut Publication<'_>, path: &str, data: &str) -> Result<(), String> {
    check_path(path, true)?;
    let stage = Stage::new(path)?;
    let tmp = stage.file("manifest");
    files::own(&tmp, data)
        .and_then(|_| files::put_new(&tmp, path))
        .map_err(|e| format!("{path}: {e}"))?;
    tx.links.push((stage, tmp, path.to_owned()));
    if fs::read(path).map_err(|e| e.to_string())? != data.as_bytes() {
        return Err(format!("manifest readback mismatch: {path}"));
    }
    Ok(())
}
fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn history(tx: &mut Publication<'_>, rows: &str, now: &str) -> Result<(), String> {
    let dir = tx.dir;
    let name = format!("0001_card_{}.mhl", now.replace('T', "_").replace(':', ""));
    let doc = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<hashlist xmlns="urn:ASC:MHL:v2.0" version="2.0"><creatorinfo><creationdate>{now}</creationdate><hostname>unknown</hostname><tool version="{}">ffmpeg-skill</tool></creatorinfo><processinfo><process>transfer</process><ignore><pattern>ascmhl/</pattern><pattern>/ingest-manifest.json</pattern></ignore></processinfo><hashes>{rows}</hashes></hashlist>
"#,
        env!("CARGO_PKG_VERSION")
    );
    let id = c4(&Sha512::digest(doc.as_bytes()));
    install(tx, &os::path_join(dir, &name), &doc)?;
    install(
        tx,
        &os::path_join(dir, CHAIN),
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<ascmhldirectory xmlns="urn:ASC:MHL:DIRECTORY:v2.0"><hashlist sequencenr="1"><path>{name}</path><c4>{id}</c4></hashlist></ascmhldirectory>
"#
        ),
    )
}
pub(super) fn tree(src: &str, out: &str, p: &Map<String, Value>) -> Answer {
    let resume = match p.get("resume") {
        None => false,
        Some(v) => v.as_bool().ok_or("resume expects boolean")?,
    };
    let source = os::path_key(&os::realpath(src));
    let target = os::path_key(&os::realpath(out));
    if source.starts_with(&target) || target.starts_with(&source) {
        return Err("source and destination trees overlap".into());
    }
    let summary = os::path_join(out, MANIFEST);
    let dir = os::path_join(out, HISTORY);
    check_path(out, true)?;
    if Path::new(&summary).symlink_metadata().is_ok() || Path::new(&dir).symlink_metadata().is_ok()
    {
        return Err("refusing to replace existing history or manifest".into());
    }
    let mut inventory = BTreeMap::new();
    let mut folders = vec![];
    walk(src, &mut vec![], &mut inventory, &mut folders)?;
    if inventory.is_empty() {
        return Err("empty source card".into());
    }
    let now = utc_now();
    if Path::new(out).is_dir() {
        let mut prior = BTreeMap::new();
        walk(out, &mut vec![], &mut prior, &mut vec![])?;
        if prior.keys().any(|k| !resume || !inventory.contains_key(k)) {
            return Err("destination is not empty or has unrelated files".into());
        }
    }
    directory(out)?;
    // Empty folders as well: a card is told by them.
    for parts in &folders {
        let mut path = out.to_owned();
        for part in parts {
            path = os::path_join(&path, part);
            directory(&path)?;
        }
    }
    let mut rows = String::new();
    let mut entries = vec![];
    let mut reused = 0;
    for (key, parts) in &inventory {
        let mut input = src.to_owned();
        let mut output = out.to_owned();
        for (i, part) in parts.iter().enumerate() {
            input = os::path_join(&input, part);
            output = os::path_join(&output, part);
            check_path(&input, false)?;
            check_path(&output, true)?;
            if i + 1 < parts.len() {
                directory(&output)?;
            }
        }
        let (sha, id, size, mtime) = hashes(&input)?;
        if Path::new(&output).is_file() && resume && !os::same_file(&input, &output) {
            reused += 1;
        } else {
            let stage = Stage::new(&output)?;
            let tmp = stage.file("copy");
            files::copy(&input, &tmp).map_err(|e| e.to_string())?;
            if digest(&tmp)? != sha {
                return Err(format!("staged copy mismatch: {key}"));
            }
            files::put_new(&tmp, &output).map_err(|e| format!("{output}: {e}"))?;
        }
        let (actual, read_id, bytes, _) = hashes(&output)?;
        if actual != sha || id != read_id || size != bytes {
            return Err(format!("destination readback mismatch: {key}"));
        }
        // The day it was shot is often written nowhere else.
        if let Ok(shot) = fs::metadata(&input).and_then(|m| m.modified()) {
            files::dated(Path::new(&output), shot);
        }
        write!(rows,r#"<hash><path size="{size}" lastmodificationdate="{mtime}">{}</path><c4 action="original">{id}</c4></hash>"#,xml(key)).unwrap();
        entries.push(json!({"path":key,"size":size,"sha256":sha,"mtime":mtime}));
    }
    let mut latest = BTreeMap::new();
    let mut now_there = vec![];
    walk(src, &mut vec![], &mut latest, &mut now_there)?;
    folders.sort();
    now_there.sort();
    if latest != inventory || now_there != folders {
        return Err("source inventory changed during copy".into());
    }
    // Two folders whose names differ in case alone are one on a disk that does not tell them apart. Such a disk may
    // also write a name in other code points than it was given: the folder is asked for, and not its name.
    let mut made = std::collections::BTreeSet::new();
    for parts in &folders {
        let path = parts
            .iter()
            .fold(out.to_owned(), |p, part| os::path_join(&p, part));
        let there =
            os::file_id(&path).ok_or_else(|| format!("{path}: the copied folder is not there"))?;
        if !made.insert(there) {
            return Err(format!(
                "the destination cannot hold the folder {} beside another of nearly the same name",
                parts.join("/")
            ));
        }
    }
    let manifest = json!({"schema":"ingest/manifest@1","tool":concat!("ffmpeg-skill ",env!("CARGO_PKG_VERSION")),"source":src,"created_at":now,"hash":"sha256","files":entries});
    check_path(&dir, true)?;
    fs::create_dir(&dir).map_err(|e| format!("{dir}: {e}"))?;
    let mut tx = Publication {
        dir: &dir,
        links: vec![],
        complete: false,
    };
    history(&mut tx, &rows, &now)?;
    install(&mut tx, &summary, &manifest.to_string())?;
    tx.complete = true;
    Ok(
        json!({"tool":"copy","output":out,"manifest":summary,"chain":os::path_join(&dir,CHAIN),"verified":true,"files":entries.len(),"resumed":reused}),
    )
}
