//! Rustidian's internal plugin kernel.
//!
//! The kernel follows the Harness model in miniature: features are isolated
//! plugins, the host composes them in an explicit order, and their visible
//! contributions are capabilities rather than hard-coded calls in the shell.
//! Removing a plugin removes every capability it contributed; `unload` is the
//! feature's place to stop external work before that happens.
mod agent;
mod dictation;
mod drawing;
mod read_aloud;
mod sidebar;

use crate::theme;
use eframe::egui;
use rustidian::vault::Document;
use std::path::{Path, PathBuf};

pub use agent::AgentPlugin;
pub use agent::focus_id as agent_focus_id;
pub use dictation::DictationPlugin;
pub use drawing::DrawingPlugin;
pub use read_aloud::ReadAloudPlugin;

/// Static built-in plugin catalog entry. Built-in versions move with the app,
/// so installing one always installs the latest version shipped by Rustidian.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PluginInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub version: &'static str,
}

pub const BUILT_IN_PLUGINS: [PluginInfo; 4] = [
    PluginInfo {
        id: "drawing",
        name: "Drawboard",
        description: "Open and edit Excalidraw drawings inside the vault.",
        version: env!("CARGO_PKG_VERSION"),
    },
    PluginInfo {
        id: "read-aloud",
        name: "Read aloud",
        description: "Read notes aloud with local or connected voices.",
        version: env!("CARGO_PKG_VERSION"),
    },
    PluginInfo {
        id: "dictation",
        name: "Speech to text",
        description: "Type into the editor with speech dictation.",
        version: env!("CARGO_PKG_VERSION"),
    },
    PluginInfo {
        id: "agent",
        name: "Agent",
        description: "Run coding-agent chats in the right sidebar.",
        version: env!("CARGO_PKG_VERSION"),
    },
];

/// The optional slot is populated only by an explicitly installed package.
pub const SIDEBAR: PluginInfo = PluginInfo {
    id: "sidebar",
    name: "Custom panel",
    description: "An independently installed Rust panel in the right sidebar.",
    version: env!("CARGO_PKG_VERSION"),
};

pub fn catalog() -> impl Iterator<Item = PluginInfo> {
    BUILT_IN_PLUGINS.into_iter().chain([SIDEBAR])
}

pub fn built_in_plugin(id: &str) -> Option<Box<dyn Plugin>> {
    match id {
        "drawing" => Some(Box::new(DrawingPlugin::default())),
        "read-aloud" => Some(Box::new(ReadAloudPlugin::default())),
        "dictation" => Some(Box::new(DictationPlugin::default())),
        "agent" => Some(Box::new(AgentPlugin::default())),
        id if id == SIDEBAR.id => Some(Box::new(sidebar::Sidebar::default())),
        _ => None,
    }
}

/// The shell's built-in Outline/Backlinks/Outgoing panels. Plugin panels are
/// numbered after these so existing saved workspaces keep their meaning.
pub const CORE_PANEL_COUNT: usize = 3;

/// A right-sidebar panel contributed by a plugin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PanelSpec {
    pub id: &'static str,
    pub icon: theme::Icon,
    pub tooltip: &'static str,
    /// The fuller tooltip for the shell's panel launcher button.
    pub action_tooltip: &'static str,
    /// The narrowest editor width that may remain while this panel is open.
    pub minimum_editor_width: f32,
    /// Whether the shell may open the panel before a vault is loaded.
    pub requires_vault: bool,
}

/// Narrow context a sidebar plugin needs. It deliberately is not the whole
/// application: feature plugins receive capabilities, not shell ownership.
pub struct PanelContext<'a> {
    pub vault_root: Option<&'a Path>,
    pub monospace_font: egui::FontId,
}

