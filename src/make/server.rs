//! A very small web server for one page on this machine: the review page asks it for plans, for the
//! letters as they will be drawn, and for the finished clip.
//!
//! It listens on 127.0.0.1 only. Its address holds a secret made for this run, and a request that
//! was sent to another name (a web page elsewhere that points its own name at this machine) or from
//! another page is turned away.

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::Path;

/// The largest question a page may send.
const MOST: usize = 4 << 20;

pub struct Asked {
    pub method: String,
    /// What follows the secret: `/plan`.
    pub path: String,
    pub body: Vec<u8>,
    range: Option<(u64, Option<u64>)>,
}

pub enum Answer {
    Page(String),
    Json(String),
    Png(Vec<u8>),
    /// A file from this machine, in the parts the browser asks for.
    File(String),
    Missing(String),
}

pub struct Server {
    listener: TcpListener,
    secret: String,
    port: u16,
}

/// 128 bits nobody can guess, from the system's own source.
fn secret() -> std::io::Result<String> {
    use std::hash::{BuildHasher, Hasher};
    let mut raw = [0u8; 16];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut raw))
        .is_err()
    {
        // Windows: each RandomState is keyed by the system's generator
        for part in raw.chunks_mut(8) {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(
                std::time::SystemTime::now()
                    .elapsed()
                    .map_or(0, |d| d.as_nanos()),
            );
            part.copy_from_slice(&h.finish().to_le_bytes()[..part.len()]);
        }
    }
    Ok(raw.iter().map(|b| format!("{b:02x}")).collect())
}

impl Server {
    /// `port` 0 takes any that is free.
    pub fn open(port: u16) -> std::io::Result<Server> {
        let listener = TcpListener::bind(("127.0.0.1", port))?;
        let port = listener.local_addr()?.port();
        Ok(Server {
            listener,
            secret: secret()?,
            port,
        })
    }

    pub fn address(&self) -> String {
        format!("http://127.0.0.1:{}/{}/", self.port, self.secret)
    }

    /// Answer until the program is stopped, each question on a thread of its own.
    pub fn run(&self, answer: impl Fn(&Asked) -> Answer + Sync) {
        std::thread::scope(|s| {
            for stream in self.listener.incoming().flatten() {
                let answer = &answer;
                s.spawn(move || {
                    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(20)));
                    let _ = self.serve(stream, answer);
                });
            }
        });
    }

    fn serve(
        &self,
        stream: TcpStream,
        answer: &(impl Fn(&Asked) -> Answer + Sync),
    ) -> std::io::Result<()> {
        let mut out = stream.try_clone()?;
        let said = match self.read(BufReader::new(stream)) {
            Ok(asked) => {
                let a = answer(&asked);
                send(&mut out, a, &asked)
            }
            Err(code) => plain(&mut out, code, "text/plain; charset=utf-8", code.as_bytes()),
        };
        // a connection closed over bytes nobody read is cut off, and the answer can be lost with it:
        // what is still on its way is taken in first
        out.shutdown(Shutdown::Write)?;
        out.set_read_timeout(Some(std::time::Duration::from_millis(500)))?;
        let _ = std::io::copy(&mut out.take(2 * MOST as u64), &mut std::io::sink());
        said
    }

    /// Read one request; what to answer instead when it is not one of ours.
    fn read(&self, mut from: BufReader<TcpStream>) -> Result<Asked, &'static str> {
        const BAD: &str = "400 Bad Request";
        let mut line = String::new();
        from.by_ref()
            .take(8192)
            .read_line(&mut line)
            .map_err(|_| BAD)?;
        let mut words = line.split_whitespace();
        let (method, target) = (
            words.next().ok_or(BAD)?.to_string(),
            words.next().ok_or(BAD)?.to_string(),
        );
        let (mut host, mut origin, mut length, mut range) = (String::new(), None, 0usize, None);
        for _ in 0..100 {
            let mut l = String::new();
            from.by_ref()
                .take(16384)
                .read_line(&mut l)
                .map_err(|_| BAD)?;
            let l = l.trim_end();
            if l.is_empty() {
                break;
            }
            let Some((k, v)) = l.split_once(':') else {
                continue;
            };
            let v = v.trim();
            match k.to_ascii_lowercase().as_str() {
                "host" => host = v.to_string(),
                "origin" => origin = Some(v.to_string()),
                "content-length" => length = v.parse().map_err(|_| BAD)?,
                "range" => range = read_range(v),
                _ => {}
            }
        }
        let ours = [
            format!("127.0.0.1:{}", self.port),
            format!("localhost:{}", self.port),
        ];
        if !ours.contains(&host) {
            return Err("403 Forbidden");
        }
        if origin.is_some_and(|o| !ours.iter().any(|h| o == format!("http://{h}"))) {
            return Err("403 Forbidden");
        }
        let path = target.split('?').next().unwrap_or("");
        let path = path
            .strip_prefix('/')
            .and_then(|p| p.strip_prefix(self.secret.as_str()))
            .filter(|p| p.starts_with('/'))
            .ok_or("404 Not Found")?
            .to_string();
        if length > MOST {
            return Err("413 Content Too Large");
        }
        let mut body = vec![0; length];
        from.read_exact(&mut body).map_err(|_| BAD)?;
        Ok(Asked {
            method,
            path,
            body,
            range,
        })
    }
}

/// `bytes=100-` or `bytes=100-200`.
fn read_range(v: &str) -> Option<(u64, Option<u64>)> {
    let (a, b) = v.strip_prefix("bytes=")?.split_once('-')?;
    let b = b.trim();
    Some((
        a.trim().parse().ok()?,
        if b.is_empty() {
            None
        } else {
            Some(b.parse().ok()?)
        },
    ))
}

