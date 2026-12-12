//! Portable Excalidraw libraries, shared safely between drawing processes.
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path};

const LIMIT: u64 = 32 * 1024 * 1024;

fn identifier() -> String {
    format!("{:016x}{:016x}", fastrand::u64(..), fastrand::u64(..))
}

pub fn item(elements: Vec<Value>, files: Value) -> Value {
    json!({"id": identifier(), "status":"unpublished", "created":
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64,
        "elements":elements, "files":files})
}

pub fn parse(bytes: &[u8]) -> Result<Vec<Value>, String> {
    if bytes.len() as u64 > LIMIT {
        return Err("The library exceeds 32 MB.".into());
    }
    let data: Value =
        serde_json::from_slice(bytes).map_err(|e| format!("Cannot read library: {e}"))?;
    if data["type"] != "excalidrawlib" {
        return Err("Choose an Excalidraw library (.excalidrawlib).".into());
    }
    let entries = data
        .get("libraryItems")
        .or_else(|| data.get("library"))
        .and_then(Value::as_array)
        .ok_or("The library has no items array.")?;
    let mut items = Vec::new();
    for entry in entries {
        let mut entry = if let Some(elements) = entry.as_array() {
            item(elements.clone(), json!({}))
        } else {
            entry.clone()
        };
        let elements = entry["elements"]
            .as_array()
            .ok_or("A library item has no elements.")?;
        if elements
            .iter()
            .any(|e| !e.is_object() || !e["type"].is_string() || !e["id"].is_string())
        {
            return Err("A library item contains invalid elements.".into());
        }
        let elements: Vec<_> = elements
            .iter()
            .filter(|e| e["isDeleted"] != true)
            .cloned()
            .collect();
        if elements.is_empty() {
            continue;
        }
        entry["elements"] = json!(elements);
        if entry["id"].as_str().is_none_or(str::is_empty) {
            entry["id"] = json!(identifier());
        }
        if entry["status"].is_null() {
            entry["status"] = json!("unpublished");
        }
        items.push(entry);
    }
    Ok(items)
}

pub fn serialize(items: &[Value]) -> Result<Vec<u8>, String> {
    serde_json::to_vec_pretty(&json!({"type":"excalidrawlib", "version":2,
        "source":"https://github.com/MasihMoafi/rustidian", "libraryItems":items}))
    .map_err(|e| format!("Cannot encode library: {e}"))
}

pub fn read(path: &Path) -> Result<Vec<Value>, String> {
    load(path, true)
}

pub fn import(path: &Path) -> Result<Vec<Value>, String> {
    load(path, false)
}

fn load(path: &Path, allow_missing: bool) -> Result<Vec<Value>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(e) if allow_missing && e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Vec::new());
        }
        Err(e) => return Err(format!("Cannot read library: {e}")),
    };
    if !metadata.is_file() || metadata.len() > LIMIT {
        return Err("The library must be an ordinary file smaller than 32 MB.".into());
    }
    parse(&fs::read(path).map_err(|e| format!("Cannot read library: {e}"))?)
}

/// Each change reloads under a lock so simultaneous boards cannot discard items.
pub fn update(path: &Path, change: impl FnOnce(&mut Vec<Value>)) -> Result<Vec<Value>, String> {
    let parent = path.parent().ok_or("Cannot locate library storage.")?;
    fs::create_dir_all(parent).map_err(|e| format!("Cannot create library storage: {e}"))?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path.with_extension("lock"))
        .map_err(|e| format!("Cannot lock library: {e}"))?;
    lock.lock()
        .map_err(|e| format!("Cannot lock library: {e}"))?;
    let mut items = read(path)?;
    change(&mut items);
    let bytes = serialize(&items)?;
    if bytes.len() as u64 > LIMIT {
        return Err("The library exceeds 32 MB. Export some items before adding more.".into());
    }
    let temporary = parent.join(format!(".library-{}.tmp", identifier()));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.map_err(|e| format!("Cannot save library; the previous library is preserved: {e}"))?;
    Ok(items)
}

pub fn merge(existing: &mut Vec<Value>, incoming: Vec<Value>) {
    for mut entry in incoming {
        if existing.iter().any(|old| old == &entry) {
            continue;
        }
        if existing.iter().any(|old| old["id"] == entry["id"]) {
            if existing.iter().any(|old| {
                entry["id"] = old["id"].clone();
                *old == entry
            }) {
                continue;
            }
            entry["id"] = json!(identifier());
        }
        existing.push(entry);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example(id: &str) -> Value {
        json!({"id":id,"status":"published","custom":{"preserve":true},"elements":[
            {"id":"box","type":"rectangle","x":20,"y":40,"width":120,"height":60,"boundElements":[{"id":"label","type":"text"}]},
            {"id":"label","type":"text","text":"API","containerId":"box","groupIds":["service"]}
        ]})
    }

    #[test]
    fn libraries_round_trip_unknown_metadata_and_upgrade_legacy_entries() {
        let items = vec![example("first")];
        assert_eq!(parse(&serialize(&items).unwrap()).unwrap(), items);
        let old = json!({"type":"excalidrawlib","version":1,"library":[items[0]["elements"]]});
        let imported = parse(&serde_json::to_vec(&old).unwrap()).unwrap();
        assert_eq!(imported[0]["elements"], items[0]["elements"]);
        assert_eq!(imported[0]["status"], "unpublished");
        assert!(parse(br#"{"type":"excalidrawlib","libraryItems":[{"elements":null}]}"#).is_err());
    }

    #[test]
    fn concurrent_additions_survive_reopen_and_corrupt_storage_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.excalidrawlib");
        std::thread::scope(|scope| {
            for index in 0..8 {
                let path = &path;
                scope.spawn(move || {
                    update(path, |items| {
                        merge(items, vec![example(&index.to_string())])
                    })
                    .unwrap()
                });
            }
        });
        assert_eq!(read(&path).unwrap().len(), 8);
        fs::write(&path, b"malformed but valuable original").unwrap();
        assert!(update(&path, |items| items.push(example("new"))).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"malformed but valuable original");
    }

    #[test]
    fn importing_again_deduplicates_exact_items_and_preserves_conflicting_versions() {
        let original = example("same");
        let mut changed = original.clone();
        changed["elements"][1]["text"] = json!("Changed");
        let mut items = vec![original.clone()];
        merge(&mut items, vec![original.clone(), changed.clone()]);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0], original);
        assert_eq!(items[1]["elements"], changed["elements"]);
        assert_ne!(items[0]["id"], items[1]["id"]);
        merge(&mut items, vec![changed]);
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn only_a_missing_personal_store_is_an_empty_library() {
        let dir = tempfile::tempdir().unwrap();
        let absent = dir.path().join("missing.excalidrawlib");
        assert!(read(&absent).unwrap().is_empty());
        assert!(import(&absent).is_err());
    }
}
