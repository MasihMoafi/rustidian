use crate::{app::NotesApp, theme};
use eframe::egui;
use rustidian::{
    tab::{Tab, View},
    vault::{Document, Vault},
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The two sidebar layouts that share one vault root: an explicit folder
/// workspace and a window opened for one loose file in that folder. Keeping
/// them separate lets a focused file window hide its chrome without overwriting
/// the folder layout the user chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SidebarModes {
    folder: [bool; 2],
    file: [bool; 2],
}

impl Default for SidebarModes {
    fn default() -> Self {
        Self {
            folder: [true, false],
            file: [false, false],
        }
    }
}

impl SidebarModes {
    fn current(self, for_file: bool) -> [bool; 2] {
        if for_file { self.file } else { self.folder }
    }

    fn remember(&mut self, for_file: bool, shown: [bool; 2]) {
        if for_file {
            self.file = shown;
        } else {
            self.folder = shown;
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Session {
    tabs: Vec<(PathBuf, View)>,
    #[serde(default)]
    editing_modes: Vec<View>,
    #[serde(default)]
    pinned: Vec<bool>,
    #[serde(default)]
    scrolls: Vec<f32>,
    active: usize,
    left: bool,
    right: bool,
    #[serde(default)]
    file_left: bool,
    #[serde(default)]
    file_right: bool,
    dark: bool,
    #[serde(default)]
    appearance: Option<theme::Appearance>,
    #[serde(default)]
    palette: theme::palette::Palette,
    #[serde(default)]
    sort_descending: bool,
    #[serde(default)]
    custom_order: bool,
    #[serde(default)]
    explorer_order: rustidian::explorer_order::Order,
    #[serde(default)]
    bookmarks: rustidian::bookmarks::Bookmarks,
    #[serde(default)]
    bookmarks_open: bool,
    #[serde(default)]
    right_tab: u8,
    #[serde(default = "default_zoom")]
    ui_zoom: f32,
    #[serde(default)]
    document_font_size: Option<u8>,
    #[serde(default)]
    fonts: Option<crate::theme::fonts::Fonts>,
    #[serde(default)]
    editor_preferences: Option<crate::app::settings_ui::EditorPreferences>,
    #[serde(default = "default_autosave")]
    autosave_enabled: bool,
    #[serde(default)]
    note_aids: Option<rustidian::note_aids::Config>,
    #[serde(default)]
    home_note: String,
    #[serde(default = "default_sidebars")]
    sidebar_widths: [f32; 2],
    #[serde(default)]
    recovery_config: Option<rustidian::recovery::Config>,
    #[serde(default)]
    always_update_links: Option<bool>,
    #[serde(default)]
    confirm_trash: Option<bool>,
    #[serde(default)]
    table_layouts: crate::table_layout::Layouts,
    #[serde(default)]
    graph: Option<crate::graph_ui::State>,
}

fn default_sidebars() -> [f32; 2] {
    [300.0, 234.0]
}

fn default_zoom() -> f32 {
    1.0
}
fn default_autosave() -> bool {
    true
}

fn location(root: &Path) -> Option<PathBuf> {
    rustidian::paths::state_file(root, "", "json")
}

impl Session {
    fn appearance(&self) -> theme::Appearance {
        self.appearance
            .unwrap_or_else(|| theme::Appearance::from_dark(self.dark))
    }

    fn sidebar_modes(&self) -> SidebarModes {
        SidebarModes {
            folder: [self.left, self.right],
            file: [self.file_left, self.file_right],
        }
    }

    fn restore_tabs(&self, vault: &mut Vault) -> (Vec<Tab>, usize) {
        let mut tabs = Vec::new();
        let mut active = 0;
        for (index, (path, view)) in self.tabs.iter().enumerate() {
            let document = if path.as_os_str().is_empty() {
                Document::blank()
            } else {
                // A file an agent opened from another vault is a guest tab: it
                // comes back where it lies (5 Nov: the active guest tab was
                // skipped, so reopening showed the first tab instead).
                let opened = if path.is_absolute() {
                    vault.deferred_guest(path)
                } else {
                    vault.deferred_tab(path)
                };
                let Ok(document) = opened else {
                    continue;
                };
                document
            };
            if index == self.active {
                active = tabs.len();
            }
            let mut tab = Tab::new(document);
            tab.pinned = self.pinned.get(index).copied().unwrap_or(false);
            tab.restore_scroll = self
                .scrolls
                .get(index)
                .copied()
                .filter(|offset| offset.is_finite() && *offset > 0.0);
            // Saved again before it is first drawn, a tab keeps the offset it was given.
            tab.scroll_y = tab.restore_scroll.unwrap_or(0.0);
            tab.set_view(self.editing_modes.get(index).copied().unwrap_or(View::Live));
            tab.set_view(*view);
            tabs.push(tab);
        }
        (tabs, active)
    }
}

// The persisted state contains paths and layout, never unsaved note contents.
impl NotesApp {
    pub(crate) fn apply_sidebar_mode(&mut self) {
        let [left, right] = self.sidebar_modes.current(self.vault_mode.for_file);
        self.show_left = left;
        self.show_right = right;
    }

    pub(crate) fn restore_session(&mut self, ctx: &egui::Context) -> bool {
        if let Some(vault) = &self.vault {
            crate::editor_ui::clear_layout_history(ctx, &vault.root);
        }
        crate::table_layout::restore(ctx, Default::default());
        self.graph.restore(Default::default());
        let Some(vault_root) = self.vault.as_ref().map(|vault| vault.root.clone()) else {
            return false;
        };
        self.restore_home_note(&vault_root, None);
        let Some(vault) = self.vault.as_mut() else {
            return false;
        };
        let Some(path) = location(&vault.root) else {
            return false;
        };
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        let Ok(session) = serde_json::from_slice::<Session>(&bytes) else {
            return false;
        };
        let legacy_home_note = session.home_note.clone();
        (self.tabs, self.active) = session.restore_tabs(vault);
        self.appearance = theme::palette::open_appearance_with(session.appearance());
        self.graph.restore(session.graph.unwrap_or_default());
        self.sidebar_modes = session.sidebar_modes();
        self.apply_sidebar_mode();
        crate::table_layout::restore(ctx, session.table_layouts);
        self.sidebar_widths = if session.sidebar_widths.iter().all(|width| width.is_finite()) {
            [
                session.sidebar_widths[0].clamp(180.0, 450.0),
                session.sidebar_widths[1].clamp(170.0, 420.0),
            ]
        } else {
            default_sidebars()
        };
        self.restore_sidebars = [true; 2];
        self.right_tab = session.right_tab.min(self.plugins.max_right_tab());
        self.palette = theme::palette::open_with(session.palette);
        theme::palette::select(ctx, self.palette);
        self.ui_zoom = if session.ui_zoom.is_finite() {
            session.ui_zoom.clamp(0.75, 1.5)
        } else {
            1.0
        };
        self.autosave_enabled = session.autosave_enabled;
        self.confirm_trash = session.confirm_trash.unwrap_or(true);
        if let Some(size) = session.document_font_size {
            self.document_font_size = size.clamp(10, 30);
        }
        if let Some(fonts) = session.fonts {
            self.fonts = fonts;
        }
        if let Some(preferences) = session.editor_preferences {
            self.editor_preferences = preferences;
        }
        if let Some(config) = session.note_aids {
            self.note_aids = config;
        }
        self.restore_home_note(&vault_root, Some(&legacy_home_note));
        if let Some(config) = session.recovery_config
            && config.validate().is_ok()
        {
            self.recovery_config = config;
        }
        if let Some(always) = session.always_update_links {
            self.always_update_links = always;
        }
        ctx.set_zoom_factor(self.ui_zoom);
        self.sort_descending = session.sort_descending;
        self.custom_order = session.custom_order;
        self.explorer_order = session.explorer_order;
        self.bookmarks = session.bookmarks;
        self.bookmarks.sanitize();
        self.show_bookmarks = session.bookmarks_open;
        theme::apply_appearance(ctx, self.appearance);
        self.dark = ctx.theme() == egui::Theme::Dark;
        !self.tabs.is_empty()
    }

    pub(crate) fn persist_session(&self) {
        let Some(vault) = &self.vault else {
            return;
        };
        // The next plain launch opens the vault of the tab he looked at last:
        // a file an agent opened from another vault counts, with its page.
        let (root, page) = self
            .tabs
            .get(self.active)
            .map(|tab| tab.document.path.as_path())
            .filter(|path| path.is_absolute() && vault.is_guest(path))
            .and_then(|path| {
                rustidian::vaults::resolve_input(
                    path,
                    rustidian::vaults::default_vault().as_deref(),
                    &[],
                )
                .ok()
            })
            .unwrap_or_else(|| (vault.root.clone(), None));
        rustidian::vaults::remember_last_opened(&root, page.as_deref());
        if let Err(error) = self.write_session() {
            eprintln!("Cannot preserve workspace layout: {error}");
        }
    }

    pub(crate) fn write_session(&self) -> Result<(), String> {
        let Some(vault) = &self.vault else {
            return Err("Open a vault first.".into());
        };
        let Some(path) = location(&vault.root) else {
            return Err("Cannot find a folder for workspace state.".into());
        };
        self.sidebar_modes
            .remember(self.vault_mode.for_file, [self.show_left, self.show_right]);
        let sidebar_modes = self.sidebar_modes;
        let session = Session {
            editing_modes: self.tabs.iter().map(Tab::editing_view).collect(),
            pinned: self.tabs.iter().map(|tab| tab.pinned).collect(),
            scrolls: self.tabs.iter().map(|tab| tab.scroll_y).collect(),
            tabs: self
                .tabs
                .iter()
                .map(|t| (t.document.path.clone(), t.view))
                .collect(),
            active: self.active,
            left: sidebar_modes.folder[0],
            right: sidebar_modes.folder[1],
            file_left: sidebar_modes.file[0],
            file_right: sidebar_modes.file[1],
            dark: self.dark,
            appearance: Some(self.appearance),
            palette: self.palette,
            sort_descending: self.sort_descending,
            custom_order: self.custom_order,
            explorer_order: self.explorer_order.clone(),
            bookmarks: self.bookmarks.clone(),
            bookmarks_open: self.show_bookmarks,
            right_tab: self.right_tab,
            ui_zoom: self.ui_zoom,
            document_font_size: Some(self.document_font_size),
            fonts: Some(self.fonts.clone()),
            editor_preferences: Some(self.editor_preferences.clone()),
            autosave_enabled: self.autosave_enabled,
            note_aids: Some(self.note_aids.clone()),
            home_note: self.home_note.clone(),
            sidebar_widths: self.sidebar_widths,
            recovery_config: Some(self.recovery_config.clone()),
            always_update_links: Some(self.always_update_links),
            confirm_trash: Some(self.confirm_trash),
            table_layouts: crate::table_layout::snapshot(&self.ctx),
            graph: Some(self.graph.snapshot()),
        };
        let bytes = serde_json::to_vec(&session).map_err(|error| error.to_string())?;
        let Some(parent) = path.parent().map(Path::to_owned) else {
            return Err("Cannot find a folder for workspace state.".into());
        };
        let result = (|| -> std::io::Result<()> {
            std::fs::create_dir_all(&parent)?;
            let mut file = tempfile::NamedTempFile::new_in(&parent)?;
            std::io::Write::write_all(&mut file, &bytes)?;
            file.persist(path)?;
            Ok(())
        })();
        result.map_err(|error| format!("Cannot preserve workspace state: {error}"))
    }
}

/// Merge the provisional tab shown before the vault index was ready into the
/// tabs restored from the last session. The provisional tab keeps its identity,
/// its current scroll and any edit made while provisional; a restored tab for
/// the same note is merged into it instead of duplicated. Returns the tabs, the
/// active index, and the heading fragment still to apply (None once the user
/// has scrolled or the restored tab's saved position applies instead).
pub(crate) fn merge_provisional(
    provisional: Tab,
    mut tabs: Vec<Tab>,
    fresh: Option<Document>,
    fragment: Option<String>,
) -> (Vec<Tab>, usize, Option<String>) {
    let path = provisional.document.path.clone();
    let mut merged = provisional;
    let mut fragment = fragment;
    let position = tabs
        .iter()
        .position(|tab| tab.document.path == path && tab.view != View::Graph);
    if let Some(index) = position {
        let restored = tabs.remove(index);
        let restored_view = restored.view;
        let restored_editing = restored.editing_view();
        let restored_pinned = restored.pinned;
        let restored_scroll = restored.restore_scroll;
        let restored_history = restored.history;
        // The cold open already owns the read. A lazy session tab has no bytes
        // to merge and must never replace a pending read or an early edit.
        let incoming = fresh.unwrap_or(restored.document);
        if incoming.loading().is_none() {
            merged.document.reconcile(incoming);
        }
        merged.pinned = restored_pinned;
        merged.set_view(restored_editing);
        merged.set_view(restored_view);
        merged.history = restored_history;
        if merged.scroll_y > 0.0 {
            merged.restore_scroll = None;
            fragment = None;
        } else if fragment.is_some() {
            merged.restore_scroll = None;
        } else if let Some(offset) = restored_scroll {
            merged.restore_scroll = Some(offset);
            merged.scroll_y = offset;
        }
        tabs.insert(index, merged);
        (tabs, index, fragment)
    } else {
        if let Some(fresh) = fresh {
            merged.document.reconcile(fresh);
        }
        if merged.scroll_y > 0.0 {
            fragment = None;
        }
        tabs.push(merged);
        let active = tabs.len() - 1;
        (tabs, active, fragment)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_guest_tab_from_another_vault_comes_back_and_stays_the_active_tab() {
        use rustidian::vault::Vault;
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("Home.md"), "# Home\n").unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let guest = elsewhere.path().join("Agent note.md");
        std::fs::write(&guest, "from an agent\n").unwrap();
        let guest = guest.canonicalize().unwrap();
        let mut vault = Vault::open(root.path()).unwrap();
        let state: Session = serde_json::from_str(&format!(
            r#"{{"tabs":[["Home.md","Live"],["{}","Live"]],"active":1,"left":true,"right":false,"dark":true}}"#,
            guest.display()
        ))
        .unwrap();
        let (tabs, active) = state.restore_tabs(&mut vault);
        assert_eq!(tabs.len(), 2, "the guest tab was skipped");
        assert_eq!(active, 1, "reopening must show the tab he was reading");
        assert!(vault.is_guest(&tabs[1].document.path));
    }

    #[test]
    fn a_restored_tab_returns_to_its_scroll_and_an_old_session_without_one_does_not() {
        use rustidian::vault::Vault;
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("Home.md"), "# Home\n").unwrap();
        let mut vault = Vault::open(root.path()).unwrap();
        let with: Session = serde_json::from_str(
            r#"{"tabs":[["Home.md","Live"]],"active":0,"left":true,"right":false,"dark":true,"scrolls":[412.5]}"#,
        )
        .unwrap();
        let (tabs, _) = with.restore_tabs(&mut vault);
        assert_eq!(
            tabs[0].scroll_y, 412.5,
            "saved again before drawing, the offset must survive"
        );
        assert_eq!(tabs[0].restore_scroll, Some(412.5));
        let without: Session = serde_json::from_str(
            r#"{"tabs":[["Home.md","Live"]],"active":0,"left":true,"right":false,"dark":true}"#,
        )
        .unwrap();
        let (tabs, _) = without.restore_tabs(&mut vault);
        assert_eq!(tabs[0].restore_scroll, None);
    }

    use super::Session;

    #[test]
    fn sidebar_layouts_are_mode_specific_and_old_file_sessions_start_hidden() {
        let old: Session =
            serde_json::from_str(r#"{"tabs":[],"active":0,"left":false,"right":true,"dark":true}"#)
                .unwrap();
        let modes = old.sidebar_modes();
        assert_eq!(modes.current(false), [false, true]);
        assert_eq!(
            modes.current(true),
            [false, false],
            "an old session has no file layout yet; a loose file starts focused"
        );

        let saved: Session = serde_json::from_str(
            r#"{"tabs":[],"active":0,"left":true,"right":false,"file_left":true,"file_right":true,"dark":true}"#,
        )
        .unwrap();
        let mut modes = saved.sidebar_modes();
        assert_eq!(modes.current(true), [true, true]);
        modes.remember(true, [false, true]);
        assert_eq!(modes.current(false), [true, false]);
        assert_eq!(modes.current(true), [false, true]);
    }

    #[test]
    fn provisional_tab_keeps_identity_scroll_and_merges_the_restored_tab() {
        use rustidian::{
            tab::{Tab, View},
            vault::{Document, Vault},
        };
        use std::path::Path;
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("Home.md"), "# Home\n").unwrap();
        std::fs::write(root.path().join("Target.md"), "# Target\n\nBody.\n").unwrap();
        let vault = Vault::open(root.path()).unwrap();
        let provisional = {
            let mut tab = Tab::new(Document::provisional(
                "Target.md".into(),
                "# Target\n\nBody.\n".into(),
            ));
            tab.scroll_y = 42.0;
            tab
        };
        let id = provisional.id();
        let restored_home = Tab::new(vault.open_tab(Path::new("Home.md")).unwrap());
        let mut restored_target = Tab::new(vault.open_tab(Path::new("Target.md")).unwrap());
        restored_target.set_view(View::Read);
        restored_target.pinned = true;
        restored_target.restore_scroll = Some(300.0);
        let (tabs, active, fragment) = super::merge_provisional(
            provisional,
            vec![restored_home, restored_target],
            Some(vault.open_tab(Path::new("Target.md")).unwrap()),
            Some("Body".into()),
        );
        assert_eq!(tabs.len(), 2, "restored tab must merge, not duplicate");
        assert_eq!(active, 1);
        assert_eq!(tabs[active].id(), id, "provisional identity kept");
        assert_eq!(tabs[active].scroll_y, 42.0, "provisional scroll kept");
        assert_eq!(fragment, None, "user scroll wins over the fragment");
        assert!(tabs[active].pinned, "restored pinned state merged");
        assert_eq!(tabs[active].view, View::Read, "restored view merged");
    }

    #[test]
    fn provisional_tab_keeps_the_fragment_until_reconciliation_applies_it() {
        use rustidian::{
            tab::Tab,
            vault::{Document, Vault},
        };
        use std::path::Path;
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("Target.md"), "# Target\n\nBody.\n").unwrap();
        let vault = Vault::open(root.path()).unwrap();
        let provisional = Tab::new(Document::provisional(
            "Target.md".into(),
            "# Target\n\nBody.\n".into(),
        ));
        let id = provisional.id();
        let restored_target = Tab::new(vault.open_tab(Path::new("Target.md")).unwrap());
        let (tabs, active, fragment) = super::merge_provisional(
            provisional,
            vec![restored_target],
            Some(vault.open_tab(Path::new("Target.md")).unwrap()),
            Some("Body".into()),
        );
        assert_eq!(tabs.len(), 1, "restored tab must merge, not duplicate");
        assert_eq!(tabs[active].id(), id, "provisional identity kept");
        assert_eq!(
            fragment,
            Some("Body".into()),
            "the heading fragment is retained for reconciliation"
        );
    }

    #[test]
    fn provisional_edits_do_not_overwrite_concurrent_disk_changes() {
        use rustidian::vault::{Document, Vault};
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("Target.md");
        std::fs::write(&path, "original").unwrap();
        let mut edited = Document::provisional("Target.md".into(), "original".into());
        edited.text.push_str(" edited");
        std::fs::write(&path, "different on disk").unwrap();
        let mut vault = Vault::open(root.path()).unwrap();
        edited.reconcile(vault.open_tab("Target.md".as_ref()).unwrap());
        assert_eq!(edited.text, "original edited");
        assert!(edited.dirty());
        assert!(vault.save(&mut edited).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "different on disk");
    }

    #[test]
    fn provisional_tab_preserves_an_edit_and_adopts_the_vault_copy_when_clean() {
        use rustidian::{
            tab::Tab,
            vault::{Document, Vault},
        };
        use std::path::Path;
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("Target.md"), "# Target\n\nBody.\n").unwrap();
        let vault = Vault::open(root.path()).unwrap();

        let mut edited = Tab::new(Document::provisional(
            "Target.md".into(),
            "# Target\n\nBody.\n".into(),
        ));
        edited
            .document
            .text
            .push_str("\nedited while provisional\n");
        edited.edited();
        assert!(edited.document.dirty());
        let fresh = vault.open_tab(Path::new("Target.md")).unwrap();
        let restored = Tab::new(fresh.clone());
        let (tabs, active, _) = super::merge_provisional(edited, vec![restored], Some(fresh), None);
        assert_eq!(tabs.len(), 1, "restored tab must merge, not duplicate");
        assert!(
            tabs[active]
                .document
                .text
                .ends_with("edited while provisional\n"),
            "the provisional-window edit must survive reconciliation"
        );
        assert!(
            tabs[active].document.dirty(),
            "the preserved edit must stay unsaved against the vault copy"
        );
        assert_eq!(
            tabs[active].document.saved_text(),
            Some("# Target\n\nBody.\n")
        );

        let clean = Tab::new(Document::provisional("Target.md".into(), "stale".into()));
        let fresh = vault.open_tab(Path::new("Target.md")).unwrap();
        let (tabs, active, _) = super::merge_provisional(clean, Vec::new(), Some(fresh), None);
        assert_eq!(tabs[active].document.text, "# Target\n\nBody.\n");
        assert!(!tabs[active].document.dirty());
    }

