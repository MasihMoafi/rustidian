//! Validation and application-wide storage for the configured home note.
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// The configured home note as a vault-relative Markdown path.
///
/// Empty means the feature is not configured. A missing extension is treated
/// as `.md`; other extensions are rejected instead of opening another kind of file.
pub fn configured_path(value: &str) -> Result<Option<PathBuf>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    let raw = Path::new(value);
    if raw
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
        || crate::vault::is_ignored_path(raw)
    {
        return Err("Choose a visible relative Markdown note inside this vault.".into());
    }
    let path = if raw.extension().is_none() {
        crate::paths::markdown_name(raw)
    } else {
        raw.to_owned()
    };
    if !crate::vault::is_markdown(&path) {
        return Err("Choose a Markdown note.".into());
    }
    Ok(Some(path))
}

/// One application-wide home note. The note path stays relative to the vault
/// it belongs to, so the same setting can open from every vault as a guest tab.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HomeNote {
    pub vault: PathBuf,
    pub note: String,
}

/// Masih's requested starting dashboard. It migrates only while no home-note
/// choice exists; an explicit empty choice still disables the feature.
pub fn requested_dashboard(vault: &Path, default: Option<&Path>) -> Option<HomeNote> {
    let vault = vault.canonicalize().unwrap_or_else(|_| vault.to_owned());
    if vault.join("prod-dash.md").is_file() {
        return Some(HomeNote {
            vault,
            note: "prod-dash".into(),
        });
    }
    let default = default?;
    let default = default
        .canonicalize()
        .unwrap_or_else(|_| default.to_owned());
    if default != vault && default.join("prod-dash.md").is_file() {
        return Some(HomeNote {
            vault: default,
            note: "prod-dash".into(),
        });
    }
    None
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    location: Option<HomeNote>,
}

/// The stored home-note state. `Missing` means no application-wide choice has
/// ever been written, so an older per-vault session value may migrate. `Empty`
/// is an explicit choice and never resurrects that older value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Missing,
    Empty,
    Note(HomeNote),
}

fn state_base() -> Option<PathBuf> {
    std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
}

fn file(state_base: &Path) -> PathBuf {
    crate::paths::app_directory(state_base).join("home-note.json")
}

fn read(state_base: &Path) -> Result<State, String> {
    let path = file(state_base);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(State::Missing),
        Err(error) => return Err(format!("Cannot read the home note setting: {error}")),
    };
    let stored: Stored = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Cannot understand the home note setting: {error}"))?;
    Ok(match stored.location {
        Some(location) if location.note.trim().is_empty() => State::Empty,
        Some(location) => State::Note(location),
        None => State::Empty,
    })
}

fn write(state_base: &Path, stored: &Stored) -> Result<(), String> {
    let path = file(state_base);
    let bytes = serde_json::to_vec_pretty(stored)
        .map_err(|error| format!("Cannot save the home note setting: {error}"))?;
    if std::fs::read(&path).is_ok_and(|current| current == bytes) {
        return Ok(());
    }
    let Some(parent) = path.parent() else {
        return Err("Cannot locate the home note setting.".into());
    };
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("Cannot save the home note setting: {error}"))?;
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, bytes)
        .and_then(|()| std::fs::rename(&temporary, &path))
        .map_err(|error| format!("Cannot save the home note setting: {error}"))?;
    Ok(())
}

/// Read the application-wide choice from the user's state folder.
pub fn load() -> Result<State, String> {
    let Some(base) = state_base() else {
        return Ok(State::Missing);
    };
    read(&base)
}

/// Save the application-wide choice. The current open vault owns the note;
/// an empty value is an explicit disabled state, not a missing setting.
pub fn save(vault: &Path, note: &str) -> Result<(), String> {
    let Some(base) = state_base() else {
        return Err("Cannot locate the home note setting.".into());
    };
    save_in(&base, vault, note)
}

fn save_in(state_base: &Path, vault: &Path, note: &str) -> Result<(), String> {
    let note = note.trim();
    let location = if note.is_empty() {
        None
    } else {
        let vault = vault
            .canonicalize()
            .map_err(|error| format!("Cannot find the home note's vault: {error}"))?;
        Some(HomeNote {
            vault,
            note: note.to_owned(),
        })
    };
    write(state_base, &Stored { location })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_application_choice_distinguishes_missing_from_explicitly_empty() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(read(folder.path()).unwrap(), State::Missing);
        save_in(folder.path(), folder.path(), "").unwrap();
        assert_eq!(read(folder.path()).unwrap(), State::Empty);
        save_in(folder.path(), folder.path(), "Notes/Home").unwrap();
        assert_eq!(
            read(folder.path()).unwrap(),
            State::Note(HomeNote {
                vault: folder.path().canonicalize().unwrap(),
                note: "Notes/Home".into(),
            })
        );
        save_in(folder.path(), folder.path(), "").unwrap();
        assert_eq!(read(folder.path()).unwrap(), State::Empty);
    }

    #[test]
    fn the_requested_dashboard_is_a_root_prod_dash_in_the_vault_or_default_vault() {
        let folder = tempfile::tempdir().unwrap();
        let vault = folder.path().join("vault");
        let default = folder.path().join("default");
        std::fs::create_dir_all(vault.join("Notes")).unwrap();
        std::fs::create_dir_all(&default).unwrap();
        std::fs::write(vault.join("Notes/prod-dash.md"), "# nested\n").unwrap();
        assert_eq!(requested_dashboard(&vault, Some(&default)), None);

        std::fs::write(default.join("prod-dash.md"), "# default\n").unwrap();
        assert_eq!(
            requested_dashboard(&vault, Some(&default)),
            Some(HomeNote {
                vault: default.canonicalize().unwrap(),
                note: "prod-dash".into(),
            })
        );

        std::fs::write(vault.join("prod-dash.md"), "# current\n").unwrap();
        assert_eq!(
            requested_dashboard(&vault, Some(&default)),
            Some(HomeNote {
                vault: vault.canonicalize().unwrap(),
                note: "prod-dash".into(),
            })
        );
    }
}
