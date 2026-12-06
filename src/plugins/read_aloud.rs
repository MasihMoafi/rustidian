use super::Plugin;
use crate::read_aloud_service::{FloatingConfig, ReadAloud, Status, register, unregister};
use eframe::egui;
use rustidian::voice_account;
use std::sync::Arc;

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
        crate::read_aloud::heard_block(ui, id, count, texts)
    }

    fn mark_heard_in(&self, ui: &egui::Ui, galley: &egui::Galley, origin: egui::Pos2) {
        crate::read_aloud::mark_heard_in(ui, galley, origin);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_follows_the_plugin_lifecycle() {
        let _lifecycle = crate::plugins::lifecycle_test_lock();
        let mut plugin = ReadAloudPlugin::default();
        plugin.load().unwrap();
        assert!(crate::read_aloud_service::service().is_some());
        plugin.unload();
        assert!(crate::read_aloud_service::service().is_none());
    }
}
