//! Microphone recording and transcription, kept off the UI thread.
use crate::dictation_service::Transcriber;
use eframe::egui;
use rustidian::voice_account;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{
    Arc, Mutex, PoisonError,
    mpsc::{self, Receiver},
};
use std::time::Duration;
use tempfile::NamedTempFile;

pub struct Recording {
    child: Option<Child>,
    wav: NamedTempFile,
    transcriber: Option<Transcriber>,
}

#[derive(Default)]
struct Job {
    state: Mutex<JobState>,
}

#[derive(Default)]
struct JobState {
    cancelled: bool,
    child: Option<(Child, bool)>,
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
        self.job.cancel();
    }
}

impl Job {
    fn lock(&self) -> std::sync::MutexGuard<'_, JobState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn cancel(&self) {
        let mut state = self.lock();
        state.cancelled = true;
        if let Some((child, group)) = &mut state.child {
            #[cfg(unix)]
            if *group
                && let Some(pid) = i32::try_from(child.id())
                    .ok()
                    .and_then(rustix::process::Pid::from_raw)
            {
                let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
            }
            #[cfg(not(unix))]
            let _ = group;
            let _ = child.kill();
        }
    }

    fn check(&self) -> Result<(), String> {
        if self.lock().cancelled {
            Err("Transcription was cancelled.".into())
        } else {
            Ok(())
        }
    }

    fn stop_recording(&self, mut child: Child) -> Result<(), String> {
        let mut state = self.lock();
        if state.cancelled {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Transcription was cancelled.".into());
        }
        match child.try_wait() {
            Ok(Some(_)) => {
                return Err("Microphone recording stopped. Check the microphone.".into());
            }
            Ok(None) => {}
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Microphone recording failed.".into());
            }
        }
        #[cfg(unix)]
        let stopped = i32::try_from(child.id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .is_some_and(|pid| {
                rustix::process::kill_process(pid, rustix::process::Signal::INT).is_ok()
            });
        #[cfg(not(unix))]
        let stopped = child.kill().is_ok();
        if !stopped {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Could not stop the microphone.".into());
        }
        state.child = Some((child, false));
        drop(state);
        self.wait().map(|_| ())
    }

    fn wait(&self) -> Result<ExitStatus, String> {
        loop {
            {
                let mut state = self.lock();
                let Some((child, _)) = state.child.as_mut() else {
                    return Err("Transcription was interrupted.".into());
                };
                match child.try_wait() {
                    Ok(Some(status)) => {
                        state.child = None;
                        if state.cancelled {
                            return Err("Transcription was cancelled.".into());
                        }
                        return Ok(status);
                    }
                    Ok(None) => {}
                    Err(_) => {
                        if let Some((mut child, _)) = state.child.take() {
                            let _ = child.kill();
                            let _ = child.wait();
                        }
                        return Err("Transcription was interrupted.".into());
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn output(&self, command: &mut Command) -> Result<(ExitStatus, Vec<u8>), String> {
        command.stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let stdout = {
            let mut state = self.lock();
            if state.cancelled {
                return Err("Transcription was cancelled.".into());
            }
            let mut child = command.spawn().map_err(|error| error.to_string())?;
            let stdout = child.stdout.take().ok_or("Could not read transcription output.")?;
            state.child = Some((child, true));
            stdout
        };
        let reader = std::thread::spawn(move || {
            let mut output = Vec::new();
            let mut stdout = stdout;
            stdout.read_to_end(&mut output).map(|_| output)
        });
        let status = self.wait()?;
        let output = reader
            .join()
            .map_err(|_| "Could not read transcription output.")?
            .map_err(|_| "Could not read transcription output.")?;
        Ok((status, output))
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
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = trash::delete(self.wav.path());
    }
}

impl Recording {
    pub fn start(transcriber: Transcriber) -> Result<Self, String> {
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
                let transcriber = self.transcriber.take().ok_or("No transcription engine selected.")?;
                let backend = match transcriber {
                    Transcriber::OpenRouter { route, model } => {
                        let wav = std::fs::read(self.wav.path())
                            .map_err(|_| "Could not read the recording.")?;
                        worker_job.check()?;
                        let result = voice_account::transcribe(&route, &model, &wav);
                        worker_job.check()?;
                        return result;
                    }
                    Transcriber::WhisperType(backend) => backend.command(),
                };
                if backend != "codex" && std::env::var_os("RUSTIDIAN_DICTATION_COMMAND").is_none() {
                    return transcribe_local(self.wav.path(), backend, &worker_job);
                }
                let program = std::env::var_os("RUSTIDIAN_DICTATION_COMMAND")
                    .unwrap_or_else(|| "whispertype".into());
                let mut command = Command::new(program);
                command
                    .arg("transcribe")
                    .arg(self.wav.path())
                    .env("WHISPERTYPE_BACKEND", backend);
                let (status, stdout) = worker_job
                    .output(&mut command)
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

// WhisperType's `transcribe FILE` currently routes non-Codex backends to
// OpenRouter, so use the same local engines and models as its recorder.
fn transcribe_local(wav: &std::path::Path, backend: &str, job: &Job) -> Result<String, String> {
    let executable = executable(std::ffi::OsStr::new("whispertype"))
        .and_then(|path| path.canonicalize().ok())
        .ok_or("WhisperType was not found.")?;
    let root = executable.parent().ok_or("WhisperType was not found.")?;
    let (mut command, libraries) = if backend == "local" {
        let base = root.join("whisper.cpp");
        let build = [base.join("build-whispertype"), base.join("build")]
            .into_iter()
            .find(|dir| dir.join("bin/whisper-cli").is_file())
            .ok_or("Local Whisper is not installed.")?;
        let mut command = Command::new(build.join("bin/whisper-cli"));
        command
            .arg("-m")
            .arg(base.join("models/ggml-medium.en.bin"))
            .arg("-f")
            .arg(wav)
            .args(["-nt", "-l", "en"]);
        let libs = ["bin", "src", "ggml/src", "ggml/src/ggml-cuda"].map(|part| build.join(part));
        (command, libs.to_vec())
    } else {
        let base = root.join("parakeet.cpp");
        let executable = [
            base.join("build/bin/parakeet-cli"),
            base.join("build/examples/cli/parakeet-cli"),
        ]
        .into_iter()
        .find(|path| path.is_file())
        .ok_or("Local Parakeet is not installed.")?;
        let mut command = Command::new(executable);
        command
            .arg("transcribe")
            .arg("--model")
            .arg(base.join("models/tdt-0.6b-v2-f16.gguf"))
            .arg("--input")
            .arg(wav)
            .env("PARAKEET_DEVICE", "CUDA0");
        (
            command,
            vec![
                base.join("build/third_party/ggml/src"),
                base.join("build/third_party/ggml/src/ggml-cuda"),
            ],
        )
    };
    let mut paths = libraries;
    paths.extend(std::env::split_paths(
        &std::env::var_os("LD_LIBRARY_PATH").unwrap_or_default(),
    ));
    if let Ok(paths) = std::env::join_paths(paths) {
        command.env("LD_LIBRARY_PATH", paths);
    }
    command.env("CUDA_VISIBLE_DEVICES", "0");
    let (status, stdout) = job
        .output(&mut command)
        .map_err(|_| "Could not start the local transcription model.")?;
    if !status.success() {
        return Err("Local transcription failed. Check the WhisperType model.".into());
    }
    let text = String::from_utf8_lossy(&stdout);
    let cleaned = text
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !["ggml_", "[parakeet]", "pk::", "system_info:"]
                    .iter()
                    .any(|prefix| line.starts_with(prefix))
        })
        .collect::<Vec<_>>()
        .join(" ");
    if cleaned.is_empty() {
        Err("No speech was transcribed.".into())
    } else {
        Ok(cleaned)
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

    #[cfg(unix)]
    #[test]
    fn cancelling_a_transcription_stops_its_process() {
        use super::{Arc, Command, Duration, Job, mpsc};
        use std::time::Instant;

        let job = Arc::new(Job::default());
        let worker_job = Arc::clone(&job);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = worker_job.output(Command::new("sh").args(["-c", "exec sleep 30"]));
            let _ = sender.send(result);
        });

        let deadline = Instant::now() + Duration::from_secs(3);
        while job.lock().child.is_none() {
            assert!(Instant::now() < deadline, "transcription did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        job.cancel();
        assert!(receiver.recv_timeout(Duration::from_secs(3)).unwrap().is_err());
        assert!(job.lock().child.is_none());
    }
}
