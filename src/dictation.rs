//! Microphone recording and transcription, kept off the UI thread.
use crate::dictation_service::Transcriber;
use crate::plugin_job::Job;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{
    Arc,
    mpsc::{self, Receiver},
};
use tempfile::NamedTempFile;

pub struct Recording {
    child: Option<Child>,
    wav: NamedTempFile,
    transcriber: Option<Transcriber>,
}

pub struct Transcription {
    result: Receiver<Result<String, String>>,
    job: Arc<Job>,
}

impl Transcription {
    pub fn try_recv(&self) -> Result<Result<String, String>, mpsc::TryRecvError> {
        self.result.try_recv()
    }
}

impl Drop for Transcription {
    fn drop(&mut self) {
        self.job.cancel_now();
    }
}

fn executable(program: &std::ffi::OsStr) -> Option<PathBuf> {
    let name = Path::new(program);
    let candidates: Vec<PathBuf> = if name.components().count() > 1 || name.is_absolute() {
        vec![name.to_owned()]
    } else {
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .map(|dir| dir.join(name))
            .collect()
    };
    candidates.into_iter().find(|path| {
        let Ok(metadata) = path.metadata() else {
            return false;
        };
        if !metadata.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            metadata.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        {
            true
        }
    })
}

pub fn available() -> bool {
    let program =
        std::env::var_os("RUSTIDIAN_DICTATION_COMMAND").unwrap_or_else(|| "whispertype".into());
    executable(&program).is_some()
}

impl Drop for Recording {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            crate::plugin_job::kill_group(&mut child);
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
    }
}

impl Recording {
    pub fn start(transcriber: Transcriber) -> Result<Self, String> {
        if matches!(&transcriber, Transcriber::WhisperType(backend) if backend.command() != "codex")
        {
            return Err(
                "Speech to text uses online services. Choose Codex / ChatGPT or OpenRouter.".into(),
            );
        }
        let wav = tempfile::Builder::new()
            .suffix(".wav")
            .tempfile()
            .map_err(|_| "Could not create a recording file.")?;
        let override_command = std::env::var_os("RUSTIDIAN_DICTATION_RECORDER");
        let mut commands = Vec::new();
        if let Some(program) = override_command {
            let mut command = Command::new(program);
            command.arg(wav.path());
            commands.push(command);
        } else {
            let mut pipewire = Command::new("pw-record");
            pipewire
                .args(["--rate", "16000", "--channels", "1", "--format", "s16"])
                .arg(wav.path());
            commands.push(pipewire);
            let mut alsa = Command::new("arecord");
            alsa.args(["-r", "16000", "-c", "1", "-f", "S16_LE", "-t", "wav"])
                .arg(wav.path());
            commands.push(alsa);
        }
        for mut command in commands {
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                command.process_group(0);
            }
            if let Ok(child) = command
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                return Ok(Self {
                    child: Some(child),
                    wav,
                    transcriber: Some(transcriber),
                });
            }
        }
        Err("Could not start a microphone recorder.".into())
    }

    pub fn finish(mut self, ctx: egui::Context) -> Transcription {
        let (sender, receiver) = mpsc::channel();
        let job = Arc::new(Job::default());
        let worker_job = Arc::clone(&job);
        std::thread::spawn(move || {
            let result = (|| {
                let child = self.child.take().ok_or("Microphone recording failed.")?;
                worker_job.stop_recording(child)?;
                worker_job.check()?;
                let transcriber = self
                    .transcriber
                    .take()
                    .ok_or("No transcription engine selected.")?;
                let backend = match transcriber {
                    Transcriber::OpenRouter { route, model } => {
                        let wav = std::fs::read(self.wav.path())
                            .map_err(|_| "Could not read the recording.")?;
                        worker_job.check()?;
                        let result =
                            crate::voice_worker::transcribe(&worker_job, &route, &model, &wav);
                        worker_job.check()?;
                        return result;
                    }
                    Transcriber::WhisperType(backend) => backend.command(),
                };
                let program = std::env::var_os("RUSTIDIAN_DICTATION_COMMAND")
                    .unwrap_or_else(|| "whispertype".into());
                let mut command = Command::new(program);
                command
                    .arg("transcribe")
                    .arg(self.wav.path())
                    .env("WHISPERTYPE_BACKEND", backend);
                let (status, stdout) = worker_job
                    .output(&mut command, None)
                    .map_err(|_| "Could not start WhisperType.")?;
                if !status.success() {
                    return Err(
                        "Transcription failed. Check WhisperType and its sign-in or model.".into(),
                    );
                }
                parse(&stdout)
            })();
            let _ = sender.send(result);
            ctx.request_repaint();
        });
        Transcription {
            result: receiver,
            job,
        }
    }
}

fn parse(bytes: &[u8]) -> Result<String, String> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| "WhisperType returned an invalid transcript.")?;
    value
        .get("text")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "No speech was transcribed.".into())
}

#[cfg(test)]
mod tests {
    use super::parse;
    #[test]
    fn parses_transcript_and_rejects_bad_or_empty_results() {
        assert_eq!(
            parse("{\"text\":\"Hello, دنیا!\"}".as_bytes()).unwrap(),
            "Hello, دنیا!"
        );
        assert!(parse(br#"{"error":"not signed in"}"#).is_err());
        assert!(parse(br#"{"text":"  "}"#).is_err());
        assert!(parse(b"not json").is_err());
    }
}