pub trait SidebarPanel {
    fn spec(&self) -> PanelSpec;
    fn show(&mut self, ui: &mut egui::Ui, context: PanelContext<'_>);
    fn raw_input(&mut self, _ctx: &egui::Context, _raw: &mut egui::RawInput) {}
    fn focus(&mut self) {}
    fn fullscreen(&self) -> bool {
        false
    }
}

/// How a document plugin wants the shell to continue after its hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentRender {
    /// This plugin does not handle the document.
    NotHandled,
    /// The plugin rendered the whole document view. `changed` means the
    /// serialized Markdown changed and the tab must be marked edited.
    Handled { changed: bool },
    /// The plugin drew only its own chrome (for example a switch back to the
    /// drawing); the shell must render its normal Markdown editor below it.
    Fallthrough,
}

pub trait DocumentRenderer {
    fn render(
        &mut self,
        ui: &mut egui::Ui,
        key: &(u64, PathBuf),
        document: &mut Document,
        vault_root: &Path,
    ) -> DocumentRender;
}

/// Typed events the shell publishes to plugins. These are borrowed facts about
/// the current frame; plugins must copy anything they need to keep.
pub enum PluginEvent<'a> {
    /// The shell is about to replace or close the current vault.
    VaultClosed,
    /// Beginning of a UI frame. Agent-like features use this to flush cheap
    /// context only when they are actually running.
    FrameBegin {
        ctx: &'a egui::Context,
        vault_root: Option<&'a Path>,
        input_blocked: bool,
    },
    /// The visible note, cursor line and selection changed or were redrawn.
    NoteContext {
        path: &'a Path,
        text: &'a str,
        cursor: Option<egui::text::CCursorRange>,
    },
}

