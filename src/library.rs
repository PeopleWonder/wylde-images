//! On-disk image library I/O.
//!
//! Ported verbatim (behaviour-for-behaviour) from the gateway route
//! `wylde-gateway/src/routes/images.rs`: same newest-first ordering,
//! same mtime-as-`created_at`, same `<id>.json` sidecar convention
//! (extension REPLACE, not append), same `find_image` extension set.
//! The only change is that the directory is passed in (env-driven via
//! `config`) rather than hardcoded.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use base64::Engine;
use serde_json::{json, Map, Value};

/// List saved images as Python-shape entries, newest first.
/// `{id, filename, size_bytes, created_at, metadata}` per entry.
pub fn list(dir: &Path) -> Vec<Value> {
    let mut items: Vec<Value> = Vec::new();
    if !dir.exists() {
        return items;
    }
    let mut entries: Vec<PathBuf> = match std::fs::read_dir(dir) {
        Ok(rd) => rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("png"))
                    .unwrap_or(false)
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    // Match Python's `sorted(LIBRARY_DIR.glob("*.png"), reverse=True)`:
    // reverse lexical order by path.
    entries.sort();
    entries.reverse();
    for path in entries {
        items.push(entry(&path));
    }
    items
}

/// Return one image inline (base64) + metadata, or `None` if absent.
/// `{id, filename, mime, data_b64, metadata}`.
pub fn get(dir: &Path, id: &str) -> Option<Value> {
    let img = find_image(dir, id)?;
    let bytes = std::fs::read(&img).ok()?;
    let data_b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let suffix = img
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let mime = format!("image/{suffix}");
    let filename = img
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_owned();
    let metadata = read_meta(&img);
    Some(json!({
        "id": id,
        "filename": filename,
        "mime": mime,
        "data_b64": data_b64,
        "metadata": metadata,
    }))
}

/// Raw bytes + mime for one image (for the loopback UI's `<img>` tag),
/// or `None` if absent. Avoids base64 on the browser hot path.
pub fn raw(dir: &Path, id: &str) -> Option<(String, Vec<u8>)> {
    let img = find_image(dir, id)?;
    let bytes = std::fs::read(&img).ok()?;
    let suffix = img
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_else(|| "png".into());
    let mime = match suffix.as_str() {
        "jpg" | "jpeg" => "image/jpeg".to_owned(),
        other => format!("image/{other}"),
    };
    Some((mime, bytes))
}

/// Delete every file matching `<id>.*`. Returns removed filenames
/// (empty ⇒ nothing matched ⇒ caller surfaces `not_found`).
pub fn delete(dir: &Path, id: &str) -> Vec<String> {
    let mut removed: Vec<String> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let path = entry.path();
            if path
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s == id)
                .unwrap_or(false)
                && std::fs::remove_file(&path).is_ok()
            {
                if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                    removed.push(name.to_owned());
                }
            }
        }
    }
    removed
}

/// Build a Python-shape library entry; size 0 / created_at 0 if unstat-able.
fn entry(path: &Path) -> Value {
    let id = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_owned();
    let filename = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_owned();
    let (size_bytes, created_at) = match std::fs::metadata(path) {
        Ok(m) => {
            let size = m.len();
            // Python uses mtime (NOT ctime); match that.
            let mtime_secs = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            (size, mtime_secs)
        }
        Err(_) => (0, 0.0),
    };
    let metadata = read_meta(path);
    json!({
        "id": id,
        "filename": filename,
        "size_bytes": size_bytes,
        "created_at": created_at,
        "metadata": metadata,
    })
}

/// Read sidecar JSON at `<path>.json` (extension REPLACE, matching
/// Python's `path.with_suffix(".json")`). `{}` on missing/unparseable.
fn read_meta(image: &Path) -> Value {
    let meta_path = image.with_extension("json");
    if !meta_path.exists() {
        return Value::Object(Map::new());
    }
    match std::fs::read_to_string(&meta_path) {
        Ok(s) => serde_json::from_str::<Value>(&s).unwrap_or_else(|_| Value::Object(Map::new())),
        Err(_) => Value::Object(Map::new()),
    }
}

