//! Host adapter for a developer's separately installed native sidebar.
use super::{PanelContext, PanelSpec, Plugin, PluginEvent, SIDEBAR, SidebarPanel};
use crate::{
    plugin_protocol::{Frame, VERSION},
    plugin_surface::Surface,
    theme,
};
use eframe::egui::{self, Event};

#[derive(Default)]
pub(super) struct Sidebar {
    surface: Surface,
    blocked: bool,
    typing: Vec<Event>,
    bounds: Option<egui::Rect>,
}

fn focus_id() -> egui::Id {
    egui::Id::unique("custom-sidebar-input")
}

impl Plugin for Sidebar {
    fn id(&self) -> &'static str {
        SIDEBAR.id
    }
    fn name(&self) -> &'static str {
        SIDEBAR.name
    }

    fn on_event(&mut self, event: &PluginEvent<'_>) {
        match event {
            PluginEvent::VaultClosed => *self = Self::default(),
            PluginEvent::FrameBegin { input_blocked, .. } => self.blocked = *input_blocked,
            PluginEvent::NoteContext { .. } => {}
        }
    }

    fn sidebar_panel(&mut self) -> Option<&mut dyn SidebarPanel> {
        Some(self)
    }
}

impl SidebarPanel for Sidebar {
    fn spec(&self) -> PanelSpec {
        PanelSpec {
            id: SIDEBAR.id,
            icon: theme::Icon::CalloutExample,
            tooltip: SIDEBAR.name,
            action_tooltip: SIDEBAR.name,
            minimum_editor_width: 480.0,
            requires_vault: false,
        }
    }

    fn raw_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.typing.clear();
        if self.blocked
            || !self.surface.keyboard_focused()
            || !ctx.memory(|m| m.has_focus(focus_id()))
        {
            return;
        }
        let mut inside = true;
        raw.events.retain(|event| {
            if let Event::PointerButton {
                pressed: true, pos, ..
            } = event
            {
                inside = self.bounds.is_some_and(|r| r.contains(*pos));
            }
            if !inside {
                return true;
            }
            match event {
                // Leave application shortcuts with the shell.
                Event::Key { key, modifiers, .. }
                    if modifiers.command
                        && !matches!(
                            key,
                            egui::Key::A
                                | egui::Key::C
                                | egui::Key::V
                                | egui::Key::X
                                | egui::Key::Y
                                | egui::Key::Z
                                | egui::Key::ArrowLeft
                                | egui::Key::ArrowRight
                        ) =>
                {
                    true
                }
                Event::Key { .. }
                | Event::Text(_)
                | Event::Paste(_)
                | Event::Copy
                | Event::Cut
                | Event::Ime(_) => {
                    self.typing.push(event.clone());
                    false
                }
                _ => true,
            }
        });
    }

    fn show(&mut self, ui: &mut egui::Ui, _context: PanelContext<'_>) {
        let path = match crate::plugin_packages::executable(SIDEBAR.id) {
            Ok(path) => path,
            Err(error) => {
                ui.label(error);
                return;
            }
        };
        let rect = ui.available_rect_before_wrap();
        self.bounds = Some(rect);
        let disabled =
            self.blocked || !ui.is_enabled() || !ui.memory(|m| m.allows_interaction(ui.layer_id()));
        // Start from an empty viewport. Never copy window titles, dropped files,
        // paths, active note text or another widget's keystrokes into this frame.
        let scale = ui.ctx().pixels_per_point();
        let mut input = ui.input(|state| {
            let mut input = egui::RawInput {
                screen_rect: Some(rect),
                time: state.raw.time,
                predicted_dt: state.raw.predicted_dt,
                focused: !disabled && state.raw.focused,
                ..Default::default()
            };
            if let Some(viewport) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
                viewport.native_pixels_per_point = Some(scale);
            }
            for event in &state.raw.events {
                match event {
                    Event::PointerMoved(pos) if !disabled && rect.contains(*pos) => {
                        input.events.push(event.clone())
                    }
                    Event::PointerMoved(_) | Event::PointerGone => {
                        input.events.push(Event::PointerGone)
                    }
                    Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers,
                    } => {
                        if !disabled && rect.contains(*pos) {
                            input.events.push(event.clone());
                        } else {
                            // A click outside relinquishes the child editor's focus.
                            input.events.push(Event::PointerButton {
                                pos: egui::pos2(-1., -1.),
                                button: *button,
                                pressed: *pressed,
                                modifiers: *modifiers,
                            });
                        }
                    }
                    Event::MouseWheel { .. }
                        if !disabled
                            && state.pointer.hover_pos().is_some_and(|p| rect.contains(p)) =>
                    {
                        input.events.push(event.clone())
                    }
                    Event::MiddleClickPaste { pos, .. } if !disabled && rect.contains(*pos) => {
                        input.events.push(event.clone())
                    }
                    _ => {}
                }
            }
            input
        });
        if !disabled {
            input.events.append(&mut self.typing);
        }
        self.surface.set_focus_id(focus_id());
        let request = Frame {
            protocol: VERSION,
            sequence: 0,
            key: Default::default(),
            vault: Default::default(),
            text: String::new(),
            selection: None,
            style: crate::plugin_protocol::wire_style(ui.style()),
            input,
            context_only: false,
            focus: false,
            disabled,
            show_drawing: false,
            font: None,
            button_outlines: Some(theme::button_outlines(ui.ctx())),
        };
        match self.surface.frame(ui, &path, request) {
            Ok(_) => {
                ui.allocate_space(ui.available_size());
            }
            Err(error) => {
                ui.label(format!("Custom panel stopped. {error}"));
                if ui.button("Restart panel").clicked() {
                    *self = Self::default();
                }
            }
        }
    }
}
