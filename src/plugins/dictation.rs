use super::Plugin;
use crate::dictation_service::{Dictation, Transcriber, register, unregister};
use crate::dictation_wire::{Reply, Request};
use eframe::egui;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct State {
    rpc: crate::plugin_rpc::Rpc,
    reply: Reply,
    polled: Option<Instant>,
    ctx: Option<egui::Context>,
}
impl State {
    fn request(&mut self, request: Request) -> Result<(), String> {
        let mut reply: Reply = self.rpc.request("dictation", request)?;
        if reply.result.is_none() {
            reply.result = self.reply.result.take();
        }
        self.polled = Some(Instant::now());
        let error = reply.error.clone();
        self.reply = reply;
        error.map_or(Ok(()), Err)
    }
    fn poll(&mut self) {
        if self.reply.transcribing
            && let Some(ctx) = &self.ctx
        {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
        if self
            .polled
            .is_none_or(|when| when.elapsed() >= Duration::from_millis(80))
            && let Err(error) = self.request(Request::Poll)
        {
            self.polled = Some(Instant::now());
            self.reply = Reply {
                result: (self.reply.recording || self.reply.transcribing).then_some(Err(error)),
                ..Default::default()
            };
        }
    }
}
#[derive(Default)]
struct ExternalDictation {
    state: Mutex<State>,
}
impl ExternalDictation {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }
}
impl Dictation for ExternalDictation {
    fn available(&self) -> bool {
        let mut state = self.lock();
        state.poll();
        state.reply.available
    }
    fn recording(&self) -> bool {
        let mut state = self.lock();
        state.poll();
        state.reply.recording
    }
    fn transcribing(&self) -> bool {
        let mut state = self.lock();
        state.poll();
        state.reply.transcribing
    }
    fn start(&self, transcriber: Transcriber) -> Result<(), String> {
        self.lock().request(Request::Start(transcriber))
    }
    fn finish(&self, ctx: egui::Context) -> bool {
        let mut state = self.lock();
        if !state.reply.recording {
            return false;
        }
        state.ctx = Some(ctx.clone());
        let result = state.request(Request::Finish).is_ok();
        ctx.request_repaint_after(Duration::from_millis(80));
        result
    }
    fn take_result(&self) -> Option<Result<String, String>> {
        let mut state = self.lock();
        state.poll();
        state.reply.result.take()
    }
    fn shutdown(&self) {
        let mut state = self.lock();
        if state.reply.recording || state.reply.transcribing {
            let _ = state.request(Request::Stop);
        }
        *state = State::default();
    }
}

#[derive(Clone)]
pub struct DictationPlugin {
    service: Arc<dyn Dictation>,
}

impl Default for DictationPlugin {
    fn default() -> Self {
        Self {
            service: Arc::new(ExternalDictation::default()),
        }
    }
}

impl Plugin for DictationPlugin {
    fn id(&self) -> &'static str {
        "dictation"
    }

    fn name(&self) -> &'static str {
        "Speech to text"
    }

    fn load(&mut self) -> Result<(), String> {
        register(self.service.clone());
        Ok(())
    }

    fn unload(&mut self) {
        self.service.shutdown();
        unregister(&self.service);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_follows_the_plugin_lifecycle() {
        let _lifecycle = crate::plugins::lifecycle_test_lock();
        let mut plugin = DictationPlugin::default();
        plugin.load().unwrap();
        assert!(crate::dictation_service::service().is_some());
        plugin.unload();
        assert!(crate::dictation_service::service().is_none());
    }
}
