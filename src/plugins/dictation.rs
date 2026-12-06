use super::Plugin;
use crate::dictation_service::{Dictation, Transcriber, register, unregister};
use eframe::egui;
use std::sync::{Arc, Mutex, mpsc::Receiver};

#[derive(Default)]
struct DictationState {
    recording: Option<crate::dictation::Recording>,
    result: Option<Receiver<Result<String, String>>>,
}

#[derive(Default)]
struct BuiltInDictation {
    state: Mutex<DictationState>,
}

impl BuiltInDictation {
    fn lock(&self) -> std::sync::MutexGuard<'_, DictationState> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }
}

impl Dictation for BuiltInDictation {
    fn available(&self) -> bool {
        crate::dictation::available()
    }

    fn recording(&self) -> bool {
        self.lock().recording.is_some()
    }

    fn transcribing(&self) -> bool {
        self.lock().result.is_some()
    }

    fn finish(&self, ctx: egui::Context) -> bool {
        let recording = self.lock().recording.take();
        let Some(recording) = recording else {
            return false;
        };
        let result = recording.finish(ctx);
        self.lock().result = Some(result);
        true
    }

    fn start(&self, transcriber: Transcriber) -> Result<(), String> {
        let mut state = self.lock();
        if state.recording.is_some() || state.result.is_some() {
            return Err("Transcription is still in progress.".into());
        }
        let recording = crate::dictation::Recording::start(transcriber)?;
        state.recording = Some(recording);
        Ok(())
    }

    fn take_result(&self) -> Option<Result<String, String>> {
        let mut state = self.lock();
        let result = state
            .result
            .as_ref()
            .and_then(|receiver| match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Transcription was interrupted.".into()))
                }
            });
        if result.is_some() {
            state.result = None;
        }
        result
    }

    fn shutdown(&self) {
        let (recording, result) = {
            let mut state = self.lock();
            (state.recording.take(), state.result.take())
        };
        drop(recording);
        drop(result);
    }
}

#[derive(Clone)]
pub struct DictationPlugin {
    service: Arc<dyn Dictation>,
}

impl Default for DictationPlugin {
    fn default() -> Self {
        Self {
            service: Arc::new(BuiltInDictation::default()),
        }
    }
}

impl Plugin for DictationPlugin {
    fn id(&self) -> &'static str {
        "dictation"
    }

    fn name(&self) -> &'static str {
        "Dictation"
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
