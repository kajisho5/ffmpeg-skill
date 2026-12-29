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
