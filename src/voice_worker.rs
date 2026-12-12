//! Runs hosted voice requests in a cancellable child of this executable.
use crate::plugin_job::Job;
use rustidian::voice_account::{self, Route};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::Command;

pub(crate) const ARGUMENT: &str = "--rustidian-voice-worker";
const MAX_HEADER: usize = 1024 * 1024;
const MAX_AUDIO: usize = 128 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
enum Request {
    Speech {
        route: Route,
        text: String,
        speed: f32,
    },
    Transcription {
        route: Route,
        model: String,
        audio_len: usize,
    },
}

fn request(job: &Job, request: Request, audio: &[u8]) -> Result<Vec<u8>, String> {
    let mut input = serde_json::to_vec(&request)
        .map_err(|_| "Could not prepare the voice request.".to_string())?;
    if input.len() >= MAX_HEADER || audio.len() > MAX_AUDIO {
        return Err("The voice request is too large.".into());
    }
    input.push(b'\n');
    input.extend_from_slice(audio);
    let executable =
        std::env::current_exe().map_err(|_| "Could not start the voice request.".to_string())?;
    let mut command = Command::new(executable);
    command.arg(ARGUMENT);
    let (status, output) = job
        .output(&mut command, Some(&input))
        .map_err(|_| "The voice request was interrupted.".to_string())?;
    if !status.success() {
        return Err("The voice request was interrupted.".into());
    }
    match output.split_first() {
        Some((&0, data)) => Ok(data.to_vec()),
        Some((&1, error)) => Err(String::from_utf8_lossy(error).into_owned()),
        _ => Err("The voice request failed.".into()),
    }
}

pub(crate) fn speak(job: &Job, route: &Route, text: &str, speed: f32) -> Result<Vec<u8>, String> {
    request(
        job,
        Request::Speech {
            route: route.clone(),
            text: text.to_owned(),
            speed,
        },
        &[],
    )
}

#[allow(dead_code)] // Used by the separately compiled transcription package.
pub(crate) fn transcribe(
    job: &Job,
    route: &Route,
    model: &str,
    audio: &[u8],
) -> Result<String, String> {
    let data = request(
        job,
        Request::Transcription {
            route: route.clone(),
            model: model.to_owned(),
            audio_len: audio.len(),
        },
        audio,
    )?;
    String::from_utf8(data).map_err(|_| "The voice request returned invalid text.".into())
}

/// Called before GUI, singleton, or profile setup. The only input is the inherited pipe.
pub(crate) fn serve() -> Result<(), ()> {
    let mut input = BufReader::new(std::io::stdin());
    let mut header = Vec::new();
    input
        .by_ref()
        .take((MAX_HEADER + 1) as u64)
        .read_until(b'\n', &mut header)
        .map_err(|_| ())?;
    if header.len() > MAX_HEADER || !header.ends_with(b"\n") {
        return Err(());
    }
    let request: Request = serde_json::from_slice(&header).map_err(|_| ())?;
    let mut audio = Vec::new();
    if let Request::Transcription { audio_len, .. } = &request {
        if *audio_len > MAX_AUDIO {
            return Err(());
        }
        audio.resize(*audio_len, 0);
        input.read_exact(&mut audio).map_err(|_| ())?;
    }
    // The parent keeps its pipe open while the request runs. If it disappears,
    // EOF stops this child even while the HTTP client is blocked.
    std::thread::spawn(move || {
        let mut byte = [0];
        loop {
            match input.read(&mut byte) {
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                _ => std::process::exit(1),
            }
        }
    });
    let result = match request {
        Request::Speech { route, text, speed } => voice_account::speak(&route, &text, speed),
        Request::Transcription { route, model, .. } => {
            voice_account::transcribe(&route, &model, &audio).map(String::into_bytes)
        }
    };
    let mut output = std::io::stdout().lock();
    match result {
        Ok(bytes) => {
            output.write_all(&[0]).map_err(|_| ())?;
            output.write_all(&bytes).map_err(|_| ())?;
        }
        Err(error) => {
            output.write_all(&[1]).map_err(|_| ())?;
            output.write_all(error.as_bytes()).map_err(|_| ())?;
        }
    }
    Ok(())
}
