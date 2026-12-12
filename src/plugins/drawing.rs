//! Drawboard adapter. The canvas implementation is loaded from its package.
use super::{DocumentRender, DocumentRenderer, Plugin};
use crate::{
    plugin_protocol::{Frame, VERSION},
    plugin_surface::Surface,
};
use rustidian::vault::Document;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct DrawingPlugin {
    input_blocked: bool,
    states: HashMap<(u64, PathBuf), (Surface, bool)>,
}
impl Plugin for DrawingPlugin {
    fn id(&self) -> &'static str {
        "drawing"
    }
    fn name(&self) -> &'static str {
        "Drawboard"
    }
    fn document_renderer(&mut self) -> Option<&mut dyn DocumentRenderer> {
        Some(self)
    }
    fn on_event(&mut self, event: &super::PluginEvent<'_>) {
        match event {
            super::PluginEvent::VaultClosed => self.states.clear(),
            super::PluginEvent::FrameBegin { input_blocked, .. } => {
                self.input_blocked = *input_blocked
            }
            _ => {}
        }
    }
}
impl DocumentRenderer for DrawingPlugin {
    fn render(
        &mut self,
        ui: &mut eframe::egui::Ui,
        key: &(u64, PathBuf),
        document: &mut Document,
        vault_root: &Path,
    ) -> DocumentRender {
        if !rustidian::excalidraw::is_drawing(&document.path, &document.text) {
            return DocumentRender::NotHandled;
        }
        let (surface, markdown) = self.states.entry(key.clone()).or_default();
        if *markdown {
            if ui.button("Drawing").clicked() {
                *markdown = false;
            }
            return DocumentRender::Fallthrough;
        }
        let executable = match crate::plugin_packages::executable("drawing") {
            Ok(path) => path,
            Err(error) => {
                ui.label(error);
                return DocumentRender::Fallthrough;
            }
        };
        let before = document.text.clone();
        let mut input = ui.input(|input| input.raw.clone());
        input.events = ui.input(|input| input.events.clone());
        input.screen_rect = Some(ui.available_rect_before_wrap());
        let request = Frame {
            protocol: VERSION,
            sequence: 0,
            key: key.clone(),
            text: before.clone(),
            vault: vault_root.to_owned(),
            input,
            style: crate::plugin_protocol::wire_style(ui.style()),
            button_outlines: Some(crate::theme::button_outlines(ui.ctx())),
            show_drawing: true,
            disabled: self.input_blocked || !ui.is_enabled(),
            context_only: false,
            selection: None,
            focus: false,
            font: None,
        };
        match surface.frame(ui, &executable, request) {
            Ok((edit, fallthrough)) => {
                if !self.input_blocked && ui.is_enabled() && !fallthrough {
                    // The child consumes these for canvas zoom. Its input state
                    // is separate, so also reserve them here before egui's
                    // end-of-pass application zoom handles the same keys.
                    ui.input_mut(|input| {
                        for key in [
                            eframe::egui::Key::Num0,
                            eframe::egui::Key::Plus,
                            eframe::egui::Key::Equals,
                            eframe::egui::Key::Minus,
                        ] {
                            input.consume_key(eframe::egui::Modifiers::COMMAND, key);
                        }
                    });
                }
                *markdown = fallthrough;
                let changed = if let Some(text) = edit {
                    if document.text != before {
                        return DocumentRender::Handled { changed: false };
                    }
                    document.text = text;
                    document.text != before
                } else {
                    false
                };
                ui.allocate_space(ui.available_size());
                DocumentRender::Handled { changed }
            }
            Err(error) => {
                use crate::theme::{self, Icon, Kind, space};
                ui.vertical_centered(|ui| {
                    ui.add_space(((ui.available_height() - 190.0) * 0.4).max(0.0));
                    ui.add(
                        theme::icon_image(Icon::Edit, theme::accent(ui))
                            .fit_to_exact_size(eframe::egui::Vec2::splat(28.0)),
                    );
                    ui.add_space(space::M);
                    ui.heading("Drawboard stopped");
                    ui.add_space(space::XS);
                    ui.label("Your drawing is still in this note.");
                    ui.add_space(space::L);
                    let restart = theme::button(ui, "Restart Drawboard", Kind::Primary);
                    crate::ui_probe::record(ui.ctx(), "drawing-plugin-restart", restart.rect);
                    ui.add_space(space::XS);
                    let source = theme::button(ui, "Open as Markdown", Kind::Ghost);
                    crate::ui_probe::record(ui.ctx(), "drawing-plugin-source", source.rect);
                    if restart.clicked() || source.clicked() {
                        *surface = Surface::default();
                        *markdown = source.clicked();
                        ui.ctx().request_repaint();
                    }
                    let id = ui.make_persistent_id(("drawing-error-details", key));
                    let mut expanded = ui.data_mut(|d| d.get_temp::<bool>(id).unwrap_or_default());
                    let details = ui.link(if expanded {
                        "Hide technical details"
                    } else {
                        "Show technical details"
                    });
                    crate::ui_probe::record(ui.ctx(), "drawing-error-details", details.rect);
                    if details.clicked() {
                        expanded = !expanded;
                        ui.data_mut(|d| d.insert_temp(id, expanded));
                    }
                    if expanded {
                        let message = ui.label(error);
                        crate::ui_probe::record(ui.ctx(), "drawing-error-message", message.rect);
                    }
                });
                DocumentRender::Handled { changed: false }
            }
        }
    }
}
