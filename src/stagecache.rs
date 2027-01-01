//! render --cache: a stage's artifact kept under a key of exactly what the stage was asked to do,
//! ported from ffmpeg-skill's render.py (cache_key, cache_lookup, cache_store) and batch.py
//! (file_key). The key is the Python version's own, its release and contract version included, so
//! one cache folder serves both: the ports write what those tools write. Beside it, the two other
//! records render keeps on disk: the --audit-log lines and the fingerprint of a plan's input.

use crate::os::{file_id, mtime_ns};
use crate::py::{path_name, sha256_hex};
use crate::pyjson::{dumps_sorted, os_call_error, os_error};
use crate::state::{record_fallback, st, warn};
use serde_json::{Map, Value, json};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::OnceLock;

/// hashlib.sha1(data).hexdigest(): a change detector, not a secret.
pub fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64) * 8).to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for (i, b) in chunk.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, x) in w.iter().enumerate() {
            let (f, k) = match i / 20 {
                0 => ((b & c) | (!b & d), 0x5a827999),
                1 => (b ^ c ^ d, 0x6ed9eba1),
                2 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6u32),
            };
            let t = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*x);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, t);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

fn ends(path: &str, size: u64, chunk: u64) -> std::io::Result<Vec<u8>> {
    let mut f = std::fs::File::open(path)?;
    let mut data = vec![];
    f.by_ref().take(chunk).read_to_end(&mut data)?;
    if size > 2 * chunk {
        f.seek(SeekFrom::End(-(chunk as i64)))?;
        f.take(chunk).read_to_end(&mut data)?;
    }
    Ok(data)
}

/// batch.file_key(path): the name, the size, the mtime and the first and last MiB.
pub fn file_key(path: &str) -> std::io::Result<String> {
    let m = std::fs::metadata(path)?;
    let mut data = format!("{}|{}|{}", path_name(path), m.len(), mtime_ns(&m)).into_bytes();
    data.extend(ends(path, m.len(), 1 << 20)?);
    Ok(sha1_hex(&data))
}

/// runner.owned_identity(path): {size, mtime_ns, ino, dev} of a regular file.
pub fn owned_identity(path: &str) -> Option<Value> {
    let m = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let (dev, ino) = file_id(path)?;
    Some(json!({"size": m.len(), "mtime_ns": mtime_ns(&m) as i64, "ino": ino, "dev": dev}))
}

/// probe.fingerprint(path, complete): {path, size, sha256_head_tail[, sha256_full]}.
pub fn fingerprint(path: &str, complete: bool) -> std::io::Result<Value> {
    const CHUNK: u64 = 8 * 1024 * 1024;
    let m = std::fs::metadata(path)?;
    if !m.is_file() {
        return Err(std::io::Error::other("not a regular file"));
    }
    let head_tail = if m.len() > CHUNK && m.len() <= 2 * CHUNK {
        std::fs::read(path)?
    } else {
        ends(path, m.len(), CHUNK)?
    };
    let digest = sha256_hex(&head_tail);
    let mut out =
        json!({"path": crate::runner::abspath(path), "size": m.len(), "sha256_head_tail": digest});
    if complete {
        out["sha256_full"] = if m.len() > 2 * CHUNK {
            json!(crate::sha256::of_file(path)?)
        } else {
            json!(digest)
        };
    }
    Ok(out)
}

// ---- the audit log -----------------------------------------------------------------------------

/// render.py --audit-log FILE, once it is known.
pub static AUDIT_LOG: OnceLock<String> = OnceLock::new();

/// (year, month, day, hour, minute, second, microsecond), UTC.
fn utc_of(at: std::time::SystemTime) -> (i64, i64, i64, i64, i64, i64, u32) {
    let now = at.duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let (days, rem) = (
        (now.as_secs() / 86400) as i64,
        (now.as_secs() % 86400) as i64,
    );
    // civil_from_days
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (
        year,
        month,
        doy - (153 * mp + 2) / 5 + 1,
        rem / 3600,
        rem / 60 % 60,
        rem % 60,
        now.subsec_micros(),
    )
}

pub fn utc_now() -> String {
    utc_text(std::time::SystemTime::now())
}

pub fn utc_text(at: std::time::SystemTime) -> String {
    let (y, mo, d, h, mi, s, _) = utc_of(at);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}

