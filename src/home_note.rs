//! Validation for the vault-configured home note.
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
