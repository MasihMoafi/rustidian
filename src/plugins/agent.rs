//! The coding-agent feature as an internal plugin.
use super::{PanelContext, PanelSpec, Plugin, PluginEvent, SidebarPanel};
use crate::{terminal_ui, theme};
use eframe::egui::{self, RichText};

#[derive(Default)]
pub struct AgentPlugin {
    panel: terminal_ui::Panel,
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
            PluginEvent::VaultClosed => self.panel = Default::default(),
            PluginEvent::FrameBegin { ctx, vault_root } => {
                if self.panel.running()
                    && let Some(root) = vault_root
                {
                    terminal_ui::write_note_context(ctx, root);
                }
            }
            PluginEvent::NoteContext {
                ctx,
                root,
                path,
                text,
                cursor,
            } => terminal_ui::note_context(ctx, root, path, text, *cursor),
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
        match context.vault_root {
            Some(root) => self.panel.show(ui, root, &context.monospace_font),
            None => {
                ui.label(RichText::new("Open a vault to use the agent").weak());
            }
        }
    }

    fn raw_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.panel.raw_input(ctx, raw);
    }

    fn focus(&mut self) {
        self.panel.focus();
    }

    fn fullscreen(&self) -> bool {
        self.panel.fullscreen
    }
}