    #[test]
    fn restoration_keeps_the_selected_duplicate_path_view_after_skipping_missing_files() {
        use rustidian::{tab::View, vault::Vault};
        let root = tempfile::tempdir().unwrap();
        let bytes = b"# Home\r\n";
        std::fs::write(root.path().join("Home.md"), bytes).unwrap();
        let mut vault = Vault::open(root.path()).unwrap();
        let mut state: Session = serde_json::from_str(
            r#"{"tabs":[["Missing.md","Read"],["Home.md","Graph"],["Home.md","Source"],["","Graph"]],"active":2,"left":true,"right":false,"dark":true,"editing_modes":["Live","Source","Live","Source"],"pinned":[false,true,false,false]}"#,
        ).unwrap();
        for (selected, expected, view) in [
            (2, 1, View::Source),
            (1, 0, View::Graph),
            (3, 2, View::Graph),
            (0, 0, View::Graph),
            (99, 0, View::Graph),
        ] {
            state.active = selected;
            let (tabs, active) = state.restore_tabs(&mut vault);
            assert_eq!(active, expected, "saved active {selected}");
            assert_eq!(tabs.len(), 3);
            assert_eq!(tabs[active].view, view);
            assert!(tabs[0].pinned);
            assert!(!tabs[1].pinned);
            assert_eq!(tabs[0].editing_view(), View::Source);
            let mut restored = tabs[1].document.clone();
            assert!(restored.loading().is_some());
            assert!(vault.prepare_save(&restored).is_err());
            restored.finish_loading();
            if let Some(load) = restored.loading() {
                load.result.wait().as_ref().unwrap();
                restored.finish_loading();
            }
            assert_eq!(restored.text.as_bytes(), bytes);
            assert!(tabs[2].document.is_blank());
        }
        assert_eq!(std::fs::read(root.path().join("Home.md")).unwrap(), bytes);
    }

