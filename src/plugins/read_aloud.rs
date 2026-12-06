use eframe::egui;
use rustidian::voice_account;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use super::Plugin;

pub const PLAYER_STRIP: f32 = 52.0;

#[derive(Clone, Default)]
pub struct Status {
    pub active: bool,
    pub(crate) paused_at: Option<Instant>,
    pub(crate) paused_for: Duration,
    pub index: usize,
    pub total: usize,
    pub current: String,
    pub preparing: bool,
    pub error: Option<String>,
    pub device: Option<String>,
    pub session: u64,
    pub origin: u64,
}

impl Status {
    pub(crate) fn playback_time(&self) -> Instant {
        self.paused_at.unwrap_or_else(Instant::now) - self.paused_for
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FloatingConfig {
    pub hidden: bool,
    pub pinned: bool,
    pub pos: Option<[f32; 2]>,
}

pub trait ReadAloud: Send + Sync {
    fn install(&self, ctx: &egui::Context);
    fn shutdown(&self);
    fn wait_for_closing(&self);
    fn set_speed(&self, speed: Option<f32>);
    fn speed_menu(&self, ui: &mut egui::Ui, speed: &mut Option<f32>, id: &str);
    fn warm_up(&self);
    fn speak(&self, ctx: &egui::Context, chunks: Vec<String>);
    fn space_shortcut(&self, ctx: &egui::Context);
    fn stop(&self, ctx: &egui::Context);
    fn status(&self) -> Status;
    fn selection(&self, ctx: &egui::Context) -> Option<String>;
    fn paint_speaker(&self, painter: &egui::Painter, rect: egui::Rect, color: egui::Color32);
    fn sync_floating_config(&self, settings: &voice_account::Settings);
    fn take_floating_config_changed(&self) -> Option<FloatingConfig>;
    fn floating_button_rect(
        &self,
        clip: egui::Rect,
        default_anchor: Option<egui::Pos2>,
    ) -> Option<egui::Rect>;
    fn selection_speaker_pressed(
        &self,
        ui: &egui::Ui,
        shown: egui::Id,
        speaker: egui::Id,
    ) -> Option<String>;
    fn speaker_button(&self, ui: &mut egui::Ui, rect: egui::Rect, id: egui::Id, hint: &str)
    -> bool;
    fn floating_speaker_button(
        &self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        clip: egui::Rect,
        id: egui::Id,
        hint: &str,
    ) -> bool;
    fn take_error(&self) -> Option<String>;
    fn player_visible(&self) -> bool;
    fn player_bar(&self, ctx: &egui::Context, area: egui::Rect, speed: &mut Option<f32>) -> bool;
    fn take_jump(&self) -> bool;
    fn jump_pending(&self) -> bool;
    fn mark_heard(
        &self,
        ui: &egui::Ui,
        id: egui::Id,
        source: &str,
        galley: &egui::Galley,
        origin: egui::Pos2,
    );
    fn heard_block(
        &self,
        ui: &egui::Ui,
        id: egui::Id,
        count: usize,
        texts: &dyn Fn() -> Vec<String>,
    ) -> Option<usize>;
    fn mark_heard_in(&self, ui: &egui::Ui, galley: &egui::Galley, origin: egui::Pos2);
}

struct BuiltInReadAloud;

impl ReadAloud for BuiltInReadAloud {
    fn install(&self, ctx: &egui::Context) {
        ctx.add_plugin(crate::read_aloud::SelectionWatch);
    }

    fn shutdown(&self) {
        crate::read_aloud::shutdown();
    }

    fn wait_for_closing(&self) {
        crate::read_aloud::wait_for_closing();
    }

    fn set_speed(&self, speed: Option<f32>) {
        crate::read_aloud::set_speed(speed);
    }

    fn speed_menu(&self, ui: &mut egui::Ui, speed: &mut Option<f32>, id: &str) {
        crate::read_aloud::speed_menu(ui, speed, id);
    }

    fn warm_up(&self) {
        crate::read_aloud::warm_up();
    }

    fn speak(&self, ctx: &egui::Context, chunks: Vec<String>) {
        crate::read_aloud::speak(ctx, chunks);
    }

    fn space_shortcut(&self, ctx: &egui::Context) {
        crate::read_aloud::space_shortcut(ctx);
    }

    fn stop(&self, ctx: &egui::Context) {
        crate::read_aloud::stop(ctx);
    }

    fn status(&self) -> Status {
        crate::read_aloud::status()
    }

    fn selection(&self, ctx: &egui::Context) -> Option<String> {
        crate::read_aloud::selection(ctx)
    }

    fn paint_speaker(&self, painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
        crate::read_aloud::paint_speaker(painter, rect, color);
    }

    fn sync_floating_config(&self, settings: &voice_account::Settings) {
        crate::read_aloud::sync_floating_config(settings);
    }

    fn take_floating_config_changed(&self) -> Option<FloatingConfig> {
        crate::read_aloud::take_floating_config_changed()
    }

    fn floating_button_rect(
        &self,
        clip: egui::Rect,
        default_anchor: Option<egui::Pos2>,
    ) -> Option<egui::Rect> {
        crate::read_aloud::floating_button_rect(clip, default_anchor)
    }

    fn selection_speaker_pressed(
        &self,
        ui: &egui::Ui,
        shown: egui::Id,
        speaker: egui::Id,
    ) -> Option<String> {
        crate::read_aloud::selection_speaker_pressed(ui, shown, speaker)
    }

    fn speaker_button(
        &self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        id: egui::Id,
        hint: &str,
    ) -> bool {
        crate::read_aloud::speaker_button(ui, rect, id, hint)
    }

    fn floating_speaker_button(
        &self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        clip: egui::Rect,
        id: egui::Id,
        hint: &str,
    ) -> bool {
        crate::read_aloud::floating_speaker_button(ui, rect, clip, id, hint)
    }

    fn take_error(&self) -> Option<String> {
        crate::read_aloud::take_error()
    }

    fn player_visible(&self) -> bool {
        crate::read_aloud::player_visible()
    }

    fn player_bar(&self, ctx: &egui::Context, area: egui::Rect, speed: &mut Option<f32>) -> bool {
        crate::read_aloud::player_bar(ctx, area, speed)
    }

    fn take_jump(&self) -> bool {
        crate::read_aloud::take_jump()
    }

    fn jump_pending(&self) -> bool {
        crate::read_aloud::jump_pending()
    }

    fn mark_heard(
        &self,
        ui: &egui::Ui,
        id: egui::Id,
        source: &str,
        galley: &egui::Galley,
        origin: egui::Pos2,
    ) {
        crate::read_aloud::mark_heard(ui, id, source, galley, origin);
    }

    fn heard_block(
        &self,
        ui: &egui::Ui,
        id: egui::Id,
        count: usize,
        texts: &dyn Fn() -> Vec<String>,
    ) -> Option<usize> {
        crate::read_aloud::heard_block(ui, id, count, || texts())
    }

    fn mark_heard_in(&self, ui: &egui::Ui, galley: &egui::Galley, origin: egui::Pos2) {
        crate::read_aloud::mark_heard_in(ui, galley, origin);
    }
}

static CURRENT: RwLock<Option<Arc<dyn ReadAloud>>> = RwLock::new(None);
static CLEANUP: RwLock<Option<Arc<dyn ReadAloud>>> = RwLock::new(None);

fn write<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(|error| error.into_inner())
}

fn service() -> Option<Arc<dyn ReadAloud>> {
    CURRENT
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

fn register(service: Arc<dyn ReadAloud>) {
    *write(&CURRENT) = Some(service.clone());
    *write(&CLEANUP) = Some(service);
}

fn unregister(service: &Arc<dyn ReadAloud>) {
    let mut current = write(&CURRENT);
    if current
        .as_ref()
        .is_some_and(|existing| Arc::ptr_eq(existing, service))
    {
        *current = None;
    }
}

#[derive(Clone)]
pub struct ReadAloudPlugin {
    service: Arc<dyn ReadAloud>,
}

impl Default for ReadAloudPlugin {
    fn default() -> Self {
        Self {
            service: Arc::new(BuiltInReadAloud),
        }
    }
}

impl Plugin for ReadAloudPlugin {
    fn id(&self) -> &'static str {
        "read-aloud"
    }

    fn name(&self) -> &'static str {
        "Read aloud"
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

pub fn install(ctx: &egui::Context) {
    if let Some(service) = service() {
        service.install(ctx);
    }
}

pub fn wait_for_closing() {
    let cleanup = CLEANUP
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    if let Some(service) = cleanup {
        service.wait_for_closing();
    }
}

pub fn set_speed(speed: Option<f32>) {
    if let Some(service) = service() {
        service.set_speed(speed);
    }
}

pub fn speed_menu(ui: &mut egui::Ui, speed: &mut Option<f32>, id: &str) {
    if let Some(service) = service() {
        service.speed_menu(ui, speed, id);
    }
}

pub fn warm_up() {
    if let Some(service) = service() {
        service.warm_up();
    }
}

pub fn speak(ctx: &egui::Context, chunks: Vec<String>) {
    if let Some(service) = service() {
        service.speak(ctx, chunks);
    }
}

pub fn space_shortcut(ctx: &egui::Context) {
    if let Some(service) = service() {
        service.space_shortcut(ctx);
    }
}

pub fn stop(ctx: &egui::Context) {
    if let Some(service) = service() {
        service.stop(ctx);
    }
}

pub fn status() -> Status {
    service().map_or_else(Status::default, |service| service.status())
}

pub fn selection(ctx: &egui::Context) -> Option<String> {
    service().and_then(|service| service.selection(ctx))
}

pub fn paint_speaker(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    if let Some(service) = service() {
        service.paint_speaker(painter, rect, color);
    }
}

pub fn sync_floating_config(settings: &voice_account::Settings) {
    if let Some(service) = service() {
        service.sync_floating_config(settings);
    }
}

pub fn take_floating_config_changed() -> Option<FloatingConfig> {
    service().and_then(|service| service.take_floating_config_changed())
}

pub fn floating_button_rect(
    clip: egui::Rect,
    default_anchor: Option<egui::Pos2>,
) -> Option<egui::Rect> {
    service().and_then(|service| service.floating_button_rect(clip, default_anchor))
}

pub fn selection_speaker_pressed(
    ui: &egui::Ui,
    shown: egui::Id,
    speaker: egui::Id,
) -> Option<String> {
    service().and_then(|service| service.selection_speaker_pressed(ui, shown, speaker))
}

pub fn speaker_button(ui: &mut egui::Ui, rect: egui::Rect, id: egui::Id, hint: &str) -> bool {
    service().is_some_and(|service| service.speaker_button(ui, rect, id, hint))
}

pub fn floating_speaker_button(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    clip: egui::Rect,
    id: egui::Id,
    hint: &str,
) -> bool {
    service().is_some_and(|service| service.floating_speaker_button(ui, rect, clip, id, hint))
}

pub fn take_error() -> Option<String> {
    service().and_then(|service| service.take_error())
}

pub fn player_visible() -> bool {
    service().is_some_and(|service| service.player_visible())
}

pub fn player_bar(ctx: &egui::Context, area: egui::Rect, speed: &mut Option<f32>) -> bool {
    service().is_some_and(|service| service.player_bar(ctx, area, speed))
}

pub fn take_jump() -> bool {
    service().is_some_and(|service| service.take_jump())
}

pub fn jump_pending() -> bool {
    service().is_some_and(|service| service.jump_pending())
}

pub fn mark_heard(
    ui: &egui::Ui,
    id: egui::Id,
    source: &str,
    galley: &egui::Galley,
    origin: egui::Pos2,
) {
    if let Some(service) = service() {
        service.mark_heard(ui, id, source, galley, origin);
    }
}

pub fn heard_block(
    ui: &egui::Ui,
    id: egui::Id,
    count: usize,
    texts: impl Fn() -> Vec<String>,
) -> Option<usize> {
    service().and_then(|service| service.heard_block(ui, id, count, &texts))
}

pub fn mark_heard_in(ui: &egui::Ui, galley: &egui::Galley, origin: egui::Pos2) {
    if let Some(service) = service() {
        service.mark_heard_in(ui, galley, origin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_follows_the_plugin_lifecycle() {
        let mut plugin = ReadAloudPlugin::default();
        plugin.load().unwrap();
        assert!(service().is_some());
        plugin.unload();
        assert!(service().is_none());
    }
}
