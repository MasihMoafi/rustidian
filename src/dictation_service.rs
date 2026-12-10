use eframe::egui;
use rustidian::voice_account::{DictationBackend, Route};
use std::sync::{Arc, RwLock};

#[derive(serde::Serialize, serde::Deserialize)]
pub enum Transcriber {
    WhisperType(DictationBackend),
    OpenRouter { route: Route, model: String },
}

pub trait Dictation: Send + Sync {
    fn available(&self) -> bool;
    fn recording(&self) -> bool;
    fn transcribing(&self) -> bool;
    fn finish(&self, ctx: egui::Context) -> bool;
    fn start(&self, transcriber: Transcriber) -> Result<(), String>;
    fn take_result(&self) -> Option<Result<String, String>>;
    fn shutdown(&self);
}

static CURRENT: RwLock<Option<Arc<dyn Dictation>>> = RwLock::new(None);

fn write<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(|error| error.into_inner())
}

pub(crate) fn service() -> Option<Arc<dyn Dictation>> {
    CURRENT
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

pub(crate) fn register(service: Arc<dyn Dictation>) {
    *write(&CURRENT) = Some(service);
}

pub(crate) fn unregister(service: &Arc<dyn Dictation>) {
    let mut current = write(&CURRENT);
    if current
        .as_ref()
        .is_some_and(|existing| Arc::ptr_eq(existing, service))
    {
        *current = None;
    }
}

pub fn available() -> bool {
    service().is_some_and(|service| service.available())
}

pub fn recording() -> bool {
    service().is_some_and(|service| service.recording())
}

pub fn transcribing() -> bool {
    service().is_some_and(|service| service.transcribing())
}

pub fn finish(ctx: egui::Context) -> bool {
    service().is_some_and(|service| service.finish(ctx))
}

pub fn start(transcriber: Transcriber) -> Result<(), String> {
    match service() {
        Some(service) => service.start(transcriber),
        None => Err("The Dictation feature is not available.".into()),
    }
}

pub fn take_result() -> Option<Result<String, String>> {
    service().and_then(|service| service.take_result())
}
