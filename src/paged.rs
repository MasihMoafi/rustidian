//! Large editor tabs stream a preview before installing the complete save baseline.
use std::{
    fs::File,
    io::Read,
    sync::{Arc, Mutex, OnceLock, Weak},
};

pub const THRESHOLD: usize = 256 * 1024;
const PAGE: usize = 16 * 1024;

#[derive(Debug)]
pub struct Loading {
    file: Mutex<Option<File>>,
    pub preview: OnceLock<String>,
    pub result: OnceLock<Result<(String, String), String>>,
}

impl Loading {
    pub fn deferred(file: File) -> Arc<Self> {
        Arc::new(Self {
            file: Mutex::new(Some(file)),
            preview: OnceLock::new(),
            result: OnceLock::new(),
        })
    }

    /// Session restore can create many tabs. Start only when one becomes visible.
    pub fn start(self: &Arc<Self>) {
        let Some(mut file) = self.file.lock().unwrap().take() else {
            return;
        };
        let owner = Arc::downgrade(self);
        if let Err(error) = std::thread::Builder::new()
            .name("rustidian-file".into())
            .spawn(move || {
                let result = read(&mut file, &owner);
                if let Some(state) = owner.upgrade() {
                    let _ = state.result.set(result);
                }
            })
        {
            let _ = self.result.set(Err(error.to_string()));
        }
    }
}

fn read(file: &mut File, owner: &Weak<Loading>) -> Result<(String, String), String> {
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
            && let Some(state) = owner.upgrade()
        {
            let prefix = std::str::from_utf8(&buffer[..n]).unwrap_or_else(|error| {
                std::str::from_utf8(&buffer[..error.valid_up_to()]).unwrap()
            });
            let _ = state.preview.set(prefix.to_owned());
        }
        bytes.try_reserve(n).map_err(|error| error.to_string())?;
        bytes.extend_from_slice(&buffer[..n]);
    }
    Err("Opening cancelled.".into())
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
