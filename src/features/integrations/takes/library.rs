//! Take discovery is deliberately shallow. Never pull previously rendered
//! revisions out of edit/, or use a symlink as a source from a directory scan.
use super::*;

pub(super) fn discover(folder: &str) -> Result<Paths, String> {
    let mut found = Paths::new();
    let entries = fs::read_dir(folder).map_err(|e| format!("{folder}: {e}"))?;
    for entry in entries {
        let e = entry.map_err(|e| e.to_string())?;
        if !e.file_type().map_err(|e| e.to_string())?.is_file() {
            continue;
        }
        let file = e.file_name();
        // Filter on the ASCII suffix first. A non-UTF-8 name on an unrelated
        // file must not block the rest of the folder.
        let name = file.to_string_lossy();
        if name.starts_with('.')
            || !matches!(
                os::ext_of(&name).to_ascii_lowercase().as_str(),
                ".mp4" | ".m4v" | ".mov" | ".mkv" | ".avi" | ".webm" | ".mxf"
            )
        {
            continue;
        }
        let name = file
            .into_string()
            .map_err(|_| "expected UTF-8 video names")?;
        if found
            .insert(os::path_stem(&name), source(folder, &name))
            .is_some()
        {
            return Err(format!(
                "duplicate take name for {name}, supply explicit source IDs"
            ));
        }
    }
    if found.is_empty() {
        return Err(format!("no videos in {folder}"));
    }
    Ok(found)
}
pub(super) fn transcript_file(root: &str, id: &str, track: u32) -> String {
    let suffix = if track == 0 {
        String::new()
    } else {
        format!(".track{track}")
    };
    join(&join(root, "transcripts"), &format!("{id}{suffix}.json"))
}
pub(super) fn sidecar(root: &str, id: &str, track: u32) -> Option<String> {
    let path = transcript_file(root, id, track);
    fs::symlink_metadata(&path).is_ok().then_some(path)
}

/// Keep source and compositing order independent of completion order. Each
/// batch is joined before errors are returned and work() removes its directory.
pub(super) fn ordered<T: Send>(
    len: usize,
    workers: usize,
    run: impl Fn(usize) -> Result<T, String> + Sync,
) -> Result<Vec<T>, String> {
    if !(1..=4).contains(&workers) {
        return Err("workers must be 1 to 4".into());
    }
    if workers == 1 {
        return (0..len).map(run).collect();
    }
    let mut values = vec![];
    for start in (0..len).step_by(workers) {
        std::thread::scope(|scope| -> Result<(), String> {
            let mut tasks = vec![];
            for i in start..len.min(start + workers) {
                let run = &run;
                tasks.push(
                    std::thread::Builder::new()
                        .spawn_scoped(scope, move || run(i))
                        .map_err(|e| e.to_string())?,
                );
            }
            for task in tasks {
                values.push(task.join().map_err(|_| "take worker stopped")??)
            }
            Ok(())
        })?;
    }
    Ok(values)
}

pub(super) fn listen(input: &str, language: Option<&str>, track: u32) -> Answer {
    let path = os::abspath(input);
    regular(&path)?;
    let peak = ffskill::analysis::measured_peak_dbfs(&path, i64::from(track))
        .ok_or_else(|| format!("{path}: cannot measure audio track {track}"))?;
    if peak < -60. {
        return Ok(json!({"words":[],"peak_dbfs":peak,"skipped":"quiet_track"}));
    }
    let ask = heard::Ask {
        fillers: true,
        otherwise: "supply transcripts with word times",
        language,
        stream: track.into(),
        ..Default::default()
    };
    let heard = heard::words(&path, &ask);
    let facts = heard.facts();
    let words: Vec<_> = heard
        .words
        .into_iter()
        .map(|w| Word {
            text: w.text,
            start: w.start,
            end: w.end,
            speaker_id: None,
            kind: "word".into(),
        })
        .collect();
    Ok(json!({"words":words,"peak_dbfs":peak,"transcription":facts}))
}

pub(super) fn prepare(
    id: &str,
    path: &str,
    transcripts: &Paths,
    track: u32,
    listen: bool,
    language: Option<&str>,
) -> Result<(Take, String, Option<f64>), String> {
    let original = source(".", path);
    regular(&original)?;
    let fingerprint = sha256::of_file(&original).map_err(|e| e.to_string())?;
    let mut take = load(".", id, path, transcripts, &Paths::new(), track)?;
    let mut peak = None;
    if listen && !transcripts.contains_key(id) && take.meta.audio {
        // Listener errors may exit a tool. Keep model state and failures in
        // the sibling, including when several tracks are heard concurrently.
        let request =
            json!({"action":"listen","input":take.path,"language":language,"audio_track":track});
        let response = tool("video-editing/takes", &[request.to_string()])?;
        let result = &response["result"];
        peak = Some(result["peak_dbfs"].as_f64().ok_or("missing track peak")?);
        take.words = decode(&result["words"])?;
        transcript::validate(&mut take.words, &take.path, take.meta.duration)?;
    }
    if sha256::of_file(&take.path).map_err(|e| e.to_string())? != fingerprint {
        return Err("source changed during preparation".into());
    }
    Ok((take, fingerprint, peak))
}

pub(super) fn pack(
    directory: Option<String>,
    transcripts: Option<Paths>,
    silence: Option<f64>,
    edit_dir: Option<String>,
) -> Answer {
    let paths = match (directory, transcripts) {
        (Some(folder), None) => {
            let mut paths = Paths::new();
            for entry in fs::read_dir(&folder).map_err(|e| format!("{folder}: {e}"))? {
                let entry = entry.map_err(|e| e.to_string())?;
                if !entry.file_type().map_err(|e| e.to_string())?.is_file() {
                    continue;
                }
                let file = entry.file_name();
                let name = file.to_string_lossy();
                if name.starts_with('.') || !os::ext_of(&name).eq_ignore_ascii_case(".json") {
                    continue;
                }
                let name = file
                    .into_string()
                    .map_err(|_| "expected UTF-8 transcript names")?;
                if paths
                    .insert(os::path_stem(&name), join(&folder, &name))
                    .is_some()
                {
                    return Err(format!("duplicate transcript stem: {name}"));
                }
            }
            paths
        }
        (None, Some(p)) => p,
        _ => return Err("choose a transcript directory or transcripts".into()),
    };
    let gap = silence.unwrap_or(0.5);
    if paths.is_empty() || !(0.05..=60.).contains(&gap) {
        return Err("expected transcript JSON and 0.05–60 s silence".into());
    }
    let mut choices = transcript::Choices::default();
    let mut packed = String::from("# Takes\n\n");
    for (id, path) in &paths {
        if id.trim().is_empty() || id.chars().any(char::is_control) {
            return Err("invalid transcript ID".into());
        }
        let words = transcript::read_words(path, f64::MAX)?;
        packed.push_str(&format!("## {id}\n"));
        packed.push_str(&choices.add(id, &words, gap));
    }
    work(edit_dir.as_deref().unwrap_or("edit"), "packed-", |dir| {
        write(dir, "takes_packed.md", &packed)?;
        Ok(
            json!({"packed":join(dir,"takes_packed.md"),"alternatives":choices.repeats(),"sources":paths.len()}),
        )
    })
}
