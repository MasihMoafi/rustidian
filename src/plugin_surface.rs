//! Host renderer and bounded process supervision for external native surfaces.
use crate::plugin_protocol::{self, Frame, Painted, VERSION};
use eframe::egui;
use std::{
    collections::HashMap,
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

struct Process {
    _wake: crate::plugin_repaint::Wake,
    child: Option<Child>,
    requests: Option<mpsc::SyncSender<Frame>>,
    replies: mpsc::Receiver<Result<Painted, String>>,
}
impl Drop for Process {
    fn drop(&mut self) {
        self.requests.take();
        if let Some(mut child) = self.child.take() {
            // Closing stdin lets the plugin release its terminals and jobs.
            // Reap away from the UI, with a deadline for a stuck plugin.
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
impl Process {
    fn start(executable: &Path, ctx: &egui::Context) -> Result<Self, String> {
        let wake = crate::plugin_repaint::Wake::new(ctx)?;
        let mut command = Command::new(executable);
        wake.configure(&mut command);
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
            .map_err(|e| format!("Cannot start plugin: {e}"))?;
        let mut input = child.stdin.take().ok_or("Plugin has no input pipe")?;
        let mut output = child.stdout.take().ok_or("Plugin has no output pipe")?;
        let (requests, incoming) = mpsc::sync_channel::<Frame>(1);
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
        Ok(Self {
            _wake: wake,
            child: Some(child),
            requests: Some(requests),
            replies,
        })
    }
}
#[derive(Default)]
pub struct Surface {
    process: Option<Process>,
    executable: Option<std::path::PathBuf>,
    focus_id: Option<egui::Id>,
    textures: HashMap<egui::TextureId, egui::TextureHandle>,
    last: Option<Painted>,
    pass: Option<u64>,
    sequence: u64,
    error: Option<String>,
}
impl Surface {
    pub fn context_frame(&mut self, mut request: Frame) -> Result<bool, String> {
        let Some(process) = &self.process else {
            return Ok(false);
        };
        self.sequence += 1;
        request.sequence = self.sequence;
        process
            .requests
            .as_ref()
            .ok_or("Plugin stopped")?
            .try_send(request)
            .map_err(|error| error.to_string())?;
        let reply = process
            .replies
            .recv_timeout(Duration::from_secs(2))
            .map_err(|error| error.to_string())??;
        if reply.protocol != VERSION || reply.sequence != self.sequence {
            return Err("Incompatible plugin context reply".into());
        }
        Ok(true)
    }
    pub fn set_focus_id(&mut self, id: egui::Id) {
        self.focus_id = Some(id);
    }
    pub fn keyboard_focused(&self) -> bool {
        self.last
            .as_ref()
            .is_some_and(|output| output.keyboard_focus)
    }
    pub fn fullscreen(&self) -> bool {
        self.last.as_ref().is_some_and(|output| output.fullscreen)
    }
    pub fn frame(
        &mut self,
        ui: &mut egui::Ui,
        executable: &Path,
        mut request: Frame,
    ) -> Result<(Option<String>, bool), String> {
        if self
            .executable
            .as_deref()
            .is_some_and(|active| active != executable)
        {
            *self = Self::default();
        }
        self.executable = Some(executable.to_owned());
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        let disabled = request.disabled;
        let mut edit = None;
        let pass = ui.ctx().cumulative_frame_nr();
        if self.pass != Some(pass) {
            let result: Result<Painted, String> = (|| {
                if self.process.is_none() {
                    self.process = Some(Process::start(executable, ui.ctx())?);
                }
                self.sequence += 1;
                request.sequence = self.sequence;
                let process = self.process.as_ref().ok_or("Plugin stopped")?;
                process
                    .requests
                    .as_ref()
                    .ok_or("Plugin stopped")?
                    .try_send(request)
                    .map_err(|e| e.to_string())?;
                let painted = process
                    .replies
                    .recv_timeout(Duration::from_secs(2))
                    .map_err(|e| format!("Plugin did not respond: {e}"))??;
                if painted.protocol != VERSION || painted.sequence != self.sequence {
                    return Err("Plugin returned an incompatible response".into());
                }
                Ok(painted)
            })();
            match result {
                Ok(mut painted) => {
                    if let Some(message) = painted.notice.take() {
                        crate::notices::report(ui.ctx(), message);
                    }
                    for (id, updates) in &painted.textures {
                        for delta in updates {
                            if let Some(position) = delta.pos {
                                let texture = self
                                    .textures
                                    .get_mut(id)
                                    .ok_or("Plugin patched an unknown image")?;
                                texture.set_partial(position, delta.image.clone(), delta.options);
                            } else {
                                self.textures.insert(
                                    *id,
                                    ui.ctx().load_texture(
                                        format!("plugin-{}-{id:?}", self.sequence),
                                        delta.image.clone(),
                                        delta.options,
                                    ),
                                );
                            }
                        }
                    }
                    painted.textures.clear();
                    edit = painted.text.take();
                    ui.ctx()
                        .output_mut(|output| output.append(painted.platform.clone()));
                    for command in painted.viewport_commands.drain(..) {
                        ui.ctx().send_viewport_cmd(command);
                    }
                    self.last = Some(painted);
                    self.pass = Some(pass);
                }
                Err(error) => {
                    self.process.take();
                    self.error = Some(error.clone());
                    return Err(error);
                }
            }
        }
        let Some(painted) = &self.last else {
            return Ok((None, false));
        };
        for shape in &painted.meshes {
            let texture = self
                .textures
                .get(&shape.mesh.texture_id)
                .ok_or("Plugin used an unknown image")?;
            let mut mesh = shape.mesh.clone();
            mesh.texture_id = texture.id();
            if !mesh.is_valid() {
                return Err("Plugin returned an invalid mesh".into());
            }
            ui.painter()
                .with_clip_rect(shape.clip.intersect(ui.clip_rect()))
                .add(egui::Shape::mesh(mesh));
        }
        for texture in &painted.free {
            self.textures.remove(texture);
        }
        crate::ui_probe::append(ui.ctx(), &painted.controls);
        // A focus proxy makes shell shortcuts respect text editing in the child.
        let focus = self
            .focus_id
            .unwrap_or_else(|| ui.scope_id().with("plugin-text-focus"));
        // Register the proxy every frame. A requested ID with no widget can
        // lose focus at the next pass, making shell shortcuts reopen the panel.
        let focus_response = ui.interact(
            ui.available_rect_before_wrap(),
            focus,
            egui::Sense::focusable_noninteractive(),
        );
        if !disabled && (painted.text_focus || (self.focus_id.is_some() && painted.keyboard_focus))
        {
            egui::text_edit::TextEditState::default().store(ui.ctx(), focus);
            focus_response.request_focus();
        } else if ui.memory(|memory| memory.has_focus(focus)) {
            ui.memory_mut(|memory| memory.surrender_focus(focus));
        }
        // Keep child animations, picker completion and held keys responsive.
        if painted.repaint_ms != u64::MAX {
            ui.ctx()
                .request_repaint_after(Duration::from_millis(painted.repaint_ms.max(8)));
        }
        Ok((edit, painted.fallthrough))
    }
}
