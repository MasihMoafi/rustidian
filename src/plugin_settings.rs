//! Application-wide core-plugin choices.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    disabled: Vec<String>,
    #[serde(default)]
    removed: Vec<String>,
}

fn state_base() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
}

fn file(base: &std::path::Path) -> PathBuf {
    rustidian::paths::app_directory(base).join("plugins.json")
}

fn read(base: &std::path::Path) -> Result<Stored, String> {
    let path = file(base);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Stored::default()),
        Err(error) => return Err(format!("Cannot read the plugin settings: {error}")),
    };
    serde_json::from_slice(&bytes)
        .map_err(|error| format!("Cannot understand the plugin settings: {error}"))
}

fn write(base: &std::path::Path, stored: &Stored) -> Result<(), String> {
    let path = file(base);
    let bytes = serde_json::to_vec_pretty(stored)
        .map_err(|error| format!("Cannot save the plugin settings: {error}"))?;
    if std::fs::read(&path).is_ok_and(|current| current == bytes) {
        return Ok(());
    }
    let Some(parent) = path.parent() else {
        return Err("Cannot locate the plugin settings.".into());
    };
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("Cannot save the plugin settings: {error}"))?;
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, bytes)
        .and_then(|()| std::fs::rename(&temporary, &path))
        .map_err(|error| format!("Cannot save the plugin settings: {error}"))
}

fn state() -> Stored {
    let Some(base) = state_base() else {
        return Stored::default();
    };
    read(&base).unwrap_or_else(|error| {
        eprintln!("{error}");
        Stored::default()
    })
}

fn change(id: &str, removed: Option<bool>, disabled: Option<bool>) -> Result<(), String> {
    let base = state_base().ok_or("Cannot locate the plugin settings.")?;
    change_at(&base, id, removed, disabled)
}

fn change_at(
    base: &std::path::Path,
    id: &str,
    removed: Option<bool>,
    disabled: Option<bool>,
) -> Result<(), String> {
    let mut stored = read(base)?;
    if let Some(remove) = removed {
        stored.removed.retain(|existing| existing != id);
        if remove {
            stored.removed.push(id.to_owned());
            stored.removed.sort();
        }
    }
    if remove_or_false(removed) {
        stored.disabled.retain(|existing| existing != id);
    } else if let Some(disable) = disabled {
        stored.disabled.retain(|existing| existing != id);
        if disable {
            stored.disabled.push(id.to_owned());
            stored.disabled.sort();
        }
    }
    write(base, &stored)
}

fn remove_or_false(removed: Option<bool>) -> bool {
    removed == Some(true)
}

pub fn disabled_plugins() -> Vec<String> {
    state().disabled
}

pub fn removed_plugins() -> Vec<String> {
    let mut removed = state().removed;
    for info in crate::plugins::BUILT_IN_PLUGINS {
        if crate::plugin_packages::installed_version(info.id).is_none()
            && !removed.iter().any(|id| id == info.id)
        {
            removed.push(info.id.to_owned());
        }
    }
    removed
}

pub fn enable_installed(id: &str) -> Result<(), String> {
    change(id, Some(false), Some(false))
}

pub fn set_disabled(id: &str, disabled: bool) -> Result<(), String> {
    change(id, None, Some(disabled))
}

pub fn set_removed(id: &str, removed: bool) -> Result<(), String> {
    change(id, Some(removed), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_choices_round_trip_without_duplicates() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(read(folder.path()).unwrap().disabled, Vec::<String>::new());
        let stored = Stored {
            disabled: vec!["agent".into()],
            removed: vec!["drawing".into()],
        };
        write(folder.path(), &stored).unwrap();
        let read_back = read(folder.path()).unwrap();
        assert_eq!(read_back.disabled, vec!["agent"]);
        assert_eq!(read_back.removed, vec!["drawing"]);
        write(folder.path(), &Stored::default()).unwrap();
        assert_eq!(read(folder.path()).unwrap().disabled, Vec::<String>::new());
    }

    #[test]
    fn old_disabled_only_state_still_loads() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(file(folder.path()).parent().unwrap()).unwrap();
        std::fs::write(file(folder.path()), br#"{"disabled":["agent"]}"#).unwrap();
        let stored = read(folder.path()).unwrap();
        assert_eq!(stored.disabled, vec!["agent"]);
        assert!(stored.removed.is_empty());
    }

    #[test]
    fn invalid_plugin_settings_are_not_overwritten_by_a_change() {
        let directory = tempfile::tempdir().unwrap();
        let path = file(directory.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{invalid").unwrap();

        assert!(change_at(directory.path(), "agent", None, Some(true)).is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"{invalid");
    }
}