/// emit.audit(event, details, default_path, plan_sha256): one JSON line in the audit log; what
/// happened, for the caller's `details.audit_log`.
pub fn audit(event: &str, details: Value, default_path: Option<&str>, plan: Option<&str>) -> Value {
    let named = AUDIT_LOG.get();
    let Some(path) = named.map(String::as_str).or(default_path) else {
        return json!({"path": null, "written": false, "reason": "no_audit_log"});
    };
    if st().dry_run {
        return json!({"path": path, "written": false, "reason": "dry_run"});
    }
    if crate::bounds::outside_batch(path).is_some() {
        return json!({"path": path, "written": false, "reason": "outside_batch"});
    }
    let (y, mo, d, h, mi, s, us) = utc_of(std::time::SystemTime::now());
    let mut rec = json!({"ts": format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{us:06}Z"),
        "tool": crate::runner::tool_name(), "event": event, "pid": std::process::id()});
    if let Some(p) = plan {
        rec["plan_sha256"] = json!(p);
    }
    rec["details"] = details;
    use std::io::Write;
    let line = crate::os::text_mode(&(dumps_sorted(&rec) + "\n"));
    // a default path is a hidden name in someone's folder: no link is followed there
    let wrote =
        crate::os::open_log(path, named.is_some()).and_then(|mut f| f.write_all(line.as_bytes()));
    if let Err(e) = wrote {
        let e = os_error(&e, path);
        warn(
            &format!(
                "could not append the {event} record to the audit log {path} ({e}); the run is unaffected"
            ),
            "audit_log_unwritable",
            vec![
                ("path", json!(path)),
                ("event", json!(event)),
                ("error", json!(e)),
            ],
        );
        return json!({"path": path, "written": false, "reason": "unwritable", "error": e});
    }
    json!({"path": path, "written": true})
}

// ---- the cache ---------------------------------------------------------------------------------

#[derive(Default)]
pub struct Cache {
    pub dir: Option<String>,
    pub ffmpeg: Option<String>,
    pub hits: Vec<String>,
    pub misses: Vec<String>,
    pub miss_reasons: Vec<Value>,
    pub saved_seconds: f64,
    pub entries: usize,
    pub would_hit: Vec<String>,
    pub from: Option<String>,
    /// small files this run writes itself: keyed by their whole content (A100)
    pub content_keyed: Vec<String>,
}

pub const STAGE_ORDER: [&str; 12] = [
    "clips",
    "audiogram",
    "join",
    "silence",
    "fit",
    "captions",
    "graphics",
    "overlays",
    "audio",
    "loudness",
    "export",
    "chapters",
];

impl Cache {
    fn content_hash(&self, path: &str) -> String {
        let got = if self.content_keyed.contains(&crate::runner::abspath(path)) {
            std::fs::read(path).map(|b| format!("content:{}", sha1_hex(&b)))
        } else {
            file_key(path)
        };
        got.unwrap_or_else(|e| {
            // file_key() asks os.stat() first
            let said = st()
                .warnings
                .iter()
                .any(|w| w["code"] == "cache_input_unreadable" && w["path"] == path);
            if !said {
                let e = os_call_error(&e, path);
                warn(
                    &format!(
                        "cache: could not fingerprint {path} ({e}); it is keyed as \"missing\""
                    ),
                    "cache_input_unreadable",
                    vec![("path", json!(path)), ("error", json!(e))],
                );
            }
            "missing".into()
        })
    }

    /// The whole `ffprobe -version` first line: two builds of one release write different bytes.
    pub fn read_banner(&mut self) {
        let out = crate::runner::which("ffprobe").and_then(|exe| {
            crate::runner::capture_plain(&[exe, "-version".into()], Some(20.0), false)
        });
        let first = out.and_then(|o| o.stdout.trim().lines().next().map(|l| l.trim().to_string()));
        self.ffmpeg = Some(first.filter(|l| !l.is_empty()).unwrap_or_else(|| {
            let v = crate::runner::ffmpeg_version();
            let pair = format!("{}.{}", v.0, v.1);
            let why = "ffprobe -version printed nothing";
            record_fallback(
                &format!("cache: the ffmpeg build banner could not be read ({why}); keying on ffmpeg {pair} instead, so builds of the same major.minor share entries"),
                "cache_ffmpeg_banner_unreadable",
                vec![("used", json!(pair)), ("error", json!(why))],
            );
            pair
        }));
    }

