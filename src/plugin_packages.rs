//! Independently versioned packages selected by an atomic pointer file.
use crate::plugin_protocol::VERSION;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Serialize, Deserialize, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub version: String,
    pub protocol: u32,
    pub platform: String,
    pub executable: String,
}
fn component(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        && value != "."
        && value != ".."
}
fn root() -> Result<PathBuf, String> {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .map(|base| base.join("rustidian/plugins"))
        .ok_or("Cannot locate plugin storage".into())
}
pub(crate) fn manifest(directory: &Path) -> Result<Manifest, String> {
    let path = directory.join("plugin.json");
    if fs::metadata(&path).map_err(|e| e.to_string())?.len() > 16_384 {
        return Err("Plugin manifest is too large".into());
    }
    let manifest: Manifest = serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if !component(&manifest.id) || !component(&manifest.version) || manifest.protocol != VERSION {
        return Err("Unsupported plugin identity, version or protocol".into());
    }
    if manifest.platform != format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH) {
        return Err("Plugin was built for another platform".into());
    }
    if !matches!(
        Path::new(&manifest.executable)
            .components()
            .collect::<Vec<_>>()
            .as_slice(),
        [Component::Normal(_)]
    ) {
        return Err("Plugin executable must be inside its package".into());
    }
    let executable = directory.join(&manifest.executable);
    if fs::symlink_metadata(&executable)
        .map_err(|e| e.to_string())?
        .file_type()
        .is_symlink()
        || !executable.is_file()
    {
        return Err("Plugin executable is not a regular file".into());
    }
    Ok(manifest)
}
pub fn executable(id: &str) -> Result<PathBuf, String> {
    if !component(id) {
        return Err("Invalid plugin identifier".into());
    }
    let directory = root()?.join(id);
    let version = fs::read_to_string(directory.join("active"))
        .map_err(|_| format!("Install the {id} package in Settings → Plugins."))?;
    if !component(version.trim()) {
        return Err("Invalid installed plugin version".into());
    }
    let package = directory.join("versions").join(version.trim());
    let metadata = manifest(&package)?;
    if metadata.id != id || metadata.version != version.trim() {
        return Err("Installed plugin identity does not match its manifest".into());
    }
    Ok(package.join(metadata.executable))
}
pub fn installed_version(id: &str) -> Option<String> {
    executable(id)
        .ok()
        .and_then(|path| manifest(path.parent()?).ok())
        .map(|package| package.version)
}

pub fn install(source: &Path) -> Result<String, String> {
    let metadata = manifest(source)?;
    // Reject packages that cannot start before changing the active version.
    let mut child = std::process::Command::new(source.join(&metadata.executable))
        .arg("--plugin-check")
        .arg(VERSION.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|error| format!("Plugin did not start: {error}"))?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => {
                return Err("Plugin activation failed; the previous version is unchanged".into());
            }
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(10))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(
                    "Plugin activation timed out; the previous version is unchanged".into(),
                );
            }
        }
    }
    let directory = root()?.join(&metadata.id);
    let versions = directory.join("versions");
    fs::create_dir_all(&versions).map_err(|e| e.to_string())?;
    let staged = tempfile::Builder::new()
        .prefix(".install-")
        .tempdir_in(&versions)
        .map_err(|e| e.to_string())?;
    for file in ["plugin.json", metadata.executable.as_str()] {
        fs::copy(source.join(file), staged.path().join(file)).map_err(|e| e.to_string())?;
    }
    let licenses = source.join("LICENSES.txt");
    if let Ok(info) = fs::symlink_metadata(&licenses) {
        if !info.is_file() || info.len() > 16 * 1024 * 1024 {
            return Err("Plugin license notices must be a regular text file".into());
        }
        fs::copy(licenses, staged.path().join("LICENSES.txt"))
            .map_err(|error| error.to_string())?;
    }
    let destination = versions.join(&metadata.version);
    if destination.exists() {
        // Versions are immutable: reinstalling cannot silently replace executable bytes.
        if fs::read(destination.join(&metadata.executable)).map_err(|e| e.to_string())?
            != fs::read(staged.path().join(&metadata.executable)).map_err(|e| e.to_string())?
        {
            return Err("This version is already installed with different contents".into());
        }
    } else {
        fs::rename(staged.path(), &destination).map_err(|e| e.to_string())?;
    }
    let mut active = tempfile::NamedTempFile::new_in(&directory).map_err(|e| e.to_string())?;
    use std::io::Write;
    active
        .write_all(metadata.version.as_bytes())
        .and_then(|()| active.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    active
        .persist(directory.join("active"))
        .map_err(|e| e.to_string())?;
    Ok(metadata.id)
}

/// Activate the package and its host choice as one recoverable operation.
pub fn install_with_settings(
    source: &Path,
    save_settings: impl FnOnce(&str) -> Result<(), String>,
) -> Result<String, String> {
    let metadata = manifest(source)?;
    let directory = root()?.join(&metadata.id);
    let pointer = directory.join("active");
    let previous = match fs::read(&pointer) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.to_string()),
    };
    let id = install(source)?;
    if let Err(error) = save_settings(&id) {
        let restore = if let Some(bytes) = previous {
            use std::io::Write;
            (|| {
                let mut saved = tempfile::NamedTempFile::new_in(&directory)?;
                saved.write_all(&bytes)?;
                saved.persist(&pointer).map_err(|error| error.error)?;
                Ok::<_, std::io::Error>(())
            })()
        } else {
            fs::remove_file(&pointer)
        };
        return Err(match restore {
            Ok(()) => format!("{error}; previous package selection restored"),
            Err(restore) => format!("{error}; package rollback failed: {restore}"),
        });
    }
    Ok(id)
}

pub fn install_available(id: &str) -> Result<(), String> {
    if executable(id).is_ok() {
        return Ok(());
    }
    activate_bundled(id)
}

pub fn bundled_version(id: &str) -> Option<String> {
    bundled(id).ok().map(|(_, m)| m.version)
}

fn bundled(id: &str) -> Result<(PathBuf, Manifest), String> {
    let app = std::env::current_exe().map_err(|e| e.to_string())?;
    let directory = app
        .parent()
        .ok_or("Cannot locate application packages")?
        .join("plugins")
        .join(id);
    let metadata = manifest(&directory)?;
    if metadata.id != id {
        return Err("The package has a different identity".into());
    }
    Ok((directory, metadata))
}

pub fn activate_bundled(id: &str) -> Result<(), String> {
    let (directory, _) = bundled(id)?;
    let installed = install(&directory)?;
    if installed != id {
        return Err("The package has a different identity".into());
    }
    Ok(())
}

pub fn uninstall(id: &str) -> Result<(), String> {
    if !component(id) {
        return Err("Invalid plugin identifier".into());
    }
    let directory = root()?.join(id);
    // Preserve user-created artwork and settings; remove only executable versions.
    if directory.join("active").exists() {
        fs::remove_file(directory.join("active")).map_err(|e| e.to_string())?;
    }
    if directory.join("versions").exists() {
        fs::remove_dir_all(directory.join("versions")).map_err(|e| e.to_string())?;
    }
    Ok(())
}