const HEAD: &str = "Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\
    Cross-Origin-Resource-Policy: same-origin\r\nConnection: close\r\n";

fn plain(out: &mut TcpStream, code: &str, kind: &str, body: &[u8]) -> std::io::Result<()> {
    write!(
        out,
        "HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n{HEAD}\r\n",
        body.len()
    )?;
    out.write_all(body)
}

fn send(out: &mut TcpStream, a: Answer, asked: &Asked) -> std::io::Result<()> {
    match a {
        Answer::Page(t) => plain(out, "200 OK", "text/html; charset=utf-8", t.as_bytes()),
        Answer::Json(t) => plain(out, "200 OK", "application/json", t.as_bytes()),
        Answer::Png(b) => plain(out, "200 OK", "image/png", &b),
        Answer::Missing(t) => plain(
            out,
            "404 Not Found",
            "text/plain; charset=utf-8",
            t.as_bytes(),
        ),
        Answer::File(path) => file(out, &path, asked),
    }
}

fn file(out: &mut TcpStream, path: &str, asked: &Asked) -> std::io::Result<()> {
    let Ok(mut f) = std::fs::File::open(path) else {
        return plain(
            out,
            "404 Not Found",
            "text/plain; charset=utf-8",
            b"it is not there any more",
        );
    };
    let size = f.metadata()?.len();
    let kind = match Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        _ => "application/octet-stream",
    };
    let (from, to) = match asked.range {
        Some((a, b)) if a < size => (a, b.map_or(size - 1, |b| b.min(size - 1))),
        Some(_) => {
            write!(
                out,
                "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\n{HEAD}\r\n"
            )?;
            return Ok(());
        }
        None => (0, size.saturating_sub(1)),
    };
    let long = if size == 0 { 0 } else { to + 1 - from };
    let (code, place) = if asked.range.is_some() {
        (
            "206 Partial Content",
            format!("Content-Range: bytes {from}-{to}/{size}\r\n"),
        )
    } else {
        ("200 OK", String::new())
    };
    write!(
        out,
        "HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {long}\r\nAccept-Ranges: bytes\r\n{place}{HEAD}\r\n"
    )?;
    if asked.method == "HEAD" {
        return Ok(());
    }
    f.seek(SeekFrom::Start(from))?;
    std::io::copy(&mut f.take(long), out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(s: &Server, line: &str, more: &str) -> String {
        let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
        write!(c, "{line} HTTP/1.1\r\n{more}\r\n").unwrap();
        let mut t = vec![];
        c.read_to_end(&mut t).unwrap();
        String::from_utf8_lossy(&t).into_owned()
    }

    #[test]
    fn only_this_page_on_this_machine_is_answered() {
        let s: &'static Server = Box::leak(Box::new(Server::open(0).unwrap()));
        let file = std::env::temp_dir().join(format!("ffs-server-{}.bin", std::process::id()));
        ffskill::files::own(&file.to_string_lossy(), b"0123456789").unwrap();
        let path = file.to_string_lossy().to_string();
        std::thread::spawn(move || {
            s.run(|a| match a.path.as_str() {
                "/file" => Answer::File(path.clone()),
                "/say" => Answer::Json(String::from_utf8_lossy(&a.body).into()),
                _ => Answer::Missing("no".into()),
            })
        });
        let host = format!("Host: 127.0.0.1:{}\r\n", s.port);
        let at = |p: &str| format!("/{}{p}", s.secret);
        let part = ask(
            s,
            &format!("GET {}", at("/file")),
            &format!("{host}Range: bytes=2-4\r\n"),
        );
        assert!(
            part.starts_with("HTTP/1.1 206")
                && part.contains("bytes 2-4/10")
                && part.ends_with("234"),
            "{part}"
        );
        let all = ask(s, &format!("GET {}", at("/file")), &host);
        assert!(all.starts_with("HTTP/1.1 200") && all.ends_with("0123456789"));
        let said = ask(
            s,
            &format!("POST {}", at("/say")),
            &format!("{host}Content-Length: 2\r\n\r\n{{}}"),
        );
        assert!(said.ends_with("{}"), "{said}");
        // another name for this machine, another page, a wrong secret
        assert!(
            ask(s, &format!("GET {}", at("/file")), "Host: evil.example\r\n")
                .starts_with("HTTP/1.1 403")
        );
        let from = format!("{host}Origin: https://evil.example\r\nContent-Length: 0\r\n");
        assert!(ask(s, &format!("POST {}", at("/say")), &from).starts_with("HTTP/1.1 403"));
        assert!(ask(s, "GET /file", &host).starts_with("HTTP/1.1 404"));
        assert!(
            ask(s, "GET /00000000000000000000000000000000/file", &host).starts_with("HTTP/1.1 404")
        );
        let _ = std::fs::remove_file(file);
    }

    /// More than is taken: refused after the first lines, while the rest is still on its way.
    #[test]
    fn a_refusal_arrives_though_the_rest_was_never_read() {
        let s: &'static Server = Box::leak(Box::new(Server::open(0).unwrap()));
        std::thread::spawn(move || s.run(|_| Answer::Missing("no".into())));
        let much = "x".repeat(300_000);
        for _ in 0..20 {
            let mut c = TcpStream::connect(("127.0.0.1", s.port)).unwrap();
            let head = format!(
                "POST /{}/say HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: {}\r\n\r\n",
                s.secret,
                s.port,
                MOST + 1
            );
            c.write_all(head.as_bytes()).unwrap();
            c.write_all(much.as_bytes()).unwrap();
            let mut t = String::new();
            c.read_to_string(&mut t).unwrap();
            assert!(t.starts_with("HTTP/1.1 413"), "{t}");
        }
    }
}