    /// cache_key(): sha1 of a canonical description of what this stage is about to do. `files`:
    /// the arguments hashed as files, the set that existed before the stage ran.
    pub fn key(
        &self,
        stage: &str,
        script: &str,
        argv: &[String],
        inputs: &[String],
        dest: &str,
        files: &[String],
    ) -> String {
        let args: Vec<String> = argv
            .iter()
            .map(|a| {
                if files.contains(a) {
                    self.content_hash(a)
                } else {
                    a.clone()
                }
            })
            .collect();
        let hashed: Vec<Value> = inputs
            .iter()
            .map(|p| json!({"hash": self.content_hash(p)}))
            .collect();
        let child: Vec<String> = crate::runner::child_args()
            .into_iter()
            // neither changes what a stage makes
            .filter(|a| a != "--dry-run" && a != "--overwrite")
            .collect();
        // the tool as 4.x writes it in a key, so the comparison with it can share a cache
        // a file of the graphics chip is not the CPU's bytes, nor one of the house's settings another's
        let (chip, asked, house) = crate::gpu::cache_facts();
        let mut payload = json!({"stage": stage, "tool": format!("{script}.py"), "args": args, "inputs": hashed,
            "child": child, "codec": null, "ext": crate::py::path_suffix(dest),
            "hw": [chip, asked], "ffmpeg": self.ffmpeg,
            "made_by": crate::VERSION});
        if !house.is_empty() {
            payload["encode_policy"] = json!(house);
        }
        // only with --brand: the files the brand file names, whose bytes its own do not cover
        let mut named: Vec<Value> = vec![];
        for w in argv.windows(2) {
            if w[0] == "--brand" && Path::new(&w[1]).is_file() {
                for (key, path) in crate::project::brand_asset_files(&w[1]) {
                    let hash = Path::new(&path).is_file().then(|| self.content_hash(&path));
                    named.push(json!([key, hash]));
                }
            }
        }
        if !named.is_empty() {
            payload["brand_files"] = json!(named);
        }
        sha1_hex(dumps_sorted(&payload).as_bytes())
    }

    /// _cache_miss(): why a stage was not served from the cache.
    pub fn miss(&mut self, stage: &str, reason: &str, facts: Vec<(&str, Value)>) {
        let mut entry = Map::new();
        entry.insert("stage".into(), json!(stage));
        entry.insert("reason".into(), json!(reason));
        for (k, v) in &facts {
            entry.insert(k.to_string(), v.clone());
        }
        let entry = Value::Object(entry);
        self.miss_reasons.push(entry.clone());
        if reason == "sidecar_corrupt" || reason == "artifact_truncated" {
            let mut data = vec![("stage", json!(stage)), ("reason", json!(reason))];
            data.extend(facts);
            warn(
                &format!(
                    "cache: the {stage} entry is damaged ({}); the stage runs again",
                    reason.replace('_', " ")
                ),
                "cache_entry_damaged",
                data,
            );
            let dir = self.dir.clone().unwrap_or_default();
            audit(
                "cache_entry_damaged",
                entry,
                Some(&crate::project::under(&dir, ".ffskill-audit.jsonl")),
                None,
            );
        }
    }

    fn in_dir(&self, name: &str) -> String {
        crate::os::path_child(self.dir.as_deref().unwrap_or("."), name)
    }

    /// cache_lookup(): the entry's sidecar when the artifact for `key` was put at `dest` (or would
    /// be, under --dry-run). `owned`: a file at `dest` an earlier render of this --work wrote.
    pub fn lookup(&mut self, stage: &str, key: &str, dest: &str, owned: bool) -> Option<Value> {
        let suffix = |p: &str| {
            let s = crate::py::path_suffix(p);
            if s.is_empty() { ".bin".to_string() } else { s }
        };
        let side = self.in_dir(&format!("{key}.json"));
        let art = self.in_dir(&format!("{key}{}", suffix(dest)));
        let (has_side, has_art) = (Path::new(&side).exists(), Path::new(&art).exists());
        let k = ("key", json!(key));
        if !has_side && !has_art {
            self.miss(stage, "not_cached", vec![k]);
            return None;
        }
        if !has_side {
            self.miss(stage, "sidecar_missing", vec![k, ("artifact", json!(art))]);
            return None;
        }
        if !has_art {
            self.miss(stage, "artifact_missing", vec![k, ("sidecar", json!(side))]);
            return None;
        }
        let meta = match crate::pyjson::read_json(&side) {
            Ok(v) if v.is_object() => match &v["size"] {
                n if !crate::decision::truthy(n) => Ok((v.clone(), -1)),
                Value::Number(n) => Ok((v.clone(), n.as_f64().unwrap_or(0.0).trunc() as i64)),
                Value::String(s) => match crate::state::parse_py_int(s) {
                    Some(i) => Ok((v.clone(), i as i64)),
                    None => Err(format!(
                        "invalid literal for int() with base 10: {}",
                        crate::py::repr(s)
                    )),
                },
                Value::Bool(_) => Ok((v.clone(), 1)),
                other => Err(format!(
                    "int() argument must be a string, a bytes-like object or a real number, not '{}'",
                    crate::brand::type_name(other)
                )),
            },
            Ok(_) => Err("not a JSON object".to_string()),
            Err(m) => Err(m),
        };
        let (meta, expected) = match meta {
            Ok(m) => m,
            Err(e) => {
                self.miss(
                    stage,
                    "sidecar_corrupt",
                    vec![k, ("sidecar", json!(side)), ("error", json!(e))],
                );
                return None;
            }
        };
        let actual = std::fs::metadata(&art).map_or(0, |m| m.len() as i64);
        if expected != actual {
            self.miss(
                stage,
                "artifact_truncated",
                vec![
                    k,
                    ("artifact", json!(art)),
                    ("expected_size", json!(expected)),
                    ("actual_size", json!(actual)),
                ],
            );
            return None;
        }
        if st().dry_run {
            self.would_hit.push(stage.into());
            return Some(meta);
        }
        if Path::new(dest).exists() && !st().overwrite && !owned {
            self.miss(
                stage,
                "destination_not_owned",
                vec![k, ("destination", json!(dest))],
            );
            return None;
        }
        let _ = std::fs::create_dir_all(crate::py::path_parent(dest));
        let _ = std::fs::remove_file(dest);
        if let Err(e) = crate::files::share(&art, dest) {
            let why = os_error(&e, dest);
            crate::state::die_with(
                "output",
                format!("a stage kept from an earlier run cannot be put in place: {why}"),
                crate::state::DieOpts::default(),
            );
        }
        self.saved_seconds += meta["seconds"].as_f64().unwrap_or(0.0);
        Some(meta)
    }