/// One internal feature plugin. Capabilities are queried through the trait
/// object, so unloading the plugin object reverses everything it contributes.
pub trait Plugin {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    /// Start external resources. A failed load is unloaded before the error
    /// is returned, so partially started work cannot leak into the shell.
    fn load(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// Stop external resources before the contribution object disappears.
    fn unload(&mut self) {}
    fn on_event(&mut self, _event: &PluginEvent<'_>) {}
    fn sidebar_panel(&mut self) -> Option<&mut dyn SidebarPanel> {
        None
    }
    fn document_renderer(&mut self) -> Option<&mut dyn DocumentRenderer> {
        None
    }
}

/// Ordered composition root. The order is part of the product contract, like
/// Harness's bundles and profile layers; later plugins do not accidentally
/// reorder existing panels or document renderers.
#[derive(Default)]
pub struct PluginHost {
    plugins: Vec<Box<dyn Plugin>>,
}

impl Drop for PluginHost {
    fn drop(&mut self) {
        while let Some(id) = self.plugins.last().map(|plugin| plugin.id().to_owned()) {
            self.unload(&id);
        }
    }
}

impl PluginHost {
    /// An installed sidebar follows the bundled features in the catalog.
    pub fn built_in(removed: &[String], disabled: &[String]) -> Result<Self, String> {
        let mut host = Self::default();
        for info in catalog() {
            if removed.iter().any(|id| id == info.id) || disabled.iter().any(|id| id == info.id) {
                continue;
            }
            if let Some(plugin) = built_in_plugin(info.id) {
                host.load(plugin)?;
            }
        }
        Ok(host)
    }

    pub fn load(&mut self, mut plugin: Box<dyn Plugin>) -> Result<(), String> {
        if let Err(error) = plugin.load() {
            let error = format!("{} ({}): {error}", plugin.name(), plugin.id());
            plugin.unload();
            return Err(error);
        }
        self.plugins.push(plugin);
        Ok(())
    }

    /// Load a catalog plugin back into the catalog's explicit composition order.
    pub fn load_built_in(&mut self, mut plugin: Box<dyn Plugin>) -> Result<(), String> {
        let Some(order) = BUILT_IN_PLUGINS
            .iter()
            .position(|info| info.id == plugin.id())
        else {
            return self.load(plugin);
        };
        if let Err(error) = plugin.load() {
            let error = format!("{} ({}): {error}", plugin.name(), plugin.id());
            plugin.unload();
            return Err(error);
        }
        fn catalog_order(id: &str) -> usize {
            BUILT_IN_PLUGINS
                .iter()
                .position(|info| info.id == id)
                .unwrap_or(usize::MAX)
        }
        let position = self
            .plugins
            .iter()
            .position(|existing| catalog_order(existing.id()) > order)
            .unwrap_or(self.plugins.len());
        self.plugins.insert(position, plugin);
        Ok(())
    }

    pub fn is_loaded(&self, id: &str) -> bool {
        self.plugins.iter().any(|plugin| plugin.id() == id)
    }

    /// Unload and remove one plugin. Because panels/renderers are borrowed
    /// capabilities of the object, removing it reverses every contribution.
    pub fn unload(&mut self, id: &str) -> bool {
        let Some(index) = self.plugins.iter().position(|plugin| plugin.id() == id) else {
            return false;
        };
        let mut plugin = self.plugins.remove(index);
        plugin.unload();
        true
    }

    pub fn dispatch(&mut self, event: &PluginEvent<'_>) {
        for plugin in &mut self.plugins {
            plugin.on_event(event);
        }
    }

    /// Plugin-panel ordinal (not the shell's persisted right-tab number).
    pub fn panel_index(&mut self, id: &str) -> Option<usize> {
        let mut ordinal = 0;
        for plugin in &mut self.plugins {
            if let Some(panel) = plugin.sidebar_panel() {
                if panel.spec().id == id {
                    return Some(ordinal);
                }
                ordinal += 1;
            }
        }
        None
    }

    /// The shell right-tab number for a plugin panel, preserving the three
    /// built-in panel positions before plugin contributions.
    pub fn panel_tab(&mut self, id: &str) -> Option<u8> {
        self.panel_index(id)
            .map(|ordinal| (CORE_PANEL_COUNT + ordinal) as u8)
    }

    fn panel_at(&mut self, wanted: usize) -> Option<&mut dyn SidebarPanel> {
        let mut ordinal = 0;
        let mut plugin_index = None;
        for (index, plugin) in self.plugins.iter_mut().enumerate() {
            if plugin.sidebar_panel().is_some() {
                if ordinal == wanted {
                    plugin_index = Some(index);
                    break;
                }
                ordinal += 1;
            }
        }
        self.plugins.get_mut(plugin_index?)?.sidebar_panel()
    }

    pub fn panel_specs(&mut self) -> Vec<PanelSpec> {
        let mut specs = Vec::new();
        for plugin in &mut self.plugins {
            if let Some(panel) = plugin.sidebar_panel() {
                specs.push(panel.spec());
            }
        }
        specs
    }

    pub fn max_right_tab(&mut self) -> u8 {
        (CORE_PANEL_COUNT - 1 + self.panel_specs().len()) as u8
    }

    pub fn show_panel(
        &mut self,
        ordinal: usize,
        ui: &mut egui::Ui,
        context: PanelContext<'_>,
    ) -> bool {
        let Some(panel) = self.panel_at(ordinal) else {
            return false;
        };
        panel.show(ui, context);
        true
    }

    pub fn focus_panel(&mut self, id: &str) -> bool {
        let Some(index) = self.panel_index(id) else {
            return false;
        };
        let Some(panel) = self.panel_at(index) else {
            return false;
        };
        panel.focus();
        true
    }

    pub fn fullscreen_panel_tab(&mut self) -> Option<u8> {
        let mut ordinal = 0;
        for plugin in &mut self.plugins {
            if let Some(panel) = plugin.sidebar_panel() {
                if panel.fullscreen() {
                    return Some((CORE_PANEL_COUNT + ordinal) as u8);
                }
                ordinal += 1;
            }
        }
        None
    }

    pub fn raw_input_panel(
        &mut self,
        ordinal: usize,
        ctx: &egui::Context,
        raw: &mut egui::RawInput,
    ) -> bool {
        let Some(panel) = self.panel_at(ordinal) else {
            return false;
        };
        panel.raw_input(ctx, raw);
        true
    }

    pub fn render_document(
        &mut self,
        ui: &mut egui::Ui,
        key: &(u64, PathBuf),
        document: &mut Document,
        vault_root: &Path,
    ) -> DocumentRender {
        for index in 0..self.plugins.len() {
            let outcome = {
                let plugin = &mut self.plugins[index];
                plugin
                    .document_renderer()
                    .map_or(DocumentRender::NotHandled, |renderer| {
                        renderer.render(ui, key, &mut *document, vault_root)
                    })
            };
            if outcome != DocumentRender::NotHandled {
                return outcome;
            }
        }
        DocumentRender::NotHandled
    }
}

#[cfg(test)]
pub(crate) fn lifecycle_test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|error| error.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    struct Dummy {
        events: Arc<AtomicUsize>,
        unloaded: Arc<AtomicUsize>,
    }

    impl Plugin for Dummy {
        fn id(&self) -> &'static str {
            "dummy"
        }
        fn name(&self) -> &'static str {
            "Dummy"
        }
        fn on_event(&mut self, event: &PluginEvent<'_>) {
            if matches!(event, PluginEvent::VaultClosed) {
                self.events.fetch_add(1, Ordering::Relaxed);
            }
        }
        fn unload(&mut self) {
            self.unloaded.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn every_catalog_entry_builds_once() {
        let mut ids = std::collections::HashSet::new();
        for info in catalog() {
            assert!(ids.insert(info.id));
            let plugin = built_in_plugin(info.id).expect(info.id);
            assert_eq!(plugin.id(), info.id);
            assert_eq!(plugin.name(), info.name);
        }
        assert!(built_in_plugin("unknown").is_none());
    }

    #[test]
    fn built_in_reinsertion_restores_catalog_order() {
        let _lifecycle = crate::plugins::lifecycle_test_lock();
        let mut host = PluginHost::built_in(&[SIDEBAR.id.into()], &[]).unwrap();
        assert!(host.unload("read-aloud"));
        let plugin = built_in_plugin("read-aloud").unwrap();
        host.load_built_in(plugin).unwrap();
        let ids = host
            .plugins
            .iter()
            .map(|plugin| plugin.id())
            .collect::<Vec<_>>();
        assert_eq!(ids, vec!["drawing", "read-aloud", "dictation", "agent"]);
    }

    #[test]
    fn built_in_agent_panel_keeps_the_existing_shell_position() {
        let _lifecycle = crate::plugins::lifecycle_test_lock();
        let mut host = PluginHost::built_in(&[SIDEBAR.id.into()], &[]).unwrap();
        let specs = host.panel_specs();
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].id, "agent");
        assert_eq!(host.panel_tab("agent"), Some(3));
        assert!(host.unload("agent"));
        assert!(host.panel_specs().is_empty());
    }

    #[test]
    fn optional_sidebar_follows_agent_and_can_be_reloaded() {
        let _lifecycle = crate::plugins::lifecycle_test_lock();
        let mut host = PluginHost::built_in(&[], &[]).unwrap();
        assert_eq!(host.panel_tab("agent"), Some(3));
        assert_eq!(host.panel_tab(SIDEBAR.id), Some(4));
        assert!(host.unload(SIDEBAR.id));
        assert_eq!(host.panel_tab(SIDEBAR.id), None);
        host.load_built_in(built_in_plugin(SIDEBAR.id).unwrap())
            .unwrap();
        assert_eq!(host.panel_tab(SIDEBAR.id), Some(4));
    }

    #[test]
    fn unload_is_reversible_and_lifecycle_events_reach_plugins() {
        let events = Arc::new(AtomicUsize::new(0));
        let unloaded = Arc::new(AtomicUsize::new(0));
        let mut host = PluginHost::default();
        host.load(Box::new(Dummy {
            events: events.clone(),
            unloaded: unloaded.clone(),
        }))
        .unwrap();
        host.dispatch(&PluginEvent::VaultClosed);
        assert_eq!(events.load(Ordering::Relaxed), 1);
        assert!(host.unload("dummy"));
        assert!(!host.unload("dummy"));
        assert_eq!(unloaded.load(Ordering::Relaxed), 1);
    }
}
