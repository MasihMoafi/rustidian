//! Optional timestamped phase markers for link-open timing; inactive unless
//! `RUSTIDIAN_PHASE_LOG` names a file.
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn enabled() -> bool {
    std::env::var_os("RUSTIDIAN_PHASE_LOG").is_some()
}

pub fn mark(event: &str) {
    let Some(path) = std::env::var_os("RUSTIDIAN_PHASE_LOG") else {
        return;
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_micros());
    let line = format!("{now} {event}\n");
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(line.as_bytes()));
}
