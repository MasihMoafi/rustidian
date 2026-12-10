//! Cancellable child processes owned by speech features.
use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Job {
    cancelled: AtomicBool,
    state: Arc<Mutex<JobState>>,
}

#[derive(Default)]
struct JobState {
    child: Option<(Child, bool)>,
}

pub(crate) fn kill_group(child: &mut Child) {
    #[cfg(unix)]
    if let Some(pid) = i32::try_from(child.id())
        .ok()
        .and_then(rustix::process::Pid::from_raw)
    {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    let _ = child.kill();
}

fn poll_child(child: &mut Child, group: bool) -> std::io::Result<Option<ExitStatus>> {
    #[cfg(target_os = "linux")]
    if group {
        use rustix::process::{WaitId, WaitIdOptions, waitid};
        let pid = i32::try_from(child.id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .ok_or_else(|| std::io::Error::other("Invalid child process."))?;
        let state = waitid(
            WaitId::Pid(pid),
            WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
        )
        .map_err(|error| std::io::Error::from_raw_os_error(error.raw_os_error()))?;
        if state.is_none() {
            return Ok(None);
        }
        // The unreaped leader reserves the process-group ID while we stop any
        // recorder wrapper descendants, so this cannot target a reused ID.
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = group;
    child.try_wait()
}

impl Job {
    fn lock(&self) -> std::sync::MutexGuard<'_, JobState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn cancel(&self) {
        if self.cancelled.swap(true, Ordering::SeqCst) {
            return;
        }
        let state = Arc::clone(&self.state);
        std::thread::spawn(move || {
            let mut state = state.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((child, group)) = &mut state.child {
                if *group {
                    kill_group(child);
                } else {
                    let _ = child.kill();
                }
            }
        });
    }

    /// The external service must signal owned jobs before its process exits.
    #[allow(dead_code)] // Used by independently compiled service packages.
    pub(crate) fn cancel_now(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        let mut state = self.lock();
        if let Some((child, group)) = &mut state.child {
            if *group {
                kill_group(child);
            } else {
                let _ = child.kill();
            }
        }
    }

    pub(crate) fn check(&self) -> Result<(), String> {
        if self.cancelled.load(Ordering::SeqCst) {
            Err("Transcription was cancelled.".into())
        } else {
            Ok(())
        }
    }

    pub(crate) fn stop_recording(&self, mut child: Child) -> Result<(), String> {
        let mut state = self.lock();
        if self.cancelled.load(Ordering::SeqCst) {
            kill_group(&mut child);
            let _ = child.wait();
            return Err("Transcription was cancelled.".into());
        }
        match poll_child(&mut child, true) {
            Ok(Some(_)) => {
                return Err("Microphone recording stopped. Check the microphone.".into());
            }
            Ok(None) => {}
            Err(_) => {
                kill_group(&mut child);
                let _ = child.wait();
                return Err("Microphone recording failed.".into());
            }
        }
        #[cfg(unix)]
        let stopped = i32::try_from(child.id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .is_some_and(|pid| {
                rustix::process::kill_process_group(pid, rustix::process::Signal::INT).is_ok()
            });
        #[cfg(not(unix))]
        let stopped = child.kill().is_ok();
        if !stopped {
            kill_group(&mut child);
            let _ = child.wait();
            return Err("Could not stop the microphone.".into());
        }
        state.child = Some((child, true));
        if self.cancelled.load(Ordering::SeqCst)
            && let Some((child, _)) = &mut state.child
        {
            kill_group(child);
        }
        drop(state);
        self.wait().map(|_| ())
    }

    fn wait(&self) -> Result<ExitStatus, String> {
        loop {
            {
                let mut state = self.lock();
                let Some((child, group)) = state.child.as_mut() else {
                    return Err("Transcription was interrupted.".into());
                };
                if self.cancelled.load(Ordering::SeqCst) {
                    if *group {
                        kill_group(child);
                    } else {
                        let _ = child.kill();
                    }
                }
                match poll_child(child, *group) {
                    Ok(Some(status)) => {
                        state.child = None;
                        if self.cancelled.load(Ordering::SeqCst) {
                            return Err("Transcription was cancelled.".into());
                        }
                        return Ok(status);
                    }
                    Ok(None) => {}
                    Err(_) => {
                        if let Some((mut child, group)) = state.child.take() {
                            if group {
                                kill_group(&mut child);
                            } else {
                                let _ = child.kill();
                            }
                            let _ = child.wait();
                        }
                        return Err("Transcription was interrupted.".into());
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub(crate) fn output(
        &self,
        command: &mut Command,
        input: Option<&[u8]>,
    ) -> Result<(ExitStatus, Vec<u8>), String> {
        const MAX_OUTPUT: u64 = 65 * 1024 * 1024;
        command.stdout(Stdio::piped()).stderr(Stdio::null());
        command.stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        });
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let (stdout, mut stdin) = {
            let mut state = self.lock();
            if self.cancelled.load(Ordering::SeqCst) {
                return Err("Transcription was cancelled.".into());
            }
            let mut child = command.spawn().map_err(|error| error.to_string())?;
            let Some(stdout) = child.stdout.take() else {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Could not read process output.".into());
            };
            let stdin = child.stdin.take();
            state.child = Some((child, true));
            if self.cancelled.load(Ordering::SeqCst)
                && let Some((child, _)) = &mut state.child
            {
                kill_group(child);
            }
            (stdout, stdin)
        };
        let reader = std::thread::spawn(move || {
            let mut output = Vec::new();
            let mut stdout = stdout.take(MAX_OUTPUT + 1);
            stdout.read_to_end(&mut output).map(|_| output)
        });
        if let Some(input) = input
            && stdin
                .as_mut()
                .is_none_or(|stdin| stdin.write_all(input).is_err())
        {
            self.cancel();
            let _ = self.wait();
            let _ = reader.join();
            return Err("Could not send process input.".into());
        }
        // Keep stdin open until the child finishes; a worker can detect parent exit by EOF.
        let status = self.wait();
        drop(stdin);
        let output = reader
            .join()
            .map_err(|_| "Could not read process output.")?
            .map_err(|_| "Could not read process output.")?;
        if output.len() as u64 > MAX_OUTPUT {
            return Err("Process output was too large.".into());
        }
        Ok((status?, output))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn cancellation_before_spawn_prevents_a_process_from_starting() {
        use super::{Command, Job};

        let job = Job::default();
        job.cancel();
        assert!(
            job.output(&mut Command::new("this-program-must-not-start"), None)
                .is_err()
        );
        assert!(job.lock().child.is_none());
    }

    #[cfg(unix)]
    #[test]
    fn cancellation_during_registration_stops_the_late_child() {
        use super::{Command, Duration, Job};
        use std::os::unix::process::CommandExt;
        use std::time::Instant;

        let job = Job::default();
        let mut state = job.lock();
        job.cancel();
        let child = Command::new("sh")
            .args(["-c", "exec sleep 30"])
            .process_group(0)
            .spawn()
            .unwrap();
        state.child = Some((child, true));
        drop(state);

        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let mut state = job.lock();
            if state
                .child
                .as_mut()
                .unwrap()
                .0
                .try_wait()
                .unwrap()
                .is_some()
            {
                break;
            }
            drop(state);
            assert!(Instant::now() < deadline, "late child was not stopped");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[cfg(unix)]
    #[test]
    fn cancelling_a_transcription_stops_its_process() {
        use super::{Command, Duration, Job};
        use std::sync::{Arc, mpsc};
        use std::time::Instant;

        let job = Arc::new(Job::default());
        let worker_job = Arc::clone(&job);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = worker_job.output(Command::new("sh").args(["-c", "exec sleep 30"]), None);
            let _ = sender.send(result);
        });

        let deadline = Instant::now() + Duration::from_secs(3);
        while job.lock().child.is_none() {
            assert!(Instant::now() < deadline, "transcription did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        job.cancel();
        assert!(
            receiver
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
                .is_err()
        );
        assert!(job.lock().child.is_none());
    }
}