/// First .png/.jpg/.jpeg/.webp file whose stem equals `id`.
fn find_image(dir: &Path, id: &str) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    for entry in rd.flatten() {
        let path = entry.path();
        if path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s == id)
            .unwrap_or(false)
        {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                let ext_l = ext.to_ascii_lowercase();
                if matches!(ext_l.as_str(), "png" | "jpg" | "jpeg" | "webp") {
                    return Some(path);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn list_is_empty_for_missing_dir() {
        let tmp = TempDir::new().unwrap();
        let missing = tmp.path().join("nope");
        assert!(list(&missing).is_empty());
    }

    #[test]
    fn list_returns_pngs_newest_first() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join("a.png"), [0u8; 4]).unwrap();
        std::fs::write(tmp.path().join("b.png"), [0u8; 4]).unwrap();
        std::fs::write(tmp.path().join("note.txt"), "skip").unwrap();
        let items = list(tmp.path());
        assert_eq!(items.len(), 2);
        // reverse lexical → "b" before "a"
        assert_eq!(items[0]["id"], "b");
        assert_eq!(items[1]["id"], "a");
    }

    #[test]
    fn get_returns_none_when_absent() {
        let tmp = TempDir::new().unwrap();
        assert!(get(tmp.path(), "ghost").is_none());
    }

    #[test]
    fn get_returns_b64_and_meta() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join("x.png"), [1u8, 2, 3, 4]).unwrap();
        std::fs::write(tmp.path().join("x.json"), r#"{"prompt":"sunset"}"#).unwrap();
        let v = get(tmp.path(), "x").expect("found");
        assert_eq!(v["mime"], "image/png");
        assert_eq!(v["metadata"]["prompt"], "sunset");
        assert!(v["data_b64"].as_str().unwrap().len() > 0);
    }

    #[test]
    fn delete_removes_matching_and_reports() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join("y.png"), [0u8; 4]).unwrap();
        std::fs::write(tmp.path().join("y.json"), "{}").unwrap();
        std::fs::write(tmp.path().join("z.png"), [0u8; 4]).unwrap();
        let removed = delete(tmp.path(), "y");
        assert_eq!(removed.len(), 2);
        assert!(tmp.path().join("z.png").exists());
        assert!(!tmp.path().join("y.png").exists());
    }

    #[test]
    fn delete_empty_when_no_match() {
        let tmp = TempDir::new().unwrap();
        assert!(delete(tmp.path(), "nothing").is_empty());
    }

    #[test]
    fn read_meta_returns_empty_for_missing_file() {
        let tmp = TempDir::new().unwrap();
        let img = tmp.path().join("nothere.png");
        let meta = read_meta(&img);
        assert!(meta.is_object() && meta.as_object().unwrap().is_empty());
    }

    #[test]
    fn read_meta_swallows_invalid_json() {
        let tmp = TempDir::new().unwrap();
        let img = tmp.path().join("foo.png");
        std::fs::write(tmp.path().join("foo.json"), "{not json}").unwrap();
        let meta = read_meta(&img);
        assert!(meta.is_object() && meta.as_object().unwrap().is_empty());
    }

    #[test]
    fn find_image_picks_known_extensions() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join("bar.txt"), "skip me").unwrap();
        std::fs::write(tmp.path().join("bar.png"), [0u8; 4]).unwrap();
        let p = find_image(tmp.path(), "bar").expect("should find png");
        assert_eq!(p.extension().unwrap(), "png");
    }

    #[test]
    fn find_image_ignores_unknown_extensions() {
        let tmp = TempDir::new().unwrap();
        std::fs::write(tmp.path().join("bar.txt"), "skip me").unwrap();
        assert!(find_image(tmp.path(), "bar").is_none());
    }
}