    #[test]
    fn old_workspace_state_restores_without_bookmarks() {
        let old =
            r#"{"tabs":[["Home.md","Live"]],"active":0,"left":true,"right":false,"dark":true}"#;
        let state: Session = serde_json::from_str(old).unwrap();
        assert!(state.bookmarks.items.is_empty());
        assert!(!state.bookmarks_open);
        assert!(state.note_aids.is_none());
        assert!(state.home_note.is_empty());
        assert!(state.graph.is_none());
        assert_eq!(state.document_font_size, None);
        assert!(state.pinned.is_empty());
        assert_eq!(state.sidebar_widths, [300.0, 234.0]);
        let restored: Session =
            serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
        assert_eq!(restored.tabs.len(), 1);
        assert_eq!(restored.tabs[0].0, std::path::Path::new("Home.md"));
    }

    #[test]
    fn appearance_restores_legacy_choices_and_persists_system_independently_of_current_color() {
        for dark in [false, true] {
            let legacy =
                format!(r#"{{"tabs":[],"active":0,"left":true,"right":false,"dark":{dark}}}"#);
            let mut state: Session = serde_json::from_str(&legacy).unwrap();
            assert_eq!(
                state.appearance(),
                crate::theme::Appearance::from_dark(dark)
            );
            state.appearance = Some(crate::theme::Appearance::System);
            let restored: Session =
                serde_json::from_slice(&serde_json::to_vec(&state).unwrap()).unwrap();
            assert_eq!(restored.appearance(), crate::theme::Appearance::System);
        }
    }
}
