//! Small request/reply services owned by separately installed feature packages.
use crate::plugin_protocol::{self, VERSION};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

struct Connection {
    child: Option<Child>,
    requests: Option<mpsc::SyncSender<serde_json::Value>>,
    replies: mpsc::Receiver<Result<serde_json::Value, String>>,
    path: std::path::PathBuf,
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.requests.take();
        if let Some(mut child) = self.child.take() {
            std::thread::spawn(move || {
                let deadline = std::time::Instant::now() + Duration::from_secs(4);
                loop {
                    match child.try_wait() {
                        Ok(Some(_)) => return,
                        Ok(None) if std::time::Instant::now() < deadline => {
                            std::thread::sleep(Duration::from_millis(10))
                        }
                        _ => {
                            crate::plugin_job::kill_group(&mut child);
                            let _ = child.wait();
                            return;
                        }
                    }
                }
            });
        }
    }
}
#[derive(Default)]
pub struct Rpc {
    connection: Option<Connection>,
    sequence: u64,
}
impl Rpc {
    pub fn request<Q: Serialize, R: DeserializeOwned>(
        &mut self,
        id: &str,
        query: Q,
    ) -> Result<R, String> {
        let path = crate::plugin_packages::executable(id)?;
        if self
            .connection
            .as_ref()
            .is_some_and(|connection| connection.path != path)
        {
            self.connection.take();
        }
        if self.connection.is_none() {
            let mut command = Command::new(&path);
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                command.process_group(0);
            }
            let mut child = command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::inherit())
                .spawn()
                .map_err(|error| error.to_string())?;
            let mut input = child.stdin.take().ok_or("Plugin input pipe is missing")?;
            let mut output = child.stdout.take().ok_or("Plugin output pipe is missing")?;
            let (requests, incoming) = mpsc::sync_channel::<serde_json::Value>(1);
            let (outgoing, replies) = mpsc::sync_channel(1);
            std::thread::spawn(move || {
                while let Ok(request) = incoming.recv() {
                    let result = plugin_protocol::write(&mut input, &request)
                        .and_then(|()| plugin_protocol::read(&mut output));
                    let failed = result.is_err();
                    if outgoing.send(result).is_err() || failed {
                        break;
                    }
                }
            });
            self.connection = Some(Connection {
                child: Some(child),
                requests: Some(requests),
                replies,
                path,
            });
        }
        self.sequence += 1;
        let result: Result<R, String> = (|| {
            let connection = self.connection.as_ref().ok_or("Plugin is stopped")?;
            let request = serde_json::to_value((VERSION, self.sequence, query))
                .map_err(|error| error.to_string())?;
            connection
                .requests
                .as_ref()
                .ok_or("Plugin is stopped")?
                .try_send(request)
                .map_err(|error| error.to_string())?;
            let value = connection
                .replies
                .recv_timeout(Duration::from_secs(3))
                .map_err(|error| error.to_string())??;
            let (protocol, sequence, reply): (u32, u64, R) =
                serde_json::from_value(value).map_err(|error| error.to_string())?;
            if protocol != VERSION || sequence != self.sequence {
                return Err("Incompatible plugin reply".into());
            }
            Ok(reply)
        })();
        if result.is_err() {
            self.connection.take();
        }
        result
    }
}
