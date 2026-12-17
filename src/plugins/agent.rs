//! Host adapter for the separately installed Agent terminal package.
use super::{PanelContext, PanelSpec, Plugin, PluginEvent, SidebarPanel};
use crate::{
    plugin_protocol::{Frame, VERSION},
    plugin_surface::Surface,
    theme,
};
use eframe::egui;
use std::path::PathBuf;

pub fn focus_id() -> egui::Id {
    egui::Id::unique("agent-terminal")
}
#[derive(Default)]
pub struct AgentPlugin {
    input_blocked: bool,
    surface: Surface,
    focus: bool,
    context_changed: bool,
    input: Option<egui::RawInput>,
    note: (PathBuf, String, Option<[usize; 2]>),
}
impl Plugin for AgentPlugin {
    fn id(&self) -> &'static str {
        "agent"
    }
    fn name(&self) -> &'static str {
        "Agent"
    }
    fn on_event(&mut self, event: &PluginEvent<'_>) {
        match event {
            PluginEvent::VaultClosed => *self = Self::default(),
            PluginEvent::NoteContext {
                path, text, cursor, ..
            } => {
                let selection =
                    cursor.map(|range| [range.primary.index.0, range.secondary.index.0]);
                if self.note.0 != *path || self.note.1 != *text || self.note.2 != selection {
                    self.note = (path.to_path_buf(), (*text).to_owned(), selection);
                    self.context_changed = true;
                }
            }
            PluginEvent::FrameBegin {
                ctx,
                vault_root,
                input_blocked,
            } => {
                self.input_blocked = *input_blocked;
                if self.context_changed
                    && let Some(root) = vault_root
                {
                    let frame = Frame {
                        protocol: VERSION,
                        sequence: 0,
                        key: (0, self.note.0.clone()),
                        text: self.note.1.clone(),
                        vault: root.to_path_buf(),
                        input: egui::RawInput::default(),
                        style: egui::Style::default(),
                        button_outlines: Some(theme::button_outlines(ctx)),
                        show_drawing: false,
                        disabled: true,
                        context_only: true,
                        selection: self.note.2,
                        focus: false,
                        font: None,
                    };
                    match self.surface.context_frame(frame) {
                        Ok(true) => self.context_changed = false,
                        Ok(false) => {}
                        Err(error) => {
                            crate::notices::once(ctx, "agent-context", error);
                            self.context_changed = false;
                        }
                    }
                }
            }
        }
    }
    fn sidebar_panel(&mut self) -> Option<&mut dyn SidebarPanel> {
        Some(self)
    }
}
impl SidebarPanel for AgentPlugin {
    fn spec(&self) -> PanelSpec {
        PanelSpec {
            id: "agent",
            icon: theme::Icon::Agent,
            tooltip: "Agent · Ctrl+Shift+A",
            action_tooltip: "Agent terminal · Ctrl+Shift+A",
            minimum_editor_width: 480.0,
            requires_vault: true,
        }
    }
    fn show(&mut self, ui: &mut egui::Ui, context: PanelContext<'_>) {
        let Some(vault) = context.vault_root else {
            ui.weak("Open a vault to use the agent");
            return;
        };
        let executable = match crate::plugin_packages::executable("agent") {
            Ok(path) => path,
            Err(error) => {
                ui.label(error);
                return;
            }
        };
        let mut input = self
            .input
            .take()
            .unwrap_or_else(|| ui.input(|input| input.raw.clone()));
        // The terminal sends Ctrl+V and the agent reads the system clipboard.
        // Keep the event in order without serializing screenshot pixels into the frame.
        for event in &mut input.events {
            if let egui::Event::PasteImage(image) = event {
                *image = egui::ColorImage::filled([1, 1], egui::Color32::TRANSPARENT).into();
            }
        }
        input.screen_rect = Some(ui.available_rect_before_wrap());
        self.surface.set_focus_id(focus_id());
        let frame = Frame {
            protocol: VERSION,
            sequence: 0,
            key: (0, self.note.0.clone()),
            text: self.note.1.clone(),
            vault: vault.to_owned(),
            input,
            style: crate::plugin_protocol::wire_style(ui.style()),
            button_outlines: Some(theme::button_outlines(ui.ctx())),
            show_drawing: false,
            disabled: self.input_blocked || !ui.is_enabled(),
            context_only: false,
            selection: self.note.2,
            focus: std::mem::take(&mut self.focus),
            font: Some(context.monospace_font),
        };
        match self.surface.frame(ui, &executable, frame) {
            Ok(_) => {
                ui.allocate_space(ui.available_size());
            }
            Err(error) => {
                ui.label(format!("Agent stopped: {error}"));
                if ui.button("Restart Agent").clicked() {
                    self.surface = Surface::default();
                }
            }
        }
    }
    fn raw_input(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.input = Some(raw.clone());
        if !self.input_blocked && self.surface.keyboard_focused() {
            raw.events.retain(|event| match event {
                egui::Event::Key {
                    key: egui::Key::A,
                    modifiers,
                    ..
                } if modifiers.command && modifiers.shift => true,
                egui::Event::Key {
                    key: egui::Key::BrowserBack | egui::Key::BrowserForward,
                    ..
                } => true,
                egui::Event::Key { .. }
                | egui::Event::Text(_)
                | egui::Event::Paste(_)
                | egui::Event::PasteImage(_)
                | egui::Event::Copy
                | egui::Event::Cut => false,
                _ => true,
            });
        }
    }
    fn focus(&mut self) {
        self.focus = true;
    }
    fn fullscreen(&self) -> bool {
        self.surface.fullscreen()
    }
}
