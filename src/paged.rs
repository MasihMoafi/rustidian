//! Large editor tabs stream a preview before installing the complete save baseline.
use std::{
    fs::File,
    io::Read,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock, Weak},
};

pub const THRESHOLD: usize = 256 * 1024;
const PAGE: usize = 16 * 1024;

#[derive(Debug)]
enum Source {
    Open(File),
    Vault(PathBuf, PathBuf),
    Guest(PathBuf),
}

impl Source {
    fn open(self, owner: &Weak<Loading>) -> Result<File, String> {
        let path = match self {
            Self::Open(file) => return Ok(file),
            Self::Vault(root, path) => {
                // A shared drive can temporarily refuse a nonblocking open. Never
                // wait on the window thread, follow links, or retry a closed tab.
                let mut delay = std::time::Duration::from_millis(20);
                for _ in 0..24 {
                    match crate::vault::open_vault_file(&root, &path) {
                        Ok(file) => return Ok(file),
                        Err(error)
                            if error.kind() == std::io::ErrorKind::WouldBlock
                                && owner.strong_count() != 0 =>
                        {
                            std::thread::sleep(delay);
                            delay = (delay * 2).min(std::time::Duration::from_millis(250));
                        }
                        Err(error) => return Err(error.to_string()),
                    }
                }
                return Err("The file is busy. Try opening it again.".into());
            }
            Self::Guest(path) => {
                if path.canonicalize().as_ref().ok() != Some(&path) {
                    return Err("The guest file moved or is no longer available.".into());
                }
                path
            }
        };
        if !path.symlink_metadata().is_ok_and(|info| info.is_file()) {
            return Err("This file is no longer available.".into());
        }
        File::open(path).map_err(|error| error.to_string())
    }
}

#[derive(Debug)]
pub struct Loading {
    source: Mutex<Option<Source>>,
    pub preview: OnceLock<String>,
    pub result: OnceLock<Result<(String, String), String>>,
}

impl Loading {
    pub fn deferred(file: File) -> Arc<Self> {
        Self::new(Source::Open(file))
    }

    pub(crate) fn pending(root: &std::path::Path, path: &std::path::Path) -> Arc<Self> {
        Self::new(if path.is_absolute() {
            Source::Guest(path.to_owned())
        } else {
            Source::Vault(root.to_owned(), path.to_owned())
        })
    }

    fn new(source: Source) -> Arc<Self> {
        Arc::new(Self {
            source: Mutex::new(Some(source)),
            preview: OnceLock::new(),
            result: OnceLock::new(),
        })
    }

    /// Session restore can create many tabs. Start only when one becomes visible.
    pub fn start(self: &Arc<Self>) {
        self.start_with_wake(None);
    }

    pub(crate) fn start_with_wake(self: &Arc<Self>, ctx: Option<egui::Context>) {
        let Some(source) = self.source.lock().unwrap().take() else {
            return;
        };
        let owner = Arc::downgrade(self);
        if let Err(error) = std::thread::Builder::new()
            .name("rustidian-file".into())
            .spawn(move || {
                let result = source
                    .open(&owner)
                    .and_then(|mut file| read(&mut file, &owner, ctx.as_ref()));
                if let Some(state) = owner.upgrade() {
                    let _ = state.result.set(result);
                    if let Some(ctx) = ctx {
                        ctx.request_repaint();
                    }
                }
            })
        {
            let _ = self.result.set(Err(error.to_string()));
        }
    }
}

fn read(
    file: &mut File,
    owner: &Weak<Loading>,
    ctx: Option<&egui::Context>,
) -> Result<(String, String), String> {
    let mut bytes = Vec::new();
    let mut buffer = [0; PAGE];
    while owner.strong_count() > 0 {
        let n = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if n == 0 {
            let text = String::from_utf8(bytes).map_err(|error| error.to_string())?;
            return Ok((text.clone(), text));
        }
        if buffer[..n].contains(&0) {
            return Err("This file contains binary data and cannot be edited as text.".into());
        }
        if bytes.is_empty()
            && n == PAGE
            && let Some(state) = owner.upgrade()
        {
            let prefix = std::str::from_utf8(&buffer[..n]).unwrap_or_else(|error| {
                std::str::from_utf8(&buffer[..error.valid_up_to()]).unwrap()
            });
            let _ = state.preview.set(prefix.to_owned());
            if let Some(ctx) = ctx {
                ctx.request_repaint();
            }
        }
        bytes.try_reserve(n).map_err(|error| error.to_string())?;
        bytes.extend_from_slice(&buffer[..n]);
    }
    Err("Opening cancelled.".into())
}

/// Warm just the start of a likely next file in the operating system's cache.
/// The actual open still validates its path and reads current bytes.
#[cfg(target_os = "linux")]
pub fn prefetch(ctx: &egui::Context, vault: &crate::vault::Vault, path: &std::path::Path) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    // Ignore passing keystrokes. Issue one hint for the settled selection.
    type Hint = (u64, PathBuf, Option<Instant>);
    let id = egui::Id::unique("quick-open-prefetch");
    let now = Instant::now();
    match ctx.data(|data| data.get_temp::<Hint>(id)) {
        Some((revision, selected, due)) if revision == vault.revision() && selected == path => {
            let Some(deadline) = due else { return };
            if let Some(left) = deadline.checked_duration_since(now) {
                ctx.request_repaint_after(left);
                return;
            }
        }
        _ => {
            let delay = Duration::from_millis(150);
            ctx.data_mut(|data| {
                data.insert_temp::<Hint>(id, (vault.revision(), path.to_owned(), Some(now + delay)))
            });
            ctx.request_repaint_after(delay);
            return;
        }
    }
    ctx.data_mut(|data| data.insert_temp::<Hint>(id, (vault.revision(), path.to_owned(), None)));
    let root = vault.root.clone();
    let path = path.to_owned();
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    if std::thread::Builder::new()
        .name("rustidian-prefetch".into())
        .spawn(move || {
            if let Ok(file) = crate::vault::open_vault_file(&root, &path) {
                let _ = rustix::fs::fadvise(
                    &file,
                    0,
                    std::num::NonZeroU64::new(PAGE as u64),
                    rustix::fs::Advice::WillNeed,
                );
            }
            BUSY.store(false, Ordering::Release);
        })
        .is_err()
    {
        BUSY.store(false, Ordering::Release);
    }
}

/// Keep each page stable as edits move later pages. Never split UTF-8 or CRLF.
#[derive(Clone, Debug)]
pub struct Pages {
    pub index: usize,
    pub ends: Vec<usize>,
}

impl Pages {
    pub fn new(text: &str) -> Self {
        let mut start = 0;
        let mut ends = Vec::new();
        while text.len() - start > PAGE {
            let limit = text.floor_char_boundary(start + PAGE);
            let mut end = text[start..limit]
                .rfind('\n')
                .filter(|&offset| offset >= PAGE / 2)
                .map_or(limit, |offset| start + offset + 1);
            if text.as_bytes()[end - 1] == b'\r' && text.as_bytes()[end] == b'\n' {
                end -= 1;
            }
            ends.push(end);
            start = end;
        }
        ends.push(text.len());
        Self { index: 0, ends }
    }
}
