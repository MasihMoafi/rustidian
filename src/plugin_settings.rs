//! Application-wide core-plugin choices.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    disabled: Vec<String>,
}

fn state_base() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
}

fn file(base: &std::path::Path) -> PathBuf {
    rustidian::paths::app_directory(base).join("plugins.json")
}

fn read(base: &std::path::Path) -> Result<Vec<String>, String> {
    let path = file(base);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("Cannot read the plugin settings: {error}")),
    };
    let stored: Stored = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Cannot understand the plugin settings: {error}"))?;
    Ok(stored.disabled)
}

fn write(base: &std::path::Path, disabled: &[String]) -> Result<(), String> {
    let path = file(base);
    let stored = Stored {
        disabled: disabled.to_vec(),
    };
    let bytes = serde_json::to_vec_pretty(&stored)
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

pub fn disabled_plugins() -> Vec<String> {
    let Some(base) = state_base() else {
        return Vec::new();
    };
    read(&base).unwrap_or_else(|error| {
        eprintln!("{error}");
        Vec::new()
    })
}

pub fn save_disabled_plugins(disabled: &[String]) -> Result<(), String> {
    let Some(base) = state_base() else {
        return Err("Cannot locate the plugin settings.".into());
    };
    write(&base, disabled)
}

pub fn set_disabled(id: &str, disabled: bool) -> Result<Vec<String>, String> {
    let mut disabled_plugins = state_base().map_or_else(Vec::new, |base| {
        read(&base).unwrap_or_else(|error| {
            eprintln!("{error}");
            Vec::new()
        })
    });
    disabled_plugins.retain(|existing| existing != id);
    if disabled {
        disabled_plugins.push(id.to_owned());
        disabled_plugins.sort();
    }
    save_disabled_plugins(&disabled_plugins)?;
    Ok(disabled_plugins)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_choices_round_trip_without_duplicates() {
        let folder = tempfile::tempdir().unwrap();
        assert!(read(folder.path()).unwrap().is_empty());
        write(folder.path(), &["agent".into()]).unwrap();
        assert_eq!(read(folder.path()).unwrap(), vec!["agent"]);
        write(folder.path(), &[]).unwrap();
        assert!(read(folder.path()).unwrap().is_empty());
    }
}