    /// cache_store(): keep `produced` for the next run; a store that fails is a warning.
    pub fn store(&mut self, stage: &str, key: &str, produced: &str, seconds: f64, doc: &Value) {
        if self.dir.is_none()
            || st().dry_run
            || produced.is_empty()
            || !Path::new(produced).exists()
        {
            return;
        }
        let suffix = crate::py::path_suffix(produced);
        let name = format!("{key}{}", if suffix.is_empty() { ".bin" } else { &suffix });
        let (art, side) = (self.in_dir(&name), self.in_dir(&format!("{key}.json")));
        let created = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64());
        let kept = (|| {
            crate::files::copy(produced, &art).map_err(|e| os_error(&e, &art))?;
            // shutil.copy2(): the times come along
            if let Ok(m) = std::fs::metadata(produced)
                && let Ok(t) = m.modified()
            {
                crate::files::dated(Path::new(&art), t);
            }
            let size = std::fs::metadata(&art).map_or(0, |m| m.len());
            let entry = json!({"stage": stage, "ffmpeg": self.ffmpeg, "made_by": crate::VERSION,
                "created": created, "size": size, "seconds": crate::round_to(seconds, 2),
                "artifact": name, "result": stage_result(doc)});
            crate::files::whole_text(&side, &crate::pretty(&entry)).map_err(|e| os_error(&e, &side))
        })();
        match kept {
            Ok(()) => self.entries += 1,
            Err(e) => {
                warn(
                    &format!(
                        "cache: could not store the {stage} artifact ({e}); the run is unaffected"
                    ),
                    "cache_store_failed",
                    vec![("stage", json!(stage)), ("error", json!(e))],
                );
            }
        }
    }

    /// cache_report(): the result's `cache` object, with its stderr summary line.
    pub fn report(&self) -> Value {
        let Some(dir) = &self.dir else {
            return Value::Null;
        };
        let mut r = json!({"dir": dir, "ffmpeg": self.ffmpeg, "hits": self.hits, "misses": self.misses,
            "miss_reasons": self.miss_reasons,
            "saved_seconds": crate::round_to(self.saved_seconds, 1), "entries": self.entries});
        if st().dry_run {
            r["would_hit"] = json!(self.would_hit);
        }
        let list = |l: &[String]| {
            if l.is_empty() {
                "-".to_string()
            } else {
                l.join(", ")
            }
        };
        crate::state::info(&format!(
            "cache: {} hit(s) ({}), {} miss(es) ({})",
            self.hits.len(),
            list(&self.hits),
            self.misses.len(),
            list(&self.misses)
        ));
        r
    }
}

/// What an entry keeps of the stage's own document, replayed on a hit.
fn stage_result(doc: &Value) -> Value {
    let Value::Object(o) = doc else {
        return json!({});
    };
    let mut kept = Map::new();
    for k in [
        "verified",
        "verification",
        "notes",
        "diagnostics",
        "picture",
        "crop",
        "placed",
        "timing",
    ] {
        if let Some(v) = o.get(k) {
            kept.insert(k.into(), v.clone());
        }
    }
    kept.insert("source_carry".into(), doc["source_carry"].clone());
    Value::Object(kept)
}

#[cfg(test)]
mod tests {
    #[test]
    fn sha1_matches_hashlib() {
        assert_eq!(
            super::sha1_hex(b"abc"),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            super::sha1_hex(&[b'a'; 200]),
            "e61cfffe0d9195a525fc6cf06ca2d77119c24a40"
        );
    }
}
