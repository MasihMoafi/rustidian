#[path = "deletion_undo.rs"]
mod deletion_undo;
#[path = "hotkeys.rs"]
pub(crate) mod hotkeys;
#[path = "plugin_import.rs"]
mod plugin_import;
#[path = "sidebar_layout.rs"]
mod sidebar_layout;
use sidebar_layout::Strip;
#[path = "app_rename.rs"]
mod rename;
#[path = "settings_ui.rs"]
pub(crate) mod settings_ui;
#[path = "standalone_html.rs"]
mod standalone_html;
#[path = "app_storage.rs"]
mod storage;
#[path = "voice_ui.rs"]
mod voice_ui;

use crate::{
    file_tree::{FileAction, Tree},
    preview,
    theme::{self, Icon, icon_button},
};
use eframe::egui::{
    self, Align, Color32, FontId, Key, Layout, RichText, ScrollArea, Stroke, TextEdit,
};
use egui_commonmark::CommonMarkCache;
use rustidian::commands::Scope;
use rustidian::tab::{ClosedTab, Destination, Tab, View};
use rustidian::vault::{Document, Vault, outgoing_links};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

fn rename_stem_selection(text: &str) -> (usize, usize) {
    let start_byte = text.rfind('/').map_or(0, |index| index + 1);
    let name = &text[start_byte..];
    let end_byte = start_byte
        + name
            .rfind('.')
            .filter(|index| *index > 0)
            .unwrap_or(name.len());
    (
        text[..start_byte].chars().count(),
        text[..end_byte].chars().count(),
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Dialog {
    QuickOpen,
    NewFolder,
    SaveCopy,
    OpenVault,
    Commands,
    RenameNote,
    TrashNote,
    AddProperty,
    BookmarkTitle,
    InsertTemplate,
    Settings,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct OpenDocument {
    path: PathBuf,
    fragment: Option<String>,
}

/// One request to load a vault: the root, a document to show, and whether the
/// user chose the vault itself (Open folder, chooser, vault URL, CLI folder)
/// rather than a file or an automatic startup open.
#[derive(Clone)]
struct VaultRequest {
    root: PathBuf,
    document: Option<OpenDocument>,
    explicit: bool,
}

/// The open mode a vault load runs with: a single-file folder, a startup
/// document to show once the listing is installed, and whether the vault was
/// chosen explicitly.
#[derive(Clone, Default, Debug, PartialEq)]
struct VaultOpenMode {
    /// The vault opens only to show one loose file: list and index just its own
    /// folder, not the default vault and projects beside it.
    for_file: bool,
    startup_document: Option<OpenDocument>,
    /// The load is a vault the user opened explicitly (Open folder, chooser,
    /// vault URL, CLI folder) rather than a file or an automatic startup open.
    explicit: bool,
}

impl VaultOpenMode {
    fn from_request(request: &VaultRequest) -> Self {
        Self {
            for_file: request.document.is_some(),
            startup_document: request.document.clone(),
            explicit: request.explicit,
        }
    }

    /// The mode a resumed content index runs with: the listed vault's own file
    /// scope is kept, while the pending switch's startup document and explicit
    /// flag are gone (the listing already opened its document).
    fn resumed(&self) -> Self {
        Self {
            for_file: self.for_file,
            startup_document: None,
            explicit: false,
        }
    }
}

/// A vault installed from its path-only listing whose content index has not
/// completed yet: its root and the open mode the listing was loaded with, so a
/// cancelled or failed switch resumes the index with the same scope.
#[derive(Clone, Debug, PartialEq)]
struct ListedVault {
    root: PathBuf,
    mode: VaultOpenMode,
}

impl ListedVault {
    fn capture(root: PathBuf, mode: &VaultOpenMode) -> Self {
        Self {
            root,
            mode: mode.resumed(),
        }
    }

    fn resume_mode(&self) -> VaultOpenMode {
        self.mode.clone()
    }
}

#[derive(Clone)]
enum Pending {
    CloseTab(u64),
    CloseGroup {
        keep: u64,
        ids: Vec<u64>,
    },
    Quit,
    /// Ctrl+Q's "Quit Rustidian?" question, asked when nothing is unsaved.
    ConfirmQuit,
    ChangeVault,
    OpenVault(VaultRequest),
    LoadWorkspace(String),
    RestoreSnapshot(Box<crate::recovery_ui::Restore>),
}

struct DraggedTab(u64);

struct DictationTarget {
    tab: u64,
    path: PathBuf,
    source: String,
    selection: egui::text::CCursorRange,
}

struct TabRefresh {
    id: u64,
    path: PathBuf,
    revision: u64,
    contents: Refreshed,
}

enum Refreshed {
    Indexed,
    Missing,
    File(Result<Document, String>),
}

struct PreparedVault {
    vault: Vault,
    refreshed: Vec<TabRefresh>,
    tree: Tree,
    files: rustidian::search::FileMatcher,
    /// A new watcher, or `None` when the current one was updated in place.
    monitoring: Option<Monitoring>,
    /// Folders gained watches after the scan.
    watched: bool,
    watch_warning: Option<String>,
}

/// A path-only vault listing, sent first so the tree, filename search and the
/// active note are usable while the content index builds in the background.
struct PreparedListing {
    vault: Vault,
    tree: Tree,
    files: rustidian::search::FileMatcher,
}

enum IndexEvent {
    Listing(PreparedListing),
    Ready(PreparedVault),
}

/// The note shown from its own file while the vault index is still building.
struct ProvisionalState {
    tab_id: u64,
    /// The heading fragment the link named, kept until reconciliation applies it.
    fragment: Option<String>,
}

struct Provisional {
    tab: Tab,
    fragment: Option<String>,
}

const ATTENTION_DELAY: Duration = Duration::from_millis(1500);
/// One unreadable folder trips the indexer, the watcher and history together: one notice.
const FOLDER_ACCESS: &str = "folder-access";

#[derive(Clone)]
enum VoiceFallback {
    Dictation,
    Speech(Vec<String>),
}

impl VoiceFallback {
    fn message(&self) -> &'static str {
        match self {
            Self::Dictation => {
                "WhisperType is missing. Use OpenRouter (paid), or set up WhisperType."
            }
            Self::Speech(_) => "Kokoro is missing. Use OpenRouter (paid), or set up Kokoro.",
        }
    }

    fn setup(&self) -> (&'static str, &'static str) {
        match self {
            Self::Dictation => (
                "Set up WhisperType",
                "https://github.com/MasihMoafi/WhisperType",
            ),
            Self::Speech(_) => (
                "Set up Kokoro",
                "https://github.com/thewh1teagle/kokoro-onnx",
            ),
        }
    }
}

type SharedWatch = Arc<Mutex<rustidian::watcher::Watch>>;

struct Monitoring {
    watcher: Option<SharedWatch>,
    events: Receiver<notify::Result<notify::Event>>,
    overflow: Arc<AtomicBool>,
}

struct Loading {
    receiver: Receiver<Result<IndexEvent, String>>,
    cancelled: Arc<AtomicBool>,
    /// Progress of the background content index, read by the status bar.
    progress: Arc<rustidian::vault::IndexProgress>,
}

impl Drop for Loading {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

pub struct NotesApp {
    pub(crate) vault: Option<Vault>,
    tree: Tree,
    pub(crate) tabs: Vec<Tab>,
    closed_tabs: Vec<ClosedTab>,
    deletions: deletion_undo::History,
    pub(crate) active: usize,
    search: String,
    search_cache: rustidian::query::Cache,
    searching: bool,
    search_focus: bool,
    search_selected: usize,
    pub(crate) show_left: bool,
    pub(crate) show_right: bool,
    pub(crate) sidebar_modes: crate::session::SidebarModes,
    pub(crate) dark: bool,
    pub(crate) plugins: crate::plugins::PluginHost,
    pub(crate) removed_plugins: Vec<String>,
    page_pan: crate::page_pan::PagePan,
    /// Target scroll offset while a selection drag auto-scrolls the document.
    selection_scroll: Option<f32>,
    pub(crate) appearance: theme::Appearance,
    system_theme: theme::SystemTheme,
    pub(crate) palette: theme::palette::Palette,
    pub(crate) confirm_trash: bool,
    dialog_skip_trash: bool,
    cache: CommonMarkCache,
    dialog: Option<Dialog>,
    dialog_input: String,
    dialog_path: Option<PathBuf>,
    dialog_focus: bool,
    dialog_instance: u64,
    dialog_stem_selected: bool,
    dialog_selected: usize,
    settings_page: settings_ui::Page,
    /// Read aloud's voice choice and OpenRouter accounts (app-wide).
    voice: rustidian::voice_account::Settings,
    voice_form: voice_ui::VoiceForm,
    dictation_target: Option<DictationTarget>,
    files: rustidian::search::FileMatcher,
    /// Files outside the vault for Ctrl+O, with the vault they were listed for.
    elsewhere: Option<(PathBuf, rustidian::elsewhere::Index)>,
    /// What the user opens, so Ctrl+O lists the files and folders used most first.
    open_history: rustidian::frecency::History,
    /// Changes with every recorded open, so Ctrl+O ranks again.
    open_history_version: u64,
    pending: Option<Pending>,
    error: Option<String>,
    voice_fallback: Option<VoiceFallback>,
    status: String,
    allow_close: bool,
    started: Instant,
    first_frame: bool,
    window_title: String,
    pub(crate) ctx: egui::Context,
    loading: Option<Loading>,
    rename_job: Option<rename::Rename>,
    rename_input: Option<rename::BodyInput>,
    /// Files and folders from later launches; see `instance`.
    #[cfg(unix)]
    pub(crate) launches: Option<Receiver<crate::instance::Request>>,
    /// `obsidian://` and `rustidian://` links that arrived before the vault
    /// finished loading; see `macos_url`.
    #[cfg(target_os = "macos")]
    pending_uris: Vec<String>,
    /// Launches that wait to hear this window has the focus; see
    /// `instance::Instance::serve`.
    #[cfg(unix)]
    showing: Vec<mpsc::Sender<crate::instance::Reply>>,
    /// When to check that a window just opened has focus. GNOME may leave it
    /// behind the window being typed in; it then asks for attention, so
    /// "Rustidian is ready" appears instead of nothing.
    attention_check: Option<Instant>,
    watcher: Option<SharedWatch>,
    watch_events: Option<Receiver<notify::Result<notify::Event>>>,
    watch_overflow: Arc<AtomicBool>,
    refresh_due: Option<Instant>,
    /// Files the watcher reported since the last refresh. Rustidian's own
    /// saves are among them; the refresh re-indexes only if one holds
    /// something the vault does not already have.
    refresh_paths: std::collections::HashSet<PathBuf>,
    /// Events were lost or folders gained watches: the refresh must re-index.
    refresh_required: bool,
    loading_root: Option<PathBuf>,
    /// The path-only listing for the pending open is installed: the vault is
    /// usable while the content index still builds.
    vault_listed: bool,
    /// A listed vault whose content index is not complete yet; a cancelled or
    /// failed switch restarts its index with this mode.
    listed: Option<ListedVault>,
    /// The pending or current vault load's open mode.
    open: VaultOpenMode,
    /// The open mode the active vault was installed with; a cancelled or failed
    /// switch restores it so later rescans keep the same scope.
    vault_mode: VaultOpenMode,
    /// A listed vault's content index was retried once after a worker spawn
    /// failure; a second failure reports instead of looping.
    index_spawn_retried: bool,
    /// A refresh of the active vault was skipped because a pending switch owned
    /// the index worker; run it once that switch is cancelled or fails.
    refresh_pending: bool,
    /// Root of the vault the installed watcher belongs to, so a refresh never
    /// reuses another vault's watcher.
    watcher_root: Option<PathBuf>,
    /// Tab state at a listing install whose automatic open failed; the content
    /// index fallback opens the first readable note only if the state is
    /// unchanged when the index finishes.
    initial_open_fallback: Option<(Vec<u64>, usize)>,
    /// A cold link or file launch shows its target before the vault index is ready.
    provisional: Option<ProvisionalState>,
    find: crate::editor_ui::Find,
    editor: crate::editor_ui::Editor,
    title: crate::title_ui::Title,
    pending_anchor: Option<String>,
    new_tab_gesture: bool,
    properties: crate::properties_ui::Properties,
    pub(crate) sort_descending: bool,
    /// The explorer shows the user's own order (rows dragged into place) instead of by name.
    pub(crate) custom_order: bool,
    pub(crate) explorer_order: rustidian::explorer_order::Order,
    folder_toggle: crate::file_tree::FolderToggle,
    any_folder_open: bool,
    reveal_folder: Option<PathBuf>,
    /// The active note the explorer last scrolled to; a new one is revealed once.
    revealed_note: Option<PathBuf>,
    reset_tree_scroll: bool,
    pub(crate) bookmarks: rustidian::bookmarks::Bookmarks,
    pub(crate) show_bookmarks: bool,
    pub(crate) right_tab: u8,
    pub(crate) ui_zoom: f32,
    pub(crate) document_font_size: u8,
    pub(crate) fonts: theme::fonts::Fonts,
    /// Chosen font names that are not installed, shown under the font settings.
    pub(crate) missing_fonts: Vec<String>,
    pub(crate) editor_preferences: settings_ui::EditorPreferences,
    pub(crate) autosave_enabled: bool,
    autosave: rustidian::autosave::Writer,
    storage: storage::State,
    vault_manager: crate::vault_manager::Manager,
    pub(crate) saved_default_vault: Option<PathBuf>,
    pub(crate) env_default_vault: Option<PathBuf>,
    plugin_import: plugin_import::Import,
    open_picker: rustidian::native_picker::Picker,
    reveal_result: Option<Receiver<Result<(), String>>>,
    html_browser: standalone_html::Browser,
    css_reader: crate::css_reader::Reader,
    pub(crate) note_aids: rustidian::note_aids::Config,
    pub(crate) home_note: String,
    pub(crate) home_note_vault: Option<PathBuf>,
    template_source: Option<(u64, String)>,
    template_choices: Result<rustidian::search::FileMatcher, String>,
    workspace_manager: crate::workspace_ui::Manager,
    pub(crate) sidebar_widths: [f32; 2],
    pub(crate) restore_sidebars: [bool; 2],
    pub(crate) recovery_config: rustidian::recovery::Config,
    recovery_history: Option<rustidian::recovery::History>,
    recovery_recorder: Option<rustidian::recovery_capture::Recorder>,
    closing_recorders: Vec<std::thread::JoinHandle<()>>,
    recovery_revisions: std::collections::HashMap<PathBuf, u64>,
    recovery_changed_paths: std::collections::HashSet<PathBuf>,
    recovery_index_paths: std::collections::HashSet<PathBuf>,
    recovery_saved: std::collections::HashMap<PathBuf, String>,
    recovery_manager: crate::recovery_ui::Manager,
    file_move: crate::file_move_ui::Manager,
    page_preview: crate::page_preview::Manager,
    pub(crate) graph: crate::graph_ui::Manager,
    pub(crate) always_update_links: bool,
}

/// What a click on a tab in the strip performs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TabPointerAction {
    None,
    Activate,
    Close,
    Unpin,
}

/// Decide a tab click's action from the click state of the tab and its
/// close/pin cross: the cross takes priority; a middle click closes an
/// unpinned tab without activating it and a pinned tab ignores middle clicks;
/// a primary click on the tab activates it.
fn tab_pointer_action(
    closing_clicked: bool,
    middle_clicked: bool,
    clicked: bool,
    pinned: bool,
) -> TabPointerAction {
    if closing_clicked {
        if pinned {
            TabPointerAction::Unpin
        } else {
            TabPointerAction::Close
        }
    } else if middle_clicked {
        if pinned {
            TabPointerAction::None
        } else {
            TabPointerAction::Close
        }
    } else if clicked {
        TabPointerAction::Activate
    } else {
        TabPointerAction::None
    }
}

/// The pending action a close request leaves for the unsaved-changes dialog
/// when a tab with unsaved edits (or a save in flight) cannot be saved, or
/// `None` when the tab has nothing to save.
fn close_tab_pending(tab: &Tab, autosave_busy: bool) -> Option<Pending> {
    (tab.document.dirty() || autosave_busy).then(|| Pending::CloseTab(tab.id()))
}

/// The active index after removing the tab at `index` from a strip of
/// `remaining` tabs: closing a tab before the active one shifts it left, so
/// the active tab's id stays active.
fn close_tab_active(active: usize, index: usize, remaining: usize) -> usize {
    let active = if index < active { active - 1 } else { active };
    active.min(remaining.saturating_sub(1))
}

impl NotesApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        root: &Path,
        started: Instant,
        startup_document: Option<PathBuf>,
        startup_fragment: Option<String>,
        startup_explicit: bool,
    ) -> Self {
        crate::phase_log::mark("app_new_start");
        // A new vault has no session to reapply its style after startup.
        let palette = theme::palette::app_wide();
        let appearance = theme::palette::app_wide_appearance();
        theme::palette::select(&cc.egui_ctx, palette);
        theme::apply_appearance(&cc.egui_ctx, appearance);
        crate::window::disable_builtin_quit(&cc.egui_ctx);
        theme::install_fonts(&cc.egui_ctx);
        theme::install_icons(&cc.egui_ctx);
        let removed_plugins = crate::plugin_settings::removed_plugins();
        let plugins = crate::plugins::PluginHost::built_in(
            &removed_plugins,
            &crate::plugin_settings::disabled_plugins(),
        )
        .unwrap_or_else(|error| {
            eprintln!("A built-in feature plugin did not start: {error}");
            Default::default()
        });
        crate::read_aloud_service::install(&cc.egui_ctx);
        crate::syntax::prepare();
        // A macOS URL link can arrive before the window is created; open its
        // vault directly instead of loading the startup vault first.
        #[cfg(target_os = "macos")]
        let (root, startup_document, startup_fragment, early_urls, early_error, explicit) = {
            use rustidian::url_scheme::{ResolveContext, Resolved, resolve_str};
            let urls = crate::macos_url::take_pending();
            let mut target_root = root.to_path_buf();
            let mut document = startup_document;
            let mut fragment = startup_fragment;
            let mut explicit = startup_explicit;
            let mut error = None;
            if let Some(first) = urls.first() {
                let registered = rustidian::vaults::Vaults::open().ok();
                let roots: Vec<PathBuf> = registered
                    .as_ref()
                    .map(|list| list.roots().to_vec())
                    .unwrap_or_default();
                let default = rustidian::vaults::default_vault();
                let current = rustidian::vaults::last_opened().map(|(root, _)| root);
                let context = ResolveContext {
                    current_vault: current.as_deref().or(default.as_deref()),
                    default_vault: default.as_deref(),
                    registered: &roots,
                };
                match resolve_str(first, &context) {
                    Ok(Resolved::Note {
                        root,
                        path,
                        fragment: anchor,
                    }) => {
                        document = match path.strip_prefix(&root) {
                            Ok(relative) => Some(relative.to_path_buf()),
                            Err(_) => Some(path),
                        };
                        target_root = root;
                        fragment = anchor;
                        explicit = false;
                    }
                    Ok(Resolved::Vault { root }) => {
                        target_root = root;
                        document = None;
                        fragment = None;
                        explicit = true;
                    }
                    Err(message) => error = Some(message),
                }
            }
            (
                target_root,
                document,
                fragment,
                urls.into_iter().skip(1).collect::<Vec<_>>(),
                error,
                explicit,
            )
        };
        #[cfg(not(target_os = "macos"))]
        let (root, explicit) = (root.to_path_buf(), startup_explicit);
        let startup_document = startup_document.map(|path| OpenDocument {
            path,
            fragment: startup_fragment,
        });
        if let Err(error) = theme::palette::export_color_schemes() {
            eprintln!("{error}");
        }
        let startup_for_file = startup_document.is_some();
        let mut app = Self {
            vault: None,
            tree: Tree::default(),
            tabs: Vec::new(),
            closed_tabs: Vec::new(),
            deletions: Default::default(),
            active: 0,
            search: String::new(),
            search_cache: Default::default(),
            storage: Default::default(),
            searching: false,
            search_focus: false,
            search_selected: 0,
            show_left: !startup_for_file,
            show_right: false,
            sidebar_modes: Default::default(),
            dark: cc.egui_ctx.theme() == egui::Theme::Dark,
            plugins,
            removed_plugins,
            page_pan: Default::default(),
            selection_scroll: None,
            appearance,
            system_theme: Default::default(),
            palette,
            cache: CommonMarkCache::default(),
            dialog: None,
            dialog_input: String::new(),
            confirm_trash: true,
            dialog_skip_trash: false,
            dialog_path: None,
            dialog_focus: false,
            dialog_instance: 0,
            dialog_stem_selected: false,
            dialog_selected: 0,
            settings_page: Default::default(),
            voice: rustidian::voice_account::state_base()
                .map(|base| rustidian::voice_account::Settings::load(&base))
                .unwrap_or_default(),
            voice_form: Default::default(),
            dictation_target: None,
            files: rustidian::search::FileMatcher::new(Vec::new()),
            elsewhere: None,
            open_history: rustidian::voice_account::state_base()
                .map(|base| {
                    rustidian::frecency::History::load(&rustidian::frecency::History::file(&base))
                })
                .unwrap_or_default(),
            open_history_version: 0,
            pending: None,
            error: None,
            voice_fallback: None,
            status: "Ready".into(),
            allow_close: false,
            started,
            first_frame: true,
            window_title: String::new(),
            ctx: cc.egui_ctx.clone(),
            loading: None,
            rename_job: None,
            rename_input: None,
            #[cfg(unix)]
            launches: None,
            #[cfg(target_os = "macos")]
            pending_uris: Vec::new(),
            #[cfg(unix)]
            showing: Vec::new(),
            attention_check: Some(Instant::now() + ATTENTION_DELAY),
            watcher: None,
            watch_events: None,
            watch_overflow: Arc::default(),
            refresh_due: None,
            refresh_paths: Default::default(),
            refresh_required: false,
            loading_root: None,
            vault_listed: false,
            listed: None,
            provisional: None,
            open: VaultOpenMode {
                for_file: startup_for_file,
                startup_document: startup_document.clone(),
                explicit,
            },
            vault_mode: VaultOpenMode::default(),
            index_spawn_retried: false,
            refresh_pending: false,
            watcher_root: None,
            initial_open_fallback: None,
            find: Default::default(),
            editor: Default::default(),
            title: Default::default(),
            pending_anchor: None,
            new_tab_gesture: false,
            properties: Default::default(),
            sort_descending: false,
            custom_order: false,
            explorer_order: Default::default(),
            folder_toggle: Default::default(),
            any_folder_open: false,
            reveal_folder: None,
            revealed_note: None,
            reset_tree_scroll: false,
            bookmarks: Default::default(),
            show_bookmarks: false,
            right_tab: 0,
            ui_zoom: 1.0,
            document_font_size: theme::DEFAULT_DOCUMENT_FONT_SIZE,
            fonts: Default::default(),
            missing_fonts: Vec::new(),
            editor_preferences: Default::default(),
            autosave_enabled: true,
            autosave: Default::default(),
            vault_manager: Default::default(),
            saved_default_vault: rustidian::vaults::saved_default_vault(),
            env_default_vault: rustidian::vaults::env_default_vault(),
            plugin_import: Default::default(),
            open_picker: Default::default(),
            reveal_result: None,
            html_browser: Default::default(),
            css_reader: Default::default(),
            note_aids: Default::default(),
            home_note: String::new(),
            home_note_vault: None,
            template_source: None,
            template_choices: Err(String::new()),
            workspace_manager: Default::default(),
            sidebar_widths: [300.0, 234.0],
            restore_sidebars: [false; 2],
            recovery_config: Default::default(),
            recovery_history: None,
            recovery_recorder: None,
            closing_recorders: Vec::new(),
            recovery_revisions: Default::default(),
            recovery_changed_paths: Default::default(),
            recovery_index_paths: Default::default(),
            recovery_saved: Default::default(),
            recovery_manager: Default::default(),
            file_move: Default::default(),
            page_preview: Default::default(),
            graph: Default::default(),
            always_update_links: false,
        };
        crate::read_aloud_service::sync_floating_config(&app.voice);
        #[cfg(target_os = "macos")]
        {
            if let Some(error) = early_error {
                app.error = Some(error);
            }
            app.pending_uris.extend(early_urls);
        }
        app.open_provisional(&root);
        app.load_vault(VaultRequest {
            root,
            document: startup_document,
            explicit,
        });
        crate::phase_log::mark("app_new_done");
        app
    }

    fn view(&self) -> View {
        self.tabs
            .get(self.active)
            .map_or(View::Live, |tab| tab.view)
    }

    fn set_view(&mut self, view: View) {
        if matches!(view, View::Live | View::Read | View::Split)
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| rustidian::html_import::is_html(&tab.document.path))
            && !self.edit_html_as_markdown()
        {
            return;
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.set_view(view);
        }
        self.focus_editor();
    }

    fn focus_editor(&mut self) {
        self.editor.focus = self.tabs.get(self.active).is_some_and(|tab| {
            !matches!(tab.view, View::Read | View::Graph)
                && !tab.document.is_blank()
                && !tab.document.is_image()
        });
        self.ctx.request_repaint();
    }

    fn show_view_mode(&mut self, ui: &mut egui::Ui) {
        let current = self.view();
        let label = match current {
            View::Read => "Reading",
            View::Live => "Live preview",
            View::Source => "Source mode",
            View::Split => "Split view",
            View::Graph => "Graph",
        };
        let text = RichText::new(label).color(theme::accent(ui)).size(11.0);
        let mut requested = None;
        let plain_text = self.tabs.get(self.active).is_some_and(|tab| {
            tab.document.is_plain_text() && !rustidian::html_import::is_html(&tab.document.path)
        });
        let response = if current == View::Graph || plain_text {
            ui.label(text)
        } else {
            ui.menu_button(text, |ui| {
                theme::menu_style(ui);
                for (name, view) in [
                    ("Reading", View::Read),
                    ("Source mode", View::Source),
                    ("Live Preview", View::Live),
                ] {
                    let choice = ui.selectable_label(current == view, name);
                    if crate::ui_probe::enabled() {
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("view-choice:{name}"),
                            choice.rect,
                        );
                    }
                    if choice.clicked() {
                        requested = Some(view);
                        ui.close();
                    }
                }
            })
            .response
        };
        if crate::ui_probe::enabled() {
            crate::ui_probe::record(ui.ctx(), format!("view-mode:{label}"), response.rect);
        }
        if let Some(view) = requested {
            self.set_view(view);
        }
    }

    fn toggle_reading(&mut self) {
        if self
            .tabs
            .get(self.active)
            .is_some_and(|tab| rustidian::html_import::is_html(&tab.document.path))
        {
            self.set_view(View::Read);
            return;
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.toggle_reading();
        }
        self.focus_editor();
    }

    fn edit_html_as_markdown(&mut self) -> bool {
        let Some(tab) = self.tabs.get(self.active) else {
            return false;
        };
        let Some(vault) = &mut self.vault else {
            return false;
        };
        if tab.document.loading().is_some() {
            self.error = Some("Wait for the source file to load before converting it.".into());
            return false;
        }
        match vault.import_html(&tab.document) {
            Ok(document) => {
                let path = document.path.clone();
                self.error = None;
                self.open_note_at(&path, true);
                let Some(tab) = self
                    .tabs
                    .get_mut(self.active)
                    .filter(|tab| tab.document.path == path)
                else {
                    return false;
                };
                tab.set_view(View::Live);
                self.status = format!("Created {} from HTML", path.display());
                true
            }
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }

    /// Show a cold launch's target note from its own file before the vault
    /// index is ready; `reconcile_provisional` merges it once the index arrives.
    fn open_provisional(&mut self, root: &Path) {
        let Some(OpenDocument { path, fragment }) = self.open.startup_document.clone() else {
            return;
        };
        // Leave standalone HTML for the normal browser handoff after the
        // listing arrives. Explicit source tabs are restored independently.
        if rustidian::html_import::is_html(&path) {
            return;
        }
        let Ok(document) = Document::pending_note(root, &path) else {
            return;
        };
        crate::phase_log::mark("provisional_open_start");
        document.request_contents(&self.ctx);
        let absolute = root.join(&path);
        let mut tab = Tab::new(document);
        self.editor_preferences.apply(&mut tab);
        let tab_id = tab.id();
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        self.tabs[self.active].destination = fragment.clone().map(Destination::Heading);
        self.provisional = Some(ProvisionalState { tab_id, fragment });
        self.record_open(&absolute);
        self.cache = CommonMarkCache::default();
        self.find = Default::default();
        self.focus_editor();
        crate::phase_log::mark("provisional_tab_ready");
    }

    fn has_provisional(&self) -> bool {
        self.provisional
            .as_ref()
            .is_some_and(|state| self.tabs.iter().any(|tab| tab.id() == state.tab_id))
    }

    fn take_provisional(&mut self) -> Option<Provisional> {
        let state = self.provisional.take()?;
        let index = self.tabs.iter().position(|tab| tab.id() == state.tab_id)?;
        let tab = self.tabs.remove(index);
        Some(Provisional {
            tab,
            fragment: state.fragment,
        })
    }

    fn reconcile_provisional(&mut self, provisional: Provisional) {
        let (tabs, active, fragment) = crate::session::merge_provisional(
            provisional.tab,
            std::mem::take(&mut self.tabs),
            None,
            provisional.fragment,
        );
        self.tabs = tabs;
        self.active = active;
        if let Some(fragment) = fragment {
            if self.tabs[self.active].document.loading().is_some() {
                self.tabs[self.active].destination = Some(Destination::Heading(fragment));
            } else {
                match self.view() {
                    View::Read | View::Split => self.pending_anchor = Some(fragment),
                    View::Live | View::Source => {
                        if rustidian::structure::find_anchor(
                            &self.tabs[self.active].document.text,
                            &fragment,
                        )
                        .is_some()
                        {
                            self.jump_to_anchor(&fragment);
                        }
                    }
                    View::Graph => {}
                }
            }
        }
        self.cache = CommonMarkCache::default();
        self.find = Default::default();
        self.focus_editor();
    }

    fn load_vault(&mut self, request: VaultRequest) {
        crate::phase_log::mark("vault_load_start");
        let deferred = request.clone();
        if self.defer_saves(self.tab_ids(), false, None, false, move |app| {
            app.load_vault(deferred)
        }) {
            return;
        }
        self.open = VaultOpenMode::from_request(&request);
        let root = request.root;
        self.settle_saves();
        self.storage.generation += 1;
        if let Some(copying) = &self.storage.copying
            && copying.root != root
        {
            copying.cancelled.store(true, Ordering::Release);
        }
        self.plugins
            .dispatch(&crate::plugins::PluginEvent::VaultClosed);
        self.page_pan = Default::default();
        self.persist_session();
        if self.loading.is_some() && self.loading_root.is_none() {
            // A refresh of the active vault was running; rerun it if this
            // switch is cancelled or fails.
            self.refresh_pending = true;
        }
        self.loading_root = Some(root.clone());
        self.vault_listed = false;
        self.queue_index(root);
        self.status = "Opening vault…".into();
    }

    /// A vault open whose path-only listing has not landed yet: the window shows
    /// the opening placeholder and blocks edits until the listing arrives.
    fn opening_unlisted(&self) -> bool {
        self.loading_root.is_some() && !self.vault_listed
    }

    /// Status-bar text for the background content index: "Listing files…"
    /// until the walk reports its total, then processed/total notes.
    fn index_progress_text(&self) -> String {
        let Some(loading) = &self.loading else {
            return String::new();
        };
        let total = loading.progress.total();
        if total == 0 {
            "Listing files…".into()
        } else {
            format!("Indexing {}/{} notes…", loading.progress.processed(), total)
        }
    }

    /// A path-only vault is installed without its content index because a
    /// pending switch replaced the index worker: restart its index so the
    /// vault reconciles normally instead of staying path-only.
    fn resume_listed_index(&mut self) {
        let Some(listed) = self.listed.clone() else {
            return;
        };
        if self
            .vault
            .as_ref()
            .is_none_or(|vault| vault.root != listed.root)
        {
            self.listed = None;
            return;
        }
        self.loading_root = Some(listed.root.clone());
        self.vault_listed = true;
        // The resumed index rescans the active vault, covering a refresh that
        // was skipped while the switch was pending.
        self.refresh_pending = false;
        // Restore the listed vault's own open mode: the cancelled or failed
        // switch may have replaced the file scope, startup document and
        // explicit flag before its listing arrived.
        self.open = listed.resume_mode();
        self.queue_index(listed.root);
    }

    /// Runs a refresh of the active vault that was skipped while a pending
    /// switch owned the index worker.
    fn flush_refresh_pending(&mut self) {
        if !self.refresh_pending || self.loading.is_some() || self.loading_root.is_some() {
            return;
        }
        self.refresh_pending = false;
        if let Some(root) = self.vault.as_ref().map(|vault| vault.root.clone()) {
            self.queue_index(root);
        }
    }

    /// Install the path-only listing sent before the content index: the tree,
    /// filename search and the active note become usable while the index builds.
    fn apply_listing(&mut self, ctx: &egui::Context, prepared: PreparedListing) {
        if self.loading_root.is_none() {
            return;
        }
        let PreparedListing { vault, tree, files } = prepared;
        self.install_vault(ctx, vault, tree, files, true);
    }

    /// Make `vault` the open vault: reset the per-vault workspace state, restore
    /// the saved session (or open the active note) and show it. `listed` marks a
    /// path-only listing whose content index still builds in the background.
    fn install_vault(
        &mut self,
        ctx: &egui::Context,
        vault: Vault,
        tree: Tree,
        files: rustidian::search::FileMatcher,
        listed: bool,
    ) {
        self.file_move = Default::default();
        self.page_preview.close();
        self.closed_tabs.clear();
        self.deletions.clear();
        self.always_update_links =
            rustidian::paths::read_obsidian::<serde_json::Value>(&vault.root, "app.json")
                .unwrap_or_else(|error| {
                    self.error = Some(error);
                    Default::default()
                })
                .get("alwaysUpdateLinks")
                .and_then(|value| value.as_bool())
                .unwrap_or(false);
        self.workspace_manager.open = false;
        self.recovery_manager = Default::default();
        self.retire_recorder();
        self.recovery_history = None;
        self.recovery_revisions.clear();
        self.recovery_changed_paths.clear();
        self.recovery_index_paths.clear();
        self.recovery_saved.clear();
        self.recovery_config = rustidian::recovery::Config::from_obsidian(&vault.root)
            .unwrap_or_else(|error| {
                self.error = Some(error);
                Default::default()
            });
        self.sidebar_widths = [300.0, 234.0];
        self.restore_sidebars = [true; 2];
        self.sidebar_modes = Default::default();
        self.bookmarks = Default::default();
        self.right_tab = 0;
        self.ui_zoom = 1.0;
        let appearance =
            rustidian::paths::read_obsidian::<serde_json::Value>(&vault.root, "appearance.json")
                .unwrap_or_else(|error| {
                    self.error = Some(error);
                    Default::default()
                });
        self.fonts = theme::fonts::Fonts::from_obsidian(&appearance);
        self.document_font_size = appearance
            .get("baseFontSize")
            .and_then(serde_json::Value::as_u64)
            .map_or(theme::DEFAULT_DOCUMENT_FONT_SIZE, |size| {
                size.clamp(10, 30) as u8
            });
        self.editor_preferences = Default::default();
        self.autosave_enabled = true;
        self.confirm_trash = true;
        ctx.set_zoom_factor(1.0);
        self.show_bookmarks = false;
        self.sort_descending = false;
        self.folder_toggle = Default::default();
        self.any_folder_open = false;
        self.reveal_folder = None;
        self.reset_tree_scroll = true;
        let (note_aids, import_errors) =
            rustidian::note_aids::Config::from_obsidian_partial(&vault.root);
        self.note_aids = note_aids;
        if !import_errors.is_empty() {
            self.error = Some(import_errors.join("\n"));
        }
        let first = vault
            .notes
            .iter()
            .find(|n| n.path == Path::new("Home.md"))
            .or_else(|| vault.notes.first())
            .map(|n| n.path.clone());
        let had_provisional = self.provisional.is_some();
        let provisional = self.take_provisional();
        self.tabs.clear();
        self.active = 0;
        self.search.clear();
        self.refresh_due = None;
        self.refresh_paths.clear();
        self.refresh_required = false;
        self.tree = tree;
        self.files = files;
        self.search_cache.invalidate();
        eprintln!(
            "vault={} notes={} index_us={} warnings={}",
            vault.root.display(),
            vault.notes.len(),
            vault.index_time.as_micros(),
            vault.warnings.len()
        );
        // A file opened from outside (an agent, `op`) names its folder only to
        // read it; opening it does not mean the user chose that vault. An explicit vault
        // open (Open folder, chooser, vault URL, CLI folder) restores a removed
        // pin; a file or automatic startup open leaves it removed.
        let explicit_vault = std::mem::take(&mut self.open.explicit);
        if self.open.startup_document.is_none() {
            let result = if explicit_vault {
                self.vault_manager.reopen(&vault.root)
            } else {
                self.vault_manager.remember(&vault.root)
            };
            if let Err(error) = result {
                self.error = Some(error);
            }
        }
        self.storage.generation += 1;
        self.vault = Some(vault);
        self.vault_listed = listed;
        self.vault_mode = self.open.resumed();
        self.refresh_pending = false;
        self.listed = if listed {
            self.vault
                .as_ref()
                .map(|vault| ListedVault::capture(vault.root.clone(), &self.open))
        } else {
            None
        };
        self.vault_manager.close();
        crate::phase_log::mark(&format!(
            "{} {}",
            if listed {
                "listing_installed"
            } else {
                "vault_ready"
            },
            self.vault
                .as_ref()
                .map(|vault| vault.root.display().to_string())
                .unwrap_or_default()
        ));
        crate::phase_log::mark("session_restore_start");
        let restored = self.restore_session(ctx);
        self.apply_sidebar_mode();
        crate::phase_log::mark("session_restore_end");
        self.missing_fonts = theme::set_fonts(ctx, &self.fonts);
        let mut check_first_note = false;
        if had_provisional {
            self.open.startup_document = None;
            if let Some(provisional) = provisional {
                self.reconcile_provisional(provisional);
            }
        } else {
            if !restored
                && self.open.startup_document.is_none()
                && let Some(path) = first
            {
                self.open_note(&path);
                check_first_note = self
                    .tabs
                    .iter()
                    .all(|tab| tab.document.is_blank() || tab.document.loading().is_some());
            }
            if let Some(document) = self.open.startup_document.take() {
                let html = rustidian::html_import::is_html(&document.path);
                self.open_requested_document(document);
                if !restored && !html && self.tabs.iter().all(|tab| tab.document.is_blank()) {
                    check_first_note = true;
                }
            }
        }
        self.initial_open_fallback = if listed && check_first_note {
            Some((
                self.tabs.iter().map(Tab::id).collect::<Vec<_>>(),
                self.active,
            ))
        } else {
            None
        };
        if listed {
            // The status-bar progress label next to the spinner shows the index;
            // the left status keeps the note count like the finished index does.
            self.status = format!(
                "{} notes",
                self.vault.as_ref().map_or(0, |vault| vault.notes.len())
            );
        }
    }

    fn queue_index(&mut self, root: PathBuf) {
        self.queue_index_for(root, None);
    }

    fn queue_index_for(
        &mut self,
        root: PathBuf,
        changes: Option<&std::collections::HashSet<PathBuf>>,
    ) {
        if self
            .loading_root
            .as_ref()
            .is_some_and(|opening| *opening != root)
        {
            // A pending switch owns the index worker; refresh the active vault
            // once that switch is cancelled or fails.
            self.refresh_pending = true;
            return;
        }
        self.recovery_index_paths
            .extend(self.recovery_changed_paths.drain());
        let (sender, receiver) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(rustidian::vault::IndexProgress::new());
        self.loading = Some(Loading {
            receiver,
            cancelled: cancelled.clone(),
            progress: progress.clone(),
        });
        let ctx = self.ctx.clone();
        let opening_root = self.loading_root.as_deref() == Some(root.as_path());
        let for_file = if opening_root {
            self.open.for_file
        } else {
            self.vault_mode.for_file
        };
        let listing = opening_root && !self.vault_listed;
        // A failed cross-vault file request must leave the old workspace intact.
        let switching_document = self
            .open
            .startup_document
            .as_ref()
            .filter(|_| listing && self.vault.is_some())
            .map(|document| document.path.clone());
        let refreshing = self
            .vault
            .as_ref()
            .filter(|vault| self.loading_root.is_none() && vault.root == root);
        let previous = refreshing
            .map(|vault| vault.notes.clone())
            .unwrap_or_default();
        let overflow_signal = Arc::downgrade(&self.watch_overflow);
        let watcher_matches = self.watcher_root.as_deref() == Some(root.as_path());
        let current_watch = refreshing
            .and_then(|_| self.watcher.clone())
            .filter(|_| watcher_matches);
        // File events identify the non-indexed documents worth reopening.
        // An explicit refresh (or watcher overflow) checks every clean tab.
        let mut targets = Vec::new();
        if let Some(vault) = refreshing {
            for tab in &self.tabs {
                let doc = &tab.document;
                if doc.is_blank() || doc.dirty() || doc.loading().is_some() || tab.pages.is_some() {
                    continue;
                }
                let guest = vault.is_guest(&doc.path);
                if !rustidian::vault::is_markdown(&doc.path) || guest {
                    let absolute = root.join(&doc.path);
                    if changes
                        .is_some_and(|paths| !paths.iter().any(|path| absolute.starts_with(path)))
                    {
                        continue;
                    }
                }
                targets.push((tab.id(), doc.path.clone(), doc.saved_revision(), guest));
            }
        }
        let spawned = std::thread::Builder::new()
            .name("rustidian-index".into())
            .spawn(move || {
                crate::phase_log::mark("index_worker_start");
                if listing {
                    let prepare_listing = || -> Result<PreparedListing, String> {
                        let listing = Vault::list_cancellable(&root, for_file, || {
                            cancelled.load(Ordering::Relaxed)
                        })?;
                        crate::phase_log::mark("listing_paths_walked");
                        let tree = Tree::from_paths(
                            &listing.notes,
                            &listing.attachments,
                            &listing.folders,
                        );
                        crate::phase_log::mark("listing_tree_built");
                        let files = rustidian::search::FileMatcher::from_paths(
                            &listing.notes,
                            &listing.attachments,
                        );
                        let vault = Vault::from_listing(&listing);
                        if let Some(path) = switching_document {
                            vault.open_tab(&path)?;
                        }
                        crate::phase_log::mark("listing_ready");
                        Ok(PreparedListing { vault, tree, files })
                    };
                    match prepare_listing() {
                        Ok(prepared) => {
                            if cancelled.load(Ordering::Relaxed) {
                                return;
                            }
                            crate::phase_log::mark("listing_worker_sent");
                            let _ = sender.send(Ok(IndexEvent::Listing(prepared)));
                            ctx.request_repaint();
                        }
                        Err(error) => {
                            let _ = sender.send(Err(error));
                            ctx.request_repaint();
                            return;
                        }
                    }
                }
                let prepare = || -> Result<_, String> {
                    let mut vault = Vault::open_with_snapshot_progress(
                        &root,
                        for_file,
                        &previous,
                        || cancelled.load(Ordering::Relaxed),
                        Some(&progress),
                    )?;
                    crate::phase_log::mark("index_vault_opened");
                    drop(previous);
                    let mut refreshed = Vec::with_capacity(targets.len());
                    for (id, path, revision, guest) in targets {
                        if cancelled.load(Ordering::Relaxed) {
                            return Err("Opening cancelled.".into());
                        }
                        if vault.busy_notes().contains(&path) {
                            // Keep the existing tab until the lease is released.
                            continue;
                        }
                        let contents = if let Some(text) = vault.indexed_text(&path) {
                            if text.contains('\0') {
                                Refreshed::File(Err(
                                    "This file contains binary data and cannot be edited as text."
                                        .into(),
                                ))
                            } else {
                                Refreshed::Indexed
                            }
                        } else {
                            let absolute = vault.root.join(&path);
                            match std::fs::symlink_metadata(&absolute) {
                                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                                    Refreshed::Missing
                                }
                                Err(e) => Refreshed::File(Err(e.to_string())),
                                Ok(meta) if !meta.is_file() => Refreshed::File(Err(
                                    "The note is no longer a regular file.".into(),
                                )),
                                Ok(_) if guest => Refreshed::File(vault.open_guest(&path)),
                                Ok(_) => Refreshed::File(vault.open_tab(&path)),
                            }
                        };
                        refreshed.push(TabRefresh {
                            id,
                            path,
                            revision,
                            contents,
                        });
                    }
                    let tree = Tree::from_vault(&vault);
                    crate::phase_log::mark("index_tree_built");
                    if cancelled.load(Ordering::Relaxed) {
                        return Err("Opening cancelled.".into());
                    }
                    let files = rustidian::search::FileMatcher::from_vault(&vault);
                    crate::phase_log::mark("index_matcher_built");
                    let update = |watch: &mut rustidian::watcher::Watch| {
                        watch.update(&vault.folders, || cancelled.load(Ordering::Relaxed))
                    };
                    if let Some(watch) = current_watch {
                        let update =
                            update(&mut watch.lock().unwrap_or_else(PoisonError::into_inner));
                        crate::phase_log::mark(&format!(
                            "index_watcher_ready {}",
                            if update.is_ok() { "ok" } else { "error" }
                        ));
                        return Ok(PreparedVault {
                            refreshed,
                            watched: matches!(update, Ok(true)),
                            watch_warning: update
                                .err()
                                .map(|error| rustidian::watcher::describe(&error)),
                            vault,
                            tree,
                            files,
                            monitoring: None,
                        });
                    }
                    let (events_sender, events) = mpsc::sync_channel(256);
                    let overflow = Arc::new(AtomicBool::new(false));
                    let handler_overflow = overflow.clone();
                    let handler_ctx = ctx.clone();
                    let watch_root = vault.root.clone();
                    let watcher = rustidian::watcher::Watch::new(
                        &vault.root,
                        move |event: notify::Result<notify::Event>| {
                            if let Ok(event) = &event
                                && (!(event.kind.is_modify()
                                    || event.kind.is_create()
                                    || event.kind.is_remove())
                                    || !event.paths.iter().any(|path| {
                                        path.strip_prefix(&watch_root).is_ok_and(|relative| {
                                            !rustidian::vault::is_ignored_path(relative)
                                        })
                                    }))
                            {
                                return;
                            }
                            if matches!(
                                events_sender.try_send(event),
                                Err(mpsc::TrySendError::Full(_))
                            ) {
                                handler_overflow.store(true, Ordering::Relaxed);
                            }
                            handler_ctx.request_repaint();
                        },
                    );
                    let (watcher, update) = match watcher {
                        Ok(mut watch) => {
                            let update = update(&mut watch);
                            (Some(Arc::new(Mutex::new(watch))), update)
                        }
                        Err(error) => (None, Err(error)),
                    };
                    crate::phase_log::mark(&format!(
                        "index_watcher_ready {}",
                        if update.is_ok() { "ok" } else { "error" }
                    ));
                    Ok(PreparedVault {
                        refreshed,
                        watched: matches!(update, Ok(true)),
                        watch_warning: update
                            .err()
                            .map(|error| rustidian::watcher::describe(&error)),
                        vault,
                        tree,
                        files,
                        monitoring: Some(Monitoring {
                            watcher,
                            events,
                            overflow,
                        }),
                    })
                };
                match prepare() {
                    Ok(prepared) => {
                        if cancelled.load(Ordering::Relaxed) {
                            return;
                        }
                        crate::phase_log::mark("index_worker_sent");
                        // Publish every available note first. A lease release is not
                        // a content change, so the watcher may never signal it.
                        let busy = prepared.vault.busy_notes().to_vec();
                        let refresh_scheduled = listing || prepared.watched;
                        let signal = prepared
                            .monitoring
                            .as_ref()
                            .map_or(overflow_signal, |monitor| Arc::downgrade(&monitor.overflow));
                        if sender.send(Ok(IndexEvent::Ready(prepared))).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                        if !busy.is_empty() && !refresh_scheduled {
                            for delay in [100, 200, 400, 800, 1600, 3200] {
                                std::thread::sleep(Duration::from_millis(delay));
                                let Some(signal) = signal.upgrade() else {
                                    break;
                                };
                                if busy.iter().any(|path| Vault::can_open_note(&root, path)) {
                                    signal.store(true, Ordering::Relaxed);
                                    ctx.request_repaint();
                                    break;
                                }
                            }
                        }
                    }
                    Err(error) => {
                        let _ = sender.send(Err(error));
                        ctx.request_repaint();
                    }
                }
            });
        if let Err(error) = spawned {
            let failed_root = self.loading_root.take();
            self.loading = None;
            if self.vault.is_some() {
                self.open = self.vault_mode.clone();
            }
            crate::notices::once(
                &self.ctx,
                "index-worker",
                format!("Cannot start vault indexing: {error}"),
            );
            if failed_root.is_some()
                && self.listed.is_some()
                && self.vault.as_ref().is_some_and(|vault| {
                    self.listed
                        .as_ref()
                        .is_some_and(|listed| vault.root == listed.root)
                })
                && !self.index_spawn_retried
            {
                self.index_spawn_retried = true;
                self.resume_listed_index();
                return;
            }
            self.index_spawn_retried = false;
            self.vault_listed = false;
            self.flush_refresh_pending();
        } else {
            self.index_spawn_retried = false;
        }
    }

    // The directory walk can nominate a file that the full index rejects.
    // Whichever finishes last (index or active read) can resolve that choice.
    fn finish_auto_open(&mut self) {
        let Some((ids, active)) = &self.initial_open_fallback else {
            return;
        };
        if self.loading_root.is_some() {
            return;
        }
        if *active != self.active || self.tabs.iter().map(Tab::id).ne(ids.iter().copied()) {
            self.initial_open_fallback = None;
            return;
        }
        if let Some(tab) = self.tabs.get(self.active)
            && !tab.document.is_blank()
        {
            match tab.document.loading().map(|load| load.result.get()) {
                Some(None) => return,
                Some(Some(Err(_))) => {}
                _ => {
                    self.initial_open_fallback = None;
                    return;
                }
            }
        }
        self.initial_open_fallback = None;
        if let Some(vault) = &self.vault
            && vault.content_indexed()
            && let Some(note) = vault
                .notes
                .iter()
                .find(|note| note.path == Path::new("Home.md"))
                .or_else(|| vault.notes.first())
        {
            let path = note.path.clone();
            self.open_note(&path);
        }
    }

    fn background(&mut self, ctx: &egui::Context) {
        self.finish_auto_open();
        self.poll_html_browser();
        if let Some(cfg) = crate::read_aloud_service::take_floating_config_changed() {
            let before = self.voice.clone();
            self.voice.floating_button_hidden = cfg.hidden;
            self.voice.floating_button_pinned = cfg.pinned;
            self.voice.floating_button_pos = cfg.pos;
            if let Some(base) = rustidian::voice_account::state_base()
                && let Err(error) = self.voice.save(&base)
                && !voice_ui::reload_voice_settings_on_conflict(&mut self.voice, &error)
            {
                self.voice = before;
            }
        }
        crate::read_aloud_service::sync_floating_config(&self.voice);
        if let Some(error) = crate::read_aloud_service::take_error() {
            crate::notices::report(ctx, error);
        }
        crate::ui_probe::metric(
            ctx,
            "save-pending",
            f32::from(u8::from(self.storage.writing())),
        );
        crate::ui_probe::metric(
            ctx,
            "folder-copy-pending",
            f32::from(u8::from(self.storage.copying.is_some())),
        );
        crate::ui_probe::metric(
            ctx,
            "vault-loading",
            f32::from(u8::from(self.loading_root.is_some())),
        );
        crate::ui_probe::metric(
            ctx,
            "vault-indexing",
            f32::from(u8::from(self.loading.is_some())),
        );
        if self.watch_overflow.swap(false, Ordering::Relaxed) {
            self.refresh_required = true;
            self.refresh_due = Some(Instant::now() + Duration::from_millis(150));
        }
        let mut renamed = Vec::new();
        if let Some(events) = &self.watch_events {
            for _ in 0..256 {
                let Ok(event) = events.try_recv() else {
                    break;
                };
                match event {
                    Ok(event)
                        if (event.kind.is_modify()
                            || event.kind.is_create()
                            || event.kind.is_remove())
                            && self.vault.as_ref().is_some_and(|vault| {
                                event.paths.iter().any(|path| {
                                    path.strip_prefix(&vault.root).is_ok_and(|relative| {
                                        !rustidian::vault::is_ignored_path(relative)
                                    })
                                })
                            })
                            && (matches!(
                                event.kind,
                                notify::EventKind::Create(notify::event::CreateKind::Folder)
                                    | notify::EventKind::Remove(notify::event::RemoveKind::Folder)
                                    | notify::EventKind::Modify(notify::event::ModifyKind::Name(_))
                            ) || event.paths.iter().any(|p| {
                                p.is_dir()
                                    || rustidian::assets::is_media(p)
                                    || rustidian::vault::is_text_document(p)
                                    || p.extension().is_none()
                            })) =>
                    {
                        if let Some(vault) = &self.vault {
                            if matches!(
                                event.kind,
                                notify::EventKind::Modify(notify::event::ModifyKind::Name(
                                    notify::event::RenameMode::Both
                                ))
                            ) && let [from, to] = event.paths.as_slice()
                                && let (Ok(from), Ok(to)) =
                                    (from.strip_prefix(&vault.root), to.strip_prefix(&vault.root))
                                && from != to
                                && !rustidian::vault::is_ignored_path(from)
                                && !rustidian::vault::is_ignored_path(to)
                                && from
                                    .components()
                                    .chain(to.components())
                                    .all(|part| matches!(part, std::path::Component::Normal(_)))
                            {
                                renamed.push((from.to_owned(), to.to_owned()));
                            }
                            for path in &event.paths {
                                if let Ok(relative) = path.strip_prefix(&vault.root)
                                    && rustidian::vault::is_markdown(relative)
                                    && !rustidian::vault::is_ignored_path(relative)
                                {
                                    self.recovery_changed_paths.insert(relative.to_owned());
                                }
                            }
                        }
                        for path in event
                            .paths
                            .iter()
                            .filter(|path| rustidian::assets::is_image(path))
                        {
                            ctx.forget_image(&format!("file://{}", path.display()));
                            ctx.forget_image(&format!(
                                "file://{}",
                                rustidian::paths::markdown_destination(Path::new(""), path)
                            ));
                        }
                        self.refresh_paths.extend(event.paths);
                        self.refresh_due = Some(Instant::now() + Duration::from_millis(150));
                    }
                    Err(error) => {
                        let warning = rustidian::watcher::describe(&error);
                        crate::notices::once(ctx, FOLDER_ACCESS, warning);
                    }
                    _ => {}
                }
            }
        }
        if !renamed.is_empty() {
            for (source, destination) in renamed {
                self.relocate_paths(&source, &destination);
            }
            self.persist_session();
        }
        if self.loading.is_none() && self.refresh_due.is_some_and(|due| Instant::now() >= due) {
            self.refresh_due = None;
            let paths = std::mem::take(&mut self.refresh_paths);
            let required = std::mem::take(&mut self.refresh_required);
            if let Some(root) = self.vault.as_ref().map(|vault| vault.root.clone())
                && (required || !paths.iter().all(|path| self.holds_known_text(path)))
            {
                self.queue_index_for(root, (!required).then_some(&paths));
            }
        }
        let result = self
            .loading
            .as_ref()
            .and_then(|loading| match loading.receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                    "Vault indexing stopped. Try opening the folder again.".into(),
                )),
            });
        if let Some(result) = result {
            let result = match result {
                Ok(IndexEvent::Listing(listing)) => {
                    crate::phase_log::mark("listing_received");
                    self.apply_listing(ctx, listing);
                    None
                }
                Ok(IndexEvent::Ready(prepared)) => Some(Ok(prepared)),
                Err(error) => Some(Err(error)),
            };
            if let Some(result) = result {
                crate::phase_log::mark("prepared_vault_received");
                self.loading = None;
                match result {
                    Ok(prepared) => {
                        let PreparedVault {
                            mut vault,
                            refreshed,
                            tree,
                            files,
                            monitoring,
                            watched,
                            watch_warning,
                        } = prepared;
                        if let Some(Monitoring {
                            watcher,
                            events,
                            overflow,
                        }) = monitoring
                        {
                            self.watcher = watcher;
                            self.watcher_root = Some(vault.root.clone());
                            self.watch_events = Some(events);
                            self.watch_overflow = overflow;
                        }
                        if let Some(warning) = watch_warning {
                            crate::notices::once(ctx, FOLDER_ACCESS, warning);
                        }
                        let opening = self.loading_root.take().is_some();
                        let listed = std::mem::take(&mut self.vault_listed);
                        if opening && listed {
                            crate::phase_log::mark(&format!(
                                "vault_ready {}",
                                vault.root.display()
                            ));
                        }
                        if opening && !listed {
                            self.graph.reset();
                            self.install_vault(ctx, vault, tree, files, false);
                        } else {
                            self.graph.invalidate();
                            // Indexing already read these saved bytes off the UI thread.
                            // Capture changed files even when they have no editor tab.
                            for path in self.recovery_index_paths.drain() {
                                if let Some(text) = vault.indexed_text(&path) {
                                    self.recovery_saved.insert(path, text.to_owned());
                                }
                            }
                            // A rescan must not forget files opened from outside the vault.
                            if let Some(old) = &self.vault {
                                vault.keep_guests(old);
                            }
                            // A clean tab whose file vanished follows the file if it
                            // moved, and closes quietly if it was deleted.
                            let mut moved = Vec::new();
                            let mut gone = Vec::new();
                            for update in refreshed {
                                let path = update.path;
                                // An edit, a save or navigation during the scan wins.
                                let id = update.id;
                                let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id() == id)
                                else {
                                    continue;
                                };
                                if tab.document.path != path
                                    || tab.document.saved_revision() != update.revision
                                    || tab.document.dirty()
                                {
                                    continue;
                                }
                                match update.contents {
                                    Refreshed::Indexed => {
                                        if let Some(text) = vault.indexed_text(&path)
                                            && text != tab.document.text
                                        {
                                            let text = text.to_owned();
                                            tab.replace(Document::provisional(path, text));
                                        }
                                    }
                                    Refreshed::Missing => {
                                        match vault.find_moved(&path, &tab.document.text) {
                                            Some(to) => moved.push((path, to)),
                                            None => gone.push(tab.id()),
                                        }
                                    }
                                    Refreshed::File(Ok(document)) => {
                                        if document.loading().is_some()
                                            || document.text != tab.document.text
                                        {
                                            tab.replace(document);
                                        }
                                    }
                                    Refreshed::File(Err(error)) => {
                                        crate::notices::once(ctx, FOLDER_ACCESS, error)
                                    }
                                }
                            }
                            self.tree = tree;
                            self.files = files;
                            self.search_cache.invalidate();
                            self.storage.generation += 1;
                            self.vault = Some(vault);
                            self.listed = None;
                            self.refresh_pending = false;
                            let changed = !moved.is_empty() || !gone.is_empty();
                            for (from, to) in moved {
                                self.relocate_tabs(&from, &to);
                            }
                            for id in gone {
                                if let Some(index) = self.tabs.iter().position(|tab| tab.id() == id)
                                {
                                    self.close_tab(index);
                                }
                            }
                            if changed {
                                self.persist_session();
                            }
                            self.finish_auto_open();
                        }
                        if let Some(vault) = &self.vault {
                            let count = vault.notes.len() + vault.busy_notes().len();
                            self.status = if vault.busy_notes().is_empty() {
                                if count == 1 {
                                    "1 note".into()
                                } else {
                                    format!("{count} notes")
                                }
                            } else {
                                format!(
                                    "{count} total · {} waiting for access",
                                    vault.busy_notes().len()
                                )
                            };
                            if !vault.warnings.is_empty() {
                                // Each path goes to the log; the window gets one short line,
                                // once per vault, however often the folder is rescanned.
                                for warning in &vault.warnings {
                                    eprintln!("not indexed: {warning}");
                                }
                                let count = vault.warnings.len();
                                crate::notices::once(
                                    ctx,
                                    FOLDER_ACCESS,
                                    format!(
                                        "{count} item{} could not be indexed",
                                        if count == 1 { "" } else { "s" }
                                    ),
                                );
                            }
                        }
                        if watched || (opening && listed) {
                            // Catch changes during watch registration and refresh tabs
                            // opened from the listing after the worker started.
                            self.refresh_required = true;
                            self.refresh_due = Some(Instant::now() + Duration::from_millis(150));
                        }
                        self.cache = CommonMarkCache::default();
                    }
                    Err(error) => {
                        self.recovery_changed_paths
                            .extend(self.recovery_index_paths.drain());
                        let failed_root = self.loading_root.take();
                        let rescan = failed_root.is_none();
                        let listed = self.listed.clone();
                        self.vault_listed = false;
                        self.open.startup_document = None;
                        self.open.explicit = false;
                        self.provisional = None;
                        if self.vault_manager.open && !rescan {
                            self.vault_manager.show_error(error.clone());
                        }
                        if rescan {
                            crate::notices::once(ctx, FOLDER_ACCESS, error);
                        } else {
                            self.error = Some(error);
                        }
                        match listed {
                            // A pending switch failed; the previously listed vault
                            // still needs its content index.
                            Some(listed)
                                if failed_root.as_deref() != Some(listed.root.as_path()) =>
                            {
                                self.resume_listed_index();
                            }
                            Some(listed)
                                if failed_root.as_deref() == Some(listed.root.as_path()) =>
                            {
                                self.listed = None;
                                if self.vault.is_some() {
                                    self.open = self.vault_mode.clone();
                                }
                            }
                            _ => {
                                // A pending switch failed while the active vault
                                // was fully indexed: restore its open mode so a
                                // later rescan keeps the same scope.
                                if failed_root.is_some() && self.vault.is_some() {
                                    self.open = self.vault_mode.clone();
                                }
                            }
                        }
                        self.flush_refresh_pending();
                    }
                }
            }
        }
        let mut saves = Vec::new();
        for (index, tab) in self.tabs.iter().enumerate() {
            if self.autosave_enabled
                && !self.opening_unlisted()
                && !self.open_picker.active()
                && tab.document.dirty()
                && !tab.autosave_failed
                && !self.autosave.busy(tab.id())
                && let Some(edited) = tab.edited_at
            {
                let remaining = Duration::from_millis(600).saturating_sub(edited.elapsed());
                if remaining.is_zero() && self.pending.is_none() {
                    saves.push(index);
                } else {
                    ctx.request_repaint_after(remaining.max(Duration::from_millis(20)));
                }
            }
        }
        for index in saves {
            self.autosave(index);
        }
        // A running index wakes the window when it ends; repainting until then
        // would redraw an unchanged window every frame.
        if let Some(due) = self.refresh_due
            && self.loading.is_none()
        {
            ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
        }
        self.capture_recovery(ctx);
    }

    /// Whether a file the watcher reported holds what Rustidian already has
    /// for it, as after its own save; anything else needs a re-index.
    fn holds_known_text(&self, path: &Path) -> bool {
        let Some(vault) = &self.vault else {
            return false;
        };
        let Ok(relative) = path.strip_prefix(&vault.root) else {
            return false;
        };
        if rustidian::vault::is_ignored_path(relative) {
            return true;
        }
        let known = vault.indexed_text(relative).or_else(|| {
            self.tabs
                .iter()
                .find(|tab| tab.document.path == relative)
                .and_then(|tab| tab.document.saved_text())
        });
        known.is_some_and(|text| vault.matches_saved_bytes(relative, text))
    }

    // A vault switch must not wait for a disk flush in the editor frame.
    fn retire_recorder(&mut self) {
        self.closing_recorders
            .retain(|worker| !worker.is_finished());
        if let Some(recorder) = self.recovery_recorder.take() {
            self.closing_recorders.push(recorder.close());
        }
    }

    fn capture_recovery(&mut self, ctx: &egui::Context) {
        let Some(vault) = &self.vault else { return };
        if self.recovery_recorder.is_none() {
            match rustidian::recovery::History::open(&vault.root) {
                Ok(history) => {
                    let wake = ctx.clone();
                    self.recovery_recorder = Some(rustidian::recovery_capture::Recorder::start(
                        history.clone(),
                        self.recovery_config.clone(),
                        move || wake.request_repaint(),
                    ));
                    self.recovery_history = Some(history);
                }
                Err(error) => {
                    crate::notices::once(ctx, "history-open", error);
                    return;
                }
            }
        }
        let Some(recorder) = &mut self.recovery_recorder else {
            return;
        };
        if !recorder.configure(&self.recovery_config) {
            ctx.request_repaint_after(Duration::from_millis(20));
        }
        while let Ok(error) = recorder.errors.try_recv() {
            crate::notices::once(ctx, FOLDER_ACCESS, error);
        }
        if recorder.events.try_iter().count() > 0 {
            self.recovery_manager.changed(ctx);
        }
        self.recovery_manager.poll(ctx);
        if !self.recovery_manager.open {
            if let Some(error) = self.recovery_manager.take_error() {
                self.error = Some(error);
            }
            if let Some(notice) = self.recovery_manager.take_notice() {
                self.status = notice;
            }
        }
        for tab in &self.tabs {
            let document = &tab.document;
            // Restored tabs can hold different revisions of one path. Once a newer
            // save is queued, an older tab must never enqueue its stale copy again.
            if document.path.is_absolute()
                || !rustidian::vault::is_markdown(&document.path)
                || self
                    .recovery_revisions
                    .get(&document.path)
                    .is_some_and(|&queued| queued >= document.saved_revision())
            {
                continue;
            }
            if let Some(text) = document.saved_text() {
                if recorder.capture(&document.path, text, &self.recovery_config) {
                    self.recovery_saved.remove(&document.path);
                    self.recovery_revisions
                        .insert(document.path.clone(), document.saved_revision());
                } else {
                    ctx.request_repaint_after(Duration::from_millis(20));
                }
            }
        }
        let pending: Vec<_> = self.recovery_saved.keys().take(16).cloned().collect();
        for path in pending {
            let text = &self.recovery_saved[&path];
            if recorder.capture(&path, text, &self.recovery_config) {
                self.recovery_saved.remove(&path);
            } else {
                break;
            }
        }
        if !self.recovery_saved.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(20));
        }
    }

    fn open_recovery(&mut self, current_file: bool) {
        if let (Some(history), Some(vault)) = (&self.recovery_history, &self.vault) {
            let path = current_file
                .then(|| {
                    self.tabs
                        .get(self.active)
                        .filter(|tab| {
                            tab.view != View::Graph
                                && tab.document.path.is_relative()
                                && rustidian::vault::is_markdown(&tab.document.path)
                        })
                        .map(|tab| tab.document.path.clone())
                })
                .flatten();
            self.dialog = None;
            self.editor.focus = false;
            self.recovery_manager
                .open(history.clone(), vault, path, &self.ctx);
        }
    }

    fn restore_snapshot(&mut self, request: crate::recovery_ui::Restore) {
        if self.autosave.any_busy() {
            self.defer_saves(self.tab_ids(), false, None, false, move |app| {
                app.restore_snapshot(request)
            });
            return;
        }
        self.settle_saves();
        let result = match (&self.recovery_history, &mut self.vault) {
            (Some(history), Some(vault)) => history.restore(
                vault,
                &request.expected,
                request.version,
                chrono::Local::now().timestamp_millis(),
                &self.recovery_config,
            ),
            _ => Err("Open a vault first.".into()),
        };
        match result {
            Ok(document) => {
                let mut found = false;
                for tab in &mut self.tabs {
                    if tab.document.path == document.path {
                        tab.replace(document.clone());
                        found = true;
                    }
                }
                if !found {
                    self.tabs.push(Tab::new(document.clone()));
                    self.active = self.tabs.len() - 1;
                }
                if let Some(vault) = &self.vault {
                    self.tree = Tree::from_vault(vault);
                    self.files = rustidian::search::FileMatcher::from_vault(vault);
                }
                self.cache = Default::default();
                self.search_cache.invalidate();
                self.recovery_manager.restored(document, &self.ctx);
                self.status = "Snapshot restored".into();
                self.error = None;
                self.ctx.request_repaint();
            }
            Err(error) => {
                self.recovery_manager.error(error.clone());
                self.error = Some(error);
            }
        }
    }

    fn open_note(&mut self, path: &Path) {
        self.open_note_at(path, false);
    }

    fn open_note_at(&mut self, path: &Path, new_tab: bool) {
        self.initial_open_fallback = None;
        crate::phase_log::mark("open_note");
        self.record_open(path);
        if rustidian::assets::is_video(path) {
            let from = Path::new("");
            let target = rustidian::paths::markdown_destination(from, path).replace('|', "%7C");
            let result = rustidian::assets::video_uri(self.vault.as_ref(), from, &target)
                .ok_or_else(|| "This video is no longer available.".to_owned())
                .and_then(|uri| crate::media_ui::open_video(&uri));
            if let Err(error) = result {
                self.error = Some(error);
            }
        } else if !self.open_html_in_browser(path) {
            self.open_source_note_at(path, new_tab);
        }
    }

    fn open_source_note_at(&mut self, path: &Path, new_tab: bool) {
        self.initial_open_fallback = None;
        let new_tab = new_tab
            || self
                .tabs
                .get(self.active)
                .is_some_and(|tab| tab.pinned && tab.document.path != path);
        if !new_tab
            && self
                .tabs
                .get(self.active)
                .is_some_and(|t| t.document.path == path)
        {
            self.tabs[self.active].show_document();
            self.focus_editor();
            return;
        }
        let active_blank = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.document.is_blank());
        let existing_document = self
            .tabs
            .iter()
            .position(|tab| tab.document.path == path && tab.view != View::Graph);
        let existing_graph = self
            .tabs
            .iter()
            .position(|tab| tab.document.path == path && tab.view == View::Graph);
        let reuse = existing_document.or(if active_blank { None } else { existing_graph });
        if !new_tab && let Some(index) = reuse {
            self.active = index;
            self.tabs[index].show_document();
            self.focus_editor();
            return;
        }
        if !new_tab {
            let path = path.to_owned();
            if self.save_active_then(move |app| app.open_source_note_at(&path, false)) {
                return;
            }
        }
        let Some(vault) = &self.vault else {
            return;
        };
        let document = self
            .tabs
            .iter()
            .find(|tab| tab.document.path == path)
            .map(|tab| Ok(tab.document.clone()))
            .unwrap_or_else(|| vault.deferred_tab(path));
        match document {
            Ok(document) => {
                if new_tab || self.tabs.is_empty() {
                    let mut tab = Tab::new(document);
                    self.editor_preferences.apply(&mut tab);
                    self.tabs.push(tab);
                    self.active = self.tabs.len() - 1;
                } else if let Err(error) = self.tabs[self.active].open(document) {
                    self.error = Some(error.into());
                }
                self.cache = CommonMarkCache::default();
                self.find = Default::default();
                self.focus_editor();
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn navigate(&mut self, back: bool) {
        if back && self.view() == View::Graph && !self.tabs[self.active].document.is_blank() {
            self.tabs[self.active].show_document();
            self.focus_editor();
            return;
        }
        if self.save_active_then(move |app| app.navigate(back)) {
            return;
        }
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let mut history = tab.history.clone();
        let path = if back {
            history.back()
        } else {
            history.forward()
        };
        if let Some(path) = path
            && let Some(vault) = &self.vault
        {
            match vault.deferred_tab(&path) {
                Ok(document) => {
                    tab.replace(document);
                    tab.show_document();
                    tab.history = history;
                    self.cache = CommonMarkCache::default();
                    self.focus_editor();
                }
                Err(error) => self.error = Some(error),
            }
        }
    }

    fn follow_link(&mut self, target: &str) {
        let Some(from) = self
            .tabs
            .get(self.active)
            .map(|tab| tab.document.path.clone())
        else {
            return;
        };
        self.follow_link_from(&from, target);
    }

    fn follow_link_from(&mut self, from: &Path, target: &str) {
        self.page_preview.close();
        if rustidian::url_scheme::is_app_uri(target) {
            self.open_app_uri(target);
            return;
        }
        let uri = target.split_once(':').is_some_and(|(scheme, _)| {
            let mut characters = scheme.chars();
            characters
                .next()
                .is_some_and(|character| character.is_ascii_alphabetic())
                && characters.all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '+' | '-' | '.')
                })
        });
        let destination = self
            .vault
            .as_ref()
            .filter(|_| !uri || target.starts_with("file://"))
            .and_then(|vault| vault.resolve_destination(from, target));
        if uri && destination.is_none() {
            let local = target
                .strip_prefix("file://")
                .and_then(|path| path.split('#').next())
                .and_then(rustidian::paths::decode)
                .map(PathBuf::from);
            if local.as_deref().is_some_and(rustidian::assets::is_video) {
                if let Err(error) = crate::media_ui::open_video(target) {
                    self.error = Some(error);
                }
                return;
            }
            let guest = local
                .and_then(|path| path.canonicalize().ok())
                .filter(|path| path.is_file() && rustidian::vault::is_text_document(path))
                .filter(|path| {
                    self.vault
                        .as_ref()
                        .is_some_and(|vault| !path.starts_with(&vault.root))
                });
            if let Some(file) = guest {
                self.open_guest_tab(&file);
                self.jump_to_link_fragment(target);
            } else {
                self.ctx.open_url(egui::OpenUrl::new_tab(target));
            }
            return;
        }
        if let Some(file) = self
            .vault
            .as_ref()
            .and_then(|vault| vault.external_file(from, target))
            .filter(|file| rustidian::vault::is_text_document(file))
        {
            self.open_guest_tab(&file);
            self.jump_to_link_fragment(target);
            return;
        }
        if let Some(uri) = self
            .vault
            .as_ref()
            .and_then(|vault| vault.external_file_uri(from, target))
        {
            self.ctx.open_url(egui::OpenUrl::new_tab(uri));
            return;
        }
        if destination.is_none()
            && self.vault.is_some()
            && let Some(date) = self.note_aids.linked_daily_date(from, target)
        {
            // A dashboard link to a day not written yet creates it from the
            // daily template for that day, not as an empty note.
            self.open_created_note(move |config, vault, now| {
                let at = date
                    .and_time(now.time())
                    .and_local_timezone(*now.offset())
                    .single()
                    .unwrap_or(now);
                config.create_daily(vault, at)
            });
            return;
        }
        let new_tab = self.new_tab_gesture
            || self.tabs.get(self.active).is_some_and(|tab| tab.pinned)
            || self.ctx.input(|input| {
                input.modifiers.command || input.pointer.button_clicked(egui::PointerButton::Middle)
            });
        if !new_tab {
            let from = from.to_owned();
            let target = target.to_owned();
            if self.save_active_then(move |app| app.follow_link_from(&from, &target)) {
                return;
            }
        }
        if let Some(path) = destination {
            self.open_note_at(&path, new_tab);
            self.jump_to_link_fragment(target);
            return;
        }
        let result = self
            .vault
            .as_mut()
            .map(|vault| vault.open_link(from, target));
        match result {
            Some(Ok(document)) => {
                if let Some(vault) = &self.vault {
                    self.tree = Tree::from_vault(vault);
                    self.files = rustidian::search::FileMatcher::from_vault(vault);
                    self.search_cache.invalidate();
                }
                self.open_note_at(&document.path, new_tab);
                self.jump_to_link_fragment(target);
            }
            Some(Err(error)) => self.error = Some(error),
            None => {}
        }
    }

    /// Open an `obsidian://` or `rustidian://` link inside the app.
    fn open_app_uri(&mut self, uri: &str) {
        use rustidian::url_scheme::{ResolveContext, resolve_str};
        if self.vault.is_none() || self.opening_unlisted() {
            #[cfg(target_os = "macos")]
            {
                self.pending_uris.push(uri.to_owned());
                self.ctx.request_repaint();
                return;
            }
        }
        let registered = rustidian::vaults::Vaults::open().ok();
        let roots: Vec<PathBuf> = registered
            .as_ref()
            .map(|list| list.roots().to_vec())
            .unwrap_or_default();
        let default = rustidian::vaults::default_vault();
        let current = self.vault.as_ref().map(|vault| vault.root.clone());
        let context = ResolveContext {
            current_vault: current.as_deref().or(default.as_deref()),
            default_vault: default.as_deref(),
            registered: &roots,
        };
        match resolve_str(uri, &context) {
            Ok(resolved) => self.open_resolved(resolved),
            Err(error) => {
                self.error = Some(error);
                self.focus_editor();
            }
        }
    }

    fn open_resolved(&mut self, resolved: rustidian::url_scheme::Resolved) {
        match resolved {
            rustidian::url_scheme::Resolved::Vault { root } => self.request_open_input(root, None),
            rustidian::url_scheme::Resolved::Note {
                root,
                path,
                fragment,
            } => {
                // Vault notes are named relative to the vault root.
                let relative = path
                    .strip_prefix(&root)
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|_| path.clone());
                if self.vault.as_ref().is_some_and(|vault| vault.root == root) {
                    let new_tab = self.new_tab_gesture
                        || self.tabs.get(self.active).is_some_and(|tab| tab.pinned)
                        || self.ctx.input(|input| {
                            input.modifiers.command
                                || input.pointer.button_clicked(egui::PointerButton::Middle)
                        });
                    let document = OpenDocument {
                        path: relative,
                        fragment,
                    };
                    self.open_document_target(document, new_tab);
                } else {
                    let document = OpenDocument {
                        path: relative,
                        fragment,
                    };
                    self.request_open_input(root, Some(document));
                }
            }
        }
    }

    fn jump_to_link_fragment(&mut self, target: &str) {
        if let Some((_, fragment)) = target.split_once('#') {
            let fragment = fragment.split('|').next().unwrap_or(fragment);
            let decoded = rustidian::paths::decode(fragment);
            self.jump_to_anchor(decoded.as_deref().unwrap_or(fragment));
        }
    }

    fn jump_to_anchor(&mut self, fragment: &str) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if tab.document.loading().is_some() {
            self.tabs[self.active].destination = Some(Destination::Heading(fragment.to_owned()));
            return;
        }
        if let Some(character) = rustidian::structure::find_anchor(&tab.document.text, fragment) {
            if self.view() == View::Read {
                self.pending_anchor = Some(fragment.into());
            } else {
                self.editor.jump = Some(character);
            }
        } else {
            self.error = Some(format!("Cannot find heading or block: {fragment}"));
        }
    }

    fn save(&mut self, index: usize) -> bool {
        self.settle_saves();
        if self
            .tabs
            .get(index)
            .is_some_and(|tab| tab.view == View::Graph && !tab.document.dirty())
        {
            return true;
        }
        if self
            .tabs
            .get(index)
            .is_some_and(|tab| tab.document.is_image())
        {
            return true;
        }
        if self
            .tabs
            .get(index)
            .is_some_and(|tab| tab.document.is_blank())
        {
            self.create_note();
            return false;
        }
        let Some(tab) = self.tabs.get(index) else {
            return false;
        };
        if tab.document.loading().is_some() {
            return true;
        }
        if self.autosave.busy(tab.id()) {
            self.storage.requests.insert(tab.id());
            return false;
        }
        if !tab.document.dirty() && tab.document.saved_text().is_some() {
            return true;
        }
        let id = tab.id();
        self.tabs[index].autosave_failed = false;
        self.storage.requests.insert(id);
        self.autosave(index);
        false
    }

    /// Every note write uses the same ordered background writer.
    fn autosave(&mut self, index: usize) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        if self.storage.conflict_writing(tab.id())
            || self.tabs.iter().any(|other| {
                other.id() != tab.id()
                    && other.document.path == tab.document.path
                    && self.autosave.busy(other.id())
            })
        {
            return;
        }
        if tab.document.is_blank() {
            self.save(index);
            return;
        }
        let Some(vault) = &self.vault else {
            return;
        };
        match vault.prepare_save(&tab.document) {
            Ok(save) => {
                let wake = self.ctx.clone();
                self.autosave
                    .submit(tab.id(), save, move || wake.request_repaint());
                // A slow flush must be visible even when the user stops typing.
                self.ctx.request_repaint();
            }
            Err(error) => {
                self.tabs[index].autosave_failed = true;
                self.record_save_error(index, error.clone());
                self.error = Some(error);
            }
        }
    }

    /// Collect completed writes without waiting for disk work.
    fn settle_saves(&mut self) {
        let finished = self.autosave.finished();
        self.commit_saves(finished);
    }

    fn commit_saves(&mut self, finished: Vec<rustidian::autosave::Done>) {
        for done in finished {
            let Some(done) = self.finish_detached_save(done) else {
                continue;
            };
            // A tab that has since closed, moved or reloaded keeps its own saved
            // state; the file watcher re-indexes the written note.
            let Some(index) = self.tabs.iter().position(|tab| {
                tab.id() == done.tab
                    && tab.document.path == done.save.path
                    && tab.document.saved_text() == done.save.expected_saved_text()
            }) else {
                continue;
            };
            match (done.result, &mut self.vault) {
                (Ok(()), Some(vault)) => {
                    // A preview can change multiple views of a note together.
                    // Update only views that still agree on the prior bytes and
                    // either followed this draft or have no edits of their own.
                    let (left, rest) = self.tabs.split_at_mut(index);
                    let (writer, right) = rest.split_first_mut().unwrap();
                    let previous = writer.document.saved_text();
                    let peers: Vec<_> = left
                        .iter_mut()
                        .chain(right)
                        .filter(|tab| {
                            tab.document.path == writer.document.path
                                && tab.document.saved_text() == previous
                                && (!tab.document.dirty()
                                    || tab.document.text == writer.document.text
                                    || tab.document.text == done.save.text)
                        })
                        .collect();
                    vault.commit_save(&mut writer.document, done.save.text);
                    for tab in peers {
                        let mut document = writer.document.clone();
                        if tab.document.text != writer.document.text {
                            document.text = document.saved_text().unwrap().to_owned();
                        }
                        if document.dirty() {
                            tab.document = document;
                        } else {
                            tab.replace(document);
                        }
                        self.storage.errors.remove(&tab.id());
                        self.storage.conflicts.remove(&tab.id());
                    }
                    self.saved(index);
                }
                (Ok(()), None) => {}
                (Err(error), _) => {
                    self.tabs[index].autosave_failed = true;
                    self.record_save_error(index, error.clone());
                    self.error = Some(error);
                }
            }
        }
    }

    /// What follows a note's bytes reaching the disk.
    fn saved(&mut self, index: usize) {
        self.storage.generation += 1;
        let tab = &mut self.tabs[index];
        self.storage.errors.remove(&tab.id());
        self.storage.conflicts.remove(&tab.id());
        // The active document owns its save state. A persistent success
        // message here would outlive the next edit or a switch to another tab.
        if index == self.active {
            self.status.clear();
        }
        // Text typed while an autosave was writing still needs its own save.
        if !tab.document.dirty() {
            tab.edited_at = None;
        }
        tab.autosave_failed = false;
        self.error = None;
        if let Some(vault) = &self.vault {
            self.tree = Tree::from_vault(vault);
            self.files = rustidian::search::FileMatcher::from_vault(vault);
        }
        self.search_cache.invalidate();
        self.graph.invalidate();
    }

    fn dirty(&mut self) -> bool {
        self.settle_saves();
        self.tabs.iter().any(|tab| tab.document.dirty())
    }

    fn new_tab(&mut self) {
        self.initial_open_fallback = None;
        let mut tab = Tab::new(Document::blank());
        self.editor_preferences.apply(&mut tab);
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        self.editor.focus = false;
    }

    fn step_tab(&mut self, back: bool) {
        self.initial_open_fallback = None;
        if !self.tabs.is_empty() {
            let delta = if back { self.tabs.len() - 1 } else { 1 };
            self.active = (self.active + delta) % self.tabs.len();
            self.focus_editor();
        }
    }

    fn toggle_pin(&mut self, index: usize) {
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.pinned = !tab.pinned;
        }
    }

    fn ask(&mut self, dialog: Dialog) {
        if matches!(
            dialog,
            Dialog::AddProperty | Dialog::InsertTemplate | Dialog::SaveCopy
        ) && self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.document.loading().is_some())
        {
            self.error = Some("Wait for the note to open before editing it.".into());
            return;
        }
        if dialog == Dialog::Settings {
            self.saved_default_vault = rustidian::vaults::saved_default_vault();
            self.env_default_vault = rustidian::vaults::env_default_vault();
        }
        self.dialog_skip_trash = false;
        self.template_source = (dialog == Dialog::InsertTemplate)
            .then(|| {
                self.tabs
                    .get(self.active)
                    .map(|tab| (tab.id(), tab.document.text.clone()))
            })
            .flatten();
        if dialog == Dialog::InsertTemplate {
            self.template_choices = self
                .vault
                .as_ref()
                .map(|vault| {
                    self.note_aids
                        .template_paths(vault)
                        .map(rustidian::search::FileMatcher::new)
                })
                .unwrap_or_else(|| Err("Open a vault first.".into()));
            if let Err(error) = &self.template_choices {
                self.error = Some(error.clone());
            }
        }
        if matches!(dialog, Dialog::SaveCopy | Dialog::AddProperty) && self.view() == View::Graph {
            return;
        }
        if matches!(dialog, Dialog::SaveCopy | Dialog::AddProperty)
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| tab.document.is_image())
        {
            self.error = Some("Choose a Markdown note for this action.".into());
            return;
        }
        self.editor.focus = false;
        self.ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
        self.dialog_path = None;
        self.dialog_input = match dialog {
            Dialog::RenameNote | Dialog::TrashNote => self
                .tabs
                .get(self.active)
                .map(|tab| tab.document.path.display().to_string())
                .unwrap_or_default(),
            Dialog::NewFolder => self
                .tabs
                .get(self.active)
                .and_then(|tab| tab.document.path.parent())
                .unwrap_or(Path::new(""))
                .join("Untitled")
                .display()
                .to_string(),
            Dialog::SaveCopy => self
                .tabs
                .get(self.active)
                .map(|tab| format!("{} copy.md", tab.document.title()))
                .unwrap_or_default(),
            Dialog::OpenVault => self
                .vault
                .as_ref()
                .map(|vault| vault.root.display().to_string())
                .unwrap_or_default(),
            _ => String::new(),
        };
        self.dialog_selected = 0;
        self.dialog_instance = self.dialog_instance.wrapping_add(1);
        self.dialog = Some(dialog);
        self.dialog_focus = true;
        self.dialog_stem_selected = false;
    }

    fn dialog_shortcut(&mut self, ctx: &egui::Context, key: Key, dialog: Dialog) {
        let requested = ctx.input_mut(|input| {
            let trigger = input.events.iter().position(|event| matches!(event,
                egui::Event::Key { key: pressed_key, pressed: true, modifiers, .. }
                    if *pressed_key == key && modifiers.matches_logically(egui::Modifiers::COMMAND)
            ));
            if let Some(trigger) = trigger {
                // Escape before the opening shortcut dismisses the previous
                // dialog. An Escape after it still closes the new dialog.
                let mut index = 0;
                input.events.retain(|event| {
                    let earlier = index < trigger;
                    index += 1;
                    !(earlier
                        && matches!(event,
                            egui::Event::Key { key: Key::Escape, pressed: true, modifiers, .. }
                                if modifiers.matches_logically(egui::Modifiers::NONE)
                        ))
                });
            }
            input.consume_key(egui::Modifiers::COMMAND, key)
        });
        if requested {
            self.ask(dialog);
        }
    }

    fn ask_file(&mut self, dialog: Dialog, path: PathBuf) {
        self.ask(dialog);
        self.dialog_input = path.display().to_string();
        self.dialog_path = Some(path);
        if dialog == Dialog::TrashNote && !self.confirm_trash && self.submit_dialog(dialog) {
            self.dialog = None;
            self.focus_editor();
        }
    }

    fn request_close_tab(&mut self, index: usize) {
        if self.tabs[index].pinned {
            self.toggle_pin(index);
            return;
        }
        let id = self.tabs[index].id();
        let pending = close_tab_pending(&self.tabs[index], self.autosave.busy(id));
        if self.defer_saves(vec![id], true, pending, false, move |app| {
            if let Some(index) = app.tabs.iter().position(|tab| tab.id() == id) {
                app.close_tab(index);
            }
        }) {
            return;
        }
        self.close_tab(index);
    }

    fn close_tab(&mut self, index: usize) {
        self.initial_open_fallback = None;
        if let Some(closed) = self.tabs.remove(index).into_closed() {
            self.closed_tabs.push(closed);
        }
        self.active = close_tab_active(self.active, index, self.tabs.len());
        self.focus_editor();
    }

    fn request_close_other_tabs(&mut self) {
        let Some(keep) = self.tabs.get(self.active).map(Tab::id) else {
            return;
        };
        self.request_close_other_tabs_for(keep);
    }

    fn request_close_other_tabs_for(&mut self, keep: u64) {
        let indices = rustidian::tab::other_tab_indices(&self.tabs, keep);
        self.request_close_group(indices, keep);
    }

    fn request_close_tabs_to_right(&mut self, keep: u64) {
        let indices = rustidian::tab::right_tab_indices(&self.tabs, keep);
        self.request_close_group(indices, keep);
    }

    fn request_close_group(&mut self, indices: Vec<usize>, keep: u64) {
        // A tab opened during the write was never part of this request, even
        // if a failed save later needs a retry or an explicit discard.
        let ids: Vec<_> = indices.iter().map(|&index| self.tabs[index].id()).collect();
        let pending = Pending::CloseGroup {
            keep,
            ids: ids.clone(),
        };
        if !self.defer_saves(ids.clone(), true, Some(pending), false, move |app| {
            app.close_tab_group(&ids, keep);
        }) {
            self.close_group_indices(indices, keep);
        }
    }

    fn close_tab_group(&mut self, ids: &[u64], keep: u64) {
        let mut indices = rustidian::tab::other_tab_indices(&self.tabs, keep);
        indices.retain(|&index| ids.contains(&self.tabs[index].id()));
        self.close_group_indices(indices, keep);
    }

    fn close_group_indices(&mut self, indices: Vec<usize>, keep: u64) {
        // Close in visual order so Undo restores the rightmost first.
        for (removed, index) in indices.into_iter().enumerate() {
            self.close_tab(index - removed);
        }
        if let Some(index) = self.tabs.iter().position(|tab| tab.id() == keep) {
            self.active = index;
        }
        self.focus_editor();
    }

    fn undo_close_tab(&mut self) {
        let Some(closed) = self.closed_tabs.pop() else {
            return;
        };
        self.page_preview.close();
        let existing = self
            .tabs
            .iter()
            .find(|tab| tab.document.path == closed.path());
        let from_existing = existing.is_some();
        let document = existing
            .map(|tab| Ok(tab.document.clone()))
            .unwrap_or_else(|| {
                if closed.path().as_os_str().is_empty() {
                    return Ok(Document::blank());
                }
                self.vault
                    .as_ref()
                    .ok_or_else(|| "Open a vault before reopening a tab.".to_owned())
                    .and_then(|vault| vault.open_tab(closed.path()))
            });
        match document {
            Ok(document) => {
                if !from_existing
                    && !closed.matches_saved_text(&document)
                    && let Some(vault) = &self.vault
                {
                    crate::editor_ui::clear_document_history(&self.ctx, &vault.root, closed.path());
                }
                let tab = closed.restore(document);
                if self.tabs.len() == 1
                    && self.tabs[0].document.is_blank()
                    && self.tabs[0].view != View::Graph
                {
                    self.tabs.clear();
                }
                self.tabs.push(tab);
                self.active = self.tabs.len() - 1;
                self.find = Default::default();
                self.error = None;
                self.focus_editor();
            }
            Err(error) => {
                if self
                    .tabs
                    .get(self.active)
                    .is_none_or(|tab| !tab.document.is_blank())
                {
                    self.new_tab();
                }
                self.error = Some(error);
            }
        }
    }

    fn set_document_font_size(&mut self, size: u8) {
        let before = self.document_font_size;
        self.document_font_size = size.clamp(10, 30);
        if self.document_font_size != before {
            if let Err(error) = self.write_session() {
                self.document_font_size = before;
                self.error = Some(format!("Settings weren’t saved: {error}"));
            } else {
                self.settings_saved();
            }
            self.ctx.request_repaint();
        }
        self.focus_editor();
    }

    fn settings_saved(&mut self) {
        self.status = "Settings saved".into();
        if self
            .error
            .as_deref()
            .is_some_and(|error| error.starts_with("Settings weren’t saved:"))
        {
            self.error = None;
        }
    }

    fn run_pending(&mut self, pending: Pending, ctx: &egui::Context) {
        if self.autosave.any_busy() {
            let ctx = ctx.clone();
            self.defer_saves(self.tab_ids(), false, None, false, move |app| {
                app.run_pending(pending, &ctx)
            });
            return;
        }
        match pending {
            Pending::CloseTab(id) => {
                if let Some(index) = self.tabs.iter().position(|tab| tab.id() == id) {
                    self.close_tab(index);
                }
            }
            Pending::CloseGroup { keep, ids } => self.close_tab_group(&ids, keep),
            Pending::Quit | Pending::ConfirmQuit => self.quit(ctx, "unsaved-changes dialog"),
            Pending::ChangeVault => self.ask(Dialog::OpenVault),
            Pending::OpenVault(request) => self.load_vault(request),
            Pending::LoadWorkspace(name) => self.load_workspace(&name),
            Pending::RestoreSnapshot(request) => self.restore_snapshot(*request),
        }
    }

    /// Close now, unsaved edits included: the user chose that in the
    /// unsaved-changes dialog, or a signal asked.
    fn quit(&mut self, ctx: &egui::Context, source: &'static str) {
        let wake = ctx.clone();
        if self.defer_saves(self.tab_ids(), false, None, false, move |app| {
            app.quit(&wake, source)
        }) {
            return;
        }
        self.persist_session();
        self.allow_close = true;
        crate::window::close(ctx, source);
    }

    /// A close request from any source: the quit dialog, the title bar, the
    /// window manager or a signal. Unsaved edits first ask; a close that goes
    /// ahead prints `close: <source>`.
    fn on_close_request(&mut self, ctx: &egui::Context) {
        let source = crate::window::take_close_source(ctx);
        self.open_picker.cancel();
        if self.autosave.any_busy() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            let wake = ctx.clone();
            self.defer_saves(self.tab_ids(), false, None, false, move |app| {
                if app.dirty() {
                    app.pending = Some(Pending::Quit);
                } else {
                    app.quit(&wake, source);
                }
            });
            return;
        }
        let dirty = self.dirty();
        if !dirty {
            self.persist_session();
        }
        if dirty && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.pending = Some(Pending::Quit);
        } else {
            eprintln!("close: {source}");
        }
    }

    fn read_aloud(&self, ctx: &egui::Context, selection: bool) {
        let Some(tab) = self.tabs.get(self.active).filter(|tab| {
            !tab.document.is_blank() && !tab.document.is_image() && tab.view != View::Graph
        }) else {
            return;
        };
        let full = &tab.document.text;
        let selected = if selection {
            crate::read_aloud_service::selection(ctx).or_else(|| {
                (tab.view != View::Read)
                    .then(|| self.editor.selected_text(tab))
                    .flatten()
            })
        } else {
            None
        };
        let text = selected
            .map(|text| rustidian::speech_text::snap(full, &text))
            .unwrap_or_else(|| full.clone());
        crate::read_aloud_service::speak(ctx, rustidian::speech_text::chunks(&text));
    }

    fn section(&mut self, forward: bool) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if tab.document.is_image() || tab.view == View::Graph {
            return;
        }
        if tab.view == View::Read {
            preview::step_heading(&self.ctx, tab, forward);
            return;
        }
        let at = self
            .editor
            .dictation_selection(tab)
            .map_or(0, |r| r.primary.index.0);
        let mut headings = rustidian::structure::outline(&tab.document.text)
            .into_iter()
            .map(|h| h.character);
        let target = if forward {
            headings.find(|&i| i > at)
        } else {
            headings.rfind(|&i| i < at)
        };
        if let Some(target) = target {
            self.editor.jump = Some(target);
            self.focus_editor();
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if hotkeys::capture(
            ctx,
            self.dialog == Some(Dialog::Settings)
                && self.settings_page == settings_ui::Page::Hotkeys,
            &self.voice.toggle_floating_button_shortcut,
        ) {
            return;
        }
        if self.pending.is_some() {
            return;
        }
        if self.opening_unlisted()
            || self.open_picker.active()
            || self.vault_manager.open
            || self.workspace_manager.open
            || self.recovery_manager.active()
            || self.file_move.active()
        {
            return;
        }
        if self.dialog.is_none() {
            if !ctx.memory(|m| m.has_focus(crate::plugins::agent_focus_id())) {
                hotkeys::translate(ctx);
                if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::F6)) {
                    let list = crate::file_tree::note_list_id();
                    if ctx.memory(|m| m.has_focus(list)) {
                        ctx.memory_mut(|m| m.surrender_focus(list));
                        self.focus_editor();
                    } else {
                        self.show_left = true;
                        self.searching = false;
                        self.show_bookmarks = false;
                        self.editor.focus = false;
                        ctx.memory_mut(|m| m.request_focus(list));
                        ctx.request_repaint();
                    }
                }
                let section = ctx.input_mut(|input| {
                    let index = input.events.iter().position(|event| match event {
                        egui::Event::Key {
                            key: Key::ArrowUp | Key::ArrowDown,
                            modifiers,
                            pressed: true,
                            ..
                        } => {
                            modifiers.matches_exact(egui::Modifiers::COMMAND | egui::Modifiers::ALT)
                        }
                        egui::Event::Key {
                            key: Key::PageUp | Key::PageDown,
                            modifiers,
                            pressed: true,
                            ..
                        } => modifiers.matches_exact(egui::Modifiers::ALT),
                        _ => false,
                    })?;
                    Some(matches!(
                        input.events.remove(index),
                        egui::Event::Key {
                            key: Key::ArrowDown | Key::PageDown,
                            ..
                        }
                    ))
                });
                if let Some(forward) = section {
                    self.section(forward);
                }
            }
            crate::read_aloud_service::space_shortcut(ctx);
            self.deletion_shortcut(ctx);
            if self.plugins.is_loaded("read-aloud")
                && ctx.input_mut(|input| {
                    input.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::R)
                })
            {
                self.read_aloud(ctx, true);
            }
            if self.plugins.is_loaded("read-aloud")
                && consume_configured_shortcut(ctx, &self.voice.toggle_floating_button_shortcut)
            {
                self.toggle_floating_button(ctx);
            }
            if ctx.input_mut(|input| {
                input.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::A)
            }) {
                let agent_tab = self.plugins.panel_tab("agent").unwrap_or(u8::MAX);
                let agent_fullscreen = self.agent_fullscreen();
                if self.show_right
                    && self.right_tab == agent_tab
                    && ctx.memory(|memory| memory.has_focus(crate::plugins::agent_focus_id()))
                {
                    if agent_fullscreen {
                        self.plugins.focus_panel("agent");
                    } else {
                        self.show_right = false;
                        self.focus_editor();
                    }
                } else {
                    self.open_agent();
                }
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Comma)) {
                self.ask(Dialog::Settings);
            }
            if ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::ALT, Key::H)
            }) {
                self.open_home();
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Semicolon)) {
                self.ask(Dialog::AddProperty);
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::F2))
                && self.view() != View::Graph
                && let Some(path) = self
                    .tabs
                    .get(self.active)
                    .map(|tab| tab.document.path.clone())
            {
                self.ask_file(Dialog::RenameNote, path);
            }

            let mouse_back = ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra1));
            let browser_back =
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::BrowserBack));
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::ArrowLeft))
                || mouse_back
                || browser_back
            {
                self.navigate(true);
            }
            let mouse_forward =
                ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Extra2));
            let browser_forward =
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::BrowserForward));
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::ArrowRight))
                || mouse_forward
                || browser_forward
            {
                self.navigate(false);
            }
            if ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, Key::F)
            }) {
                self.show_left = true;
                self.searching = true;
                self.show_bookmarks = false;
                self.search_focus = true;
                self.editor.focus = false;
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F))
                && self
                    .tabs
                    .get(self.active)
                    .is_some_and(|tab| !tab.document.is_image() && tab.view != View::Graph)
            {
                self.find.open = true;
                self.find.focus = true;
                self.editor.focus = false;
            }
            if ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, Key::Tab)
            }) && !self.tabs.is_empty()
            {
                self.step_tab(true);
            } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, Key::Tab))
                && !self.tabs.is_empty()
            {
                self.step_tab(false);
            }
        }
        if let Some(question) = crate::window::quit_question(ctx, || self.dirty()) {
            self.pending = Some(match question {
                crate::window::QuitQuestion::Quit => Pending::ConfirmQuit,
                crate::window::QuitQuestion::UnsavedChanges => Pending::Quit,
            });
        }
        if ctx
            .input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::T))
        {
            self.undo_close_tab();
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::T)) {
            self.new_tab();
        }
        if self.dialog.is_none()
            && ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::O)
            })
        {
            self.start_open_picker(rustidian::native_picker::Kind::File);
            return;
        }
        if self.dialog.is_none()
            && ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::ALT, Key::O)
            })
        {
            self.start_open_picker(rustidian::native_picker::Kind::Folder);
            return;
        }
        self.dialog_shortcut(ctx, Key::O, Dialog::QuickOpen);
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::N)) {
            self.create_note();
        }
        self.dialog_shortcut(ctx, Key::P, Dialog::Commands);
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::E)) {
            self.toggle_reading();
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::W))
            && !self.tabs.is_empty()
        {
            self.request_close_tab(self.active);
        }
    }

    fn ribbon(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("ribbon")
            .exact_size(theme::space::CONTROL + 2.0 * theme::space::S)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(theme::space::margin(theme::space::S, theme::space::XS)),
            )
            .show(ui, |ui| {
                let mut items = theme::preferences::SHORTCUTS.to_vec();
                items.extend(theme::preferences::EXTRA_SHORTCUTS);
                if !self.plugins.is_loaded("agent") {
                    items.retain(|(key, _)| *key != "agent");
                }
                if !self.plugins.is_loaded("drawing") {
                    items.retain(|(key, _)| *key != "drawing");
                }
                let strip = Strip::new(ui.ctx(), "ribbon", items);
                strip.restore_if_empty(self, ui);
                egui::ScrollArea::vertical()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        for &id in &strip.visible {
                            let (icon, tip, selected) = match id {
                                "files" => (
                                    Icon::Files,
                                    "Files",
                                    self.show_left && !self.searching && !self.show_bookmarks,
                                ),
                                "search" => {
                                    (Icon::Search, "Search", self.show_left && self.searching)
                                }
                                "bookmarks" => (
                                    Icon::Bookmark,
                                    "Bookmarks",
                                    self.show_left && self.show_bookmarks,
                                ),
                                "new-folder" => (Icon::NewFolder, "New folder", false),
                                "outline" => (
                                    Icon::Outline,
                                    "Outline",
                                    self.show_right && self.right_tab == 0,
                                ),
                                "backlinks" => (
                                    Icon::Back,
                                    "Backlinks",
                                    self.show_right && self.right_tab == 1,
                                ),
                                "outgoing" => (
                                    Icon::OpenLink,
                                    "Outgoing links",
                                    self.show_right && self.right_tab == 2,
                                ),
                                "agent" => (
                                    Icon::Agent,
                                    "Agent",
                                    self.show_right
                                        && self.plugins.panel_tab("agent") == Some(self.right_tab),
                                ),
                                "settings" => (
                                    Icon::Settings,
                                    "Settings",
                                    self.dialog == Some(Dialog::Settings),
                                ),
                                "sidebar" => (Icon::SidebarLeft, "Toggle left sidebar", false),
                                "new-note" => (Icon::NewNote, "New note", false),
                                "graph" => {
                                    (Icon::Graph, "Open graph view", self.view() == View::Graph)
                                }
                                "daily-note" => (Icon::DailyNote, "Open today's daily note", false),
                                "home-note" => (Icon::Home, "Open home note", false),
                                "history" => (
                                    Icon::Recovery,
                                    "Open local history",
                                    self.recovery_manager.active(),
                                ),
                                "templates" => (
                                    Icon::Templates,
                                    "Insert template",
                                    self.dialog == Some(Dialog::InsertTemplate),
                                ),
                                "drawing" => (Icon::Edit, "New Excalidraw drawing", false),
                                "commands" => (
                                    Icon::Commands,
                                    "Command palette",
                                    self.dialog == Some(Dialog::Commands),
                                ),
                                _ => continue,
                            };
                            let tip = match id {
                                "agent" => format!("Agent · {}", hotkeys::display("Ctrl+Shift+A")),
                                "new-note" => {
                                    format!("New note · {}", hotkeys::display("Ctrl+N"))
                                }
                                "home-note" => format!(
                                    "Open home note · {}",
                                    hotkeys::display(rustidian::commands::OPEN_HOME_SHORTCUT)
                                ),
                                "commands" => format!(
                                    "Command palette · {}",
                                    hotkeys::display(hotkeys::PALETTE_SHORTCUT)
                                ),
                                _ => tip.to_owned(),
                            };
                            if id == "commands" && strip.visible.last() == Some(&id) {
                                ui.add_space(
                                    (ui.available_height() - theme::space::CONTROL).max(0.0),
                                );
                            }
                            let button = theme::icon_toggle(ui, icon, &tip, selected);
                            crate::ui_probe::record(ui.ctx(), format!("ribbon-{id}"), button.rect);
                            strip.attach(self, ui, &button, id);
                            if button.clicked() {
                                match id {
                                    "sidebar" => self.show_left = !self.show_left,
                                    "new-note" => self.create_note(),
                                    "graph" if self.vault.is_some() => self.open_global_graph(),
                                    "daily-note" => self.open_daily(),
                                    "home-note" => self.open_home(),
                                    "history" => self.open_recovery(true),
                                    "templates" if self.editable_note() => {
                                        self.ask(Dialog::InsertTemplate)
                                    }
                                    "templates" => {
                                        self.error =
                                            Some("Open a note to insert a template.".into())
                                    }
                                    "drawing" => self.create_drawing(),
                                    "files" | "search" | "bookmarks" => {
                                        self.show_left = true;
                                        self.select_explorer(id);
                                    }
                                    "new-folder" => self.ask(Dialog::NewFolder),
                                    "outline" | "backlinks" | "outgoing" => {
                                        self.show_right = true;
                                        self.right_tab = match id {
                                            "outline" => 0,
                                            "backlinks" => 1,
                                            _ => 2,
                                        };
                                    }
                                    "agent" => self.open_agent(),
                                    "settings" => self.ask(Dialog::Settings),
                                    "commands" => self.ask(Dialog::Commands),
                                    _ => {}
                                }
                            }
                        }
                    });
            });
    }

    fn select_explorer(&mut self, id: &str) {
        self.searching = id == "search";
        self.show_bookmarks = id == "bookmarks";
        self.search_focus = self.searching;
    }

    fn change_vault(&mut self) {
        if self.dirty() {
            self.pending = Some(Pending::ChangeVault);
        } else {
            self.ask(Dialog::OpenVault);
        }
    }

    fn request_vault(&mut self, root: PathBuf) {
        self.request_open_input(root, None);
    }

    fn open_requested_document(&mut self, document: OpenDocument) {
        self.open_document_target(document, true);
    }

    fn open_document_target(&mut self, document: OpenDocument, new_tab: bool) {
        // A deferred save can leave the old tab active until a later frame.
        // Keep its unsaved text and apply the heading only to the destination.
        let preserve_edit = document.fragment.is_some()
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| tab.document.path != document.path && tab.document.dirty());
        self.open_note_at(&document.path, new_tab || preserve_edit);
        if let Some(fragment) = document.fragment
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| tab.document.path == document.path)
        {
            self.jump_to_anchor(&fragment);
        }
    }

    fn request_open_input(&mut self, root: PathBuf, document: Option<OpenDocument>) {
        let explicit = document.is_none();
        if self.vault.as_ref().is_some_and(|vault| vault.root == root) {
            self.vault_manager.close();
            if self
                .vault
                .as_ref()
                .is_some_and(|vault| !vault.content_indexed())
                && self.loading.is_none()
                && self.loading_root.is_none()
            {
                // A failed content index left a usable path-only vault: retry
                // its index in place, keeping the open tabs and their history.
                self.listed = Some(ListedVault::capture(root.clone(), &self.vault_mode));
                self.resume_listed_index();
            }
            if let Some(document) = document {
                // Keep the current editor, Undo and pin intact, including unsaved buffers.
                self.open_requested_document(document);
            } else {
                // An explicit reopen brings a removed pinned vault back to the list.
                if let Err(error) = self.vault_manager.reopen(&root) {
                    self.error = Some(error);
                }
                self.focus_editor();
            }
        } else if self.dirty() {
            self.vault_manager.close();
            self.pending = Some(Pending::OpenVault(VaultRequest {
                root,
                document,
                explicit,
            }));
        } else {
            self.load_vault(VaultRequest {
                root,
                document,
                explicit,
            });
        }
    }

    fn start_open_picker(&mut self, kind: rustidian::native_picker::Kind) {
        let title = match kind {
            rustidian::native_picker::Kind::File => "Open file",
            rustidian::native_picker::Kind::Folder => "Open folder",
        };
        match self.open_picker.start(
            kind,
            self.vault.as_ref().map(|vault| vault.root.as_path()),
            title,
        ) {
            Ok(()) => {
                self.dialog = None;
                self.page_preview.close();
                self.editor.focus = false;
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// The vault root and file a launch or the picker names.
    fn resolve_system_selection(
        &self,
        kind: rustidian::native_picker::Kind,
        path: &Path,
    ) -> Result<(PathBuf, Option<PathBuf>), String> {
        use rustidian::{native_picker::Kind, vaults};
        match kind {
            Kind::Folder => vaults::folder(path).map(|root| (root, None)),
            Kind::File => (|| {
                let absolute = path
                    .canonicalize()
                    .map_err(|error| format!("Cannot open {}: {error}", path.display()))?;
                let current = self.vault.as_ref().map(|vault| vault.root.as_path());
                let target =
                    if let Some(current) = current.filter(|root| absolute.starts_with(root)) {
                        // Within the active vault, keep its links and workspace context.
                        vaults::resolve_input(&absolute, Some(current), &[])?
                    } else {
                        let registered = vaults::Vaults::open().ok();
                        let default = rustidian::vaults::default_vault();
                        let roots = registered.as_ref().map_or(&[][..], |list| list.roots());
                        vaults::resolve_input(&absolute, default.as_deref(), roots)?
                    };
                if target.1.is_none() {
                    return Err("Choose an existing Markdown, text or source-code file.".into());
                }
                Ok(target)
            })(),
        }
    }

    /// Remember which note a reading started in; after a click on the player, bring that
    /// note's tab forward so its editor can scroll to the sentence being heard.
    fn follow_reading(&mut self, ctx: &egui::Context) {
        let status = crate::read_aloud_service::status();
        if !status.active {
            crate::read_aloud_service::take_jump();
            return;
        }
        let id = egui::Id::unique("read-aloud-from");
        let path = match ctx.data(|data| data.get_temp::<(u64, PathBuf)>(id)) {
            Some((origin, path)) if origin == status.origin => path,
            _ => {
                let Some(tab) = self.tabs.get(self.active) else {
                    return;
                };
                let path = tab.document.path.clone();
                ctx.data_mut(|data| data.insert_temp(id, (status.origin, path.clone())));
                path
            }
        };
        if crate::read_aloud_service::jump_pending()
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| tab.document.path != path)
            && let Some(index) = self.tabs.iter().position(|tab| tab.document.path == path)
        {
            self.active = index;
            self.tabs[index].show_document();
            ctx.request_repaint();
        }
    }

    /// Count an open of `path` (vault-relative or absolute) for Ctrl+O's ranking.
    fn record_open(&mut self, path: &Path) {
        let absolute = match &self.vault {
            Some(vault) if path.is_relative() => vault.root.join(path),
            _ => path.to_owned(),
        };
        self.open_history
            .record(&absolute, rustidian::frecency::now());
        self.open_history_version += 1;
        if let Some(base) = rustidian::voice_account::state_base() {
            let _ = self
                .open_history
                .save(&rustidian::frecency::History::file(&base));
        }
    }

    /// The absolute path Ctrl+O's history knows a result by.
    fn history_path(&self, path: &Path) -> PathBuf {
        match &self.vault {
            Some(vault) if path.is_relative() => vault.root.join(path),
            _ => path.to_owned(),
        }
    }

    /// Open a folder Ctrl+O found: one in this vault is shown in the file explorer,
    /// any other opens as the vault.
    fn open_quick_folder(&mut self, folder: &Path) {
        let inside = match &self.vault {
            Some(_) if folder.is_relative() => Some(folder.to_owned()),
            Some(vault) => folder.strip_prefix(&vault.root).ok().map(Path::to_owned),
            None => None,
        };
        self.record_open(folder);
        match inside {
            Some(relative) => {
                self.show_left = true;
                self.searching = false;
                self.show_bookmarks = false;
                // Opens the folder and its parents, then scrolls to it.
                self.reveal_folder = Some(relative);
            }
            None => self
                .open_system_selection(rustidian::native_picker::Kind::Folder, folder.to_owned()),
        }
    }

    /// Ctrl+O's results, ranked again only when the query or a file list changes: the dialog
    /// repaints for every blink and pointer move, and ranking the ~200,000 files elsewhere
    /// on each of those frames kept a core busy.
    fn quick_open_matches(&mut self, ctx: &egui::Context) -> Arc<Vec<PathBuf>> {
        let key = (
            self.dialog_input.trim().to_owned(),
            (self.files.generation(), self.open_history_version),
            self.elsewhere
                .as_ref()
                .map(|(root, index)| (root.clone(), index.ready())),
        );
        let id = egui::Id::unique("quick-open-results");
        type Ranked = (
            (String, (u64, u64), Option<(PathBuf, bool)>),
            Arc<Vec<PathBuf>>,
        );
        if let Some((cached, results)) = ctx.data(|data| data.get_temp::<Ranked>(id))
            && cached == key
        {
            return results;
        }
        let results = Arc::new(self.rank_quick_open(ctx));
        // Starting the background list changes the key; keep the results under the new one.
        let key = (
            key.0,
            key.1,
            self.elsewhere
                .as_ref()
                .map(|(root, index)| (root.clone(), index.ready())),
        );
        ctx.data_mut(|data| data.insert_temp::<Ranked>(id, (key, results.clone())));
        results
    }

    /// Exact names first, files and folders, the least nested first (from the vault,
    /// then from elsewhere on this computer); then close matches, of which the up to five
    /// opened most come first. An empty query lists the ten opened most, then the vault.
    fn rank_quick_open(&mut self, ctx: &egui::Context) -> Vec<PathBuf> {
        let query = self.dialog_input.trim().to_owned();
        let vault_matches = self.files.rank(&query, 100);
        let Some(vault) = &self.vault else {
            return vault_matches;
        };
        if self
            .elsewhere
            .as_ref()
            .is_none_or(|(root, _)| *root != vault.root)
            && let Some(home) = rustidian::elsewhere::root()
        {
            let wake = ctx.clone();
            self.elsewhere = Some((
                vault.root.clone(),
                rustidian::elsewhere::Index::start(home, vault.root.clone(), move || {
                    wake.request_repaint()
                }),
            ));
        }
        let now = rustidian::frecency::now();
        if query.is_empty() {
            let root = vault.root.clone();
            let mut seen = std::collections::HashSet::new();
            return self
                .open_history
                .top(now, 10)
                .into_iter()
                .filter(|path| path.exists())
                .map(|path| match path.strip_prefix(&root) {
                    Ok(relative) => relative.to_owned(),
                    Err(_) => path,
                })
                .chain(vault_matches)
                .filter(|path| seen.insert(path.clone()))
                .take(100)
                .collect();
        }
        let folders = rustidian::search::FileMatcher::new(
            vault
                .folders
                .iter()
                .filter(|folder| !folder.as_os_str().is_empty())
                .cloned(),
        )
        .rank(&query, 20);
        let other = match &self.elsewhere {
            Some((_, index)) => index.rank(&query, 50).unwrap_or_default(),
            None => Vec::new(),
        };
        let lower = query.to_lowercase();
        let exact = |path: &PathBuf| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().to_lowercase() == lower)
                || rustidian::vault::is_markdown(path)
                    && path
                        .file_stem()
                        .is_some_and(|name| name.to_string_lossy().to_lowercase() == lower)
        };
        let (vault_exact, vault_rest): (Vec<_>, Vec<_>) =
            vault_matches.into_iter().partition(exact);
        let (folder_exact, folder_rest): (Vec<_>, Vec<_>) = folders.into_iter().partition(exact);
        let (other_exact, other_rest): (Vec<_>, Vec<_>) = other.into_iter().partition(exact);
        let mut folder_exact = folder_exact;
        folder_exact.sort_by_key(|path| path.components().count());
        let loose = rustidian::frecency::lift(
            vault_rest
                .into_iter()
                .chain(folder_rest)
                .chain(other_rest)
                .collect(),
            5,
            |path| self.open_history.score(&self.history_path(path), now),
        );
        vault_exact
            .into_iter()
            .chain(folder_exact)
            .chain(other_exact)
            .chain(loose)
            .collect()
    }

    /// Open a file of another vault as a tab of this window, where it lies. The
    /// notes already open stay open.
    fn open_guest_tab(&mut self, file: &Path) {
        if self.open_html_in_browser(file) {
            return;
        }
        let Ok(absolute) = file.canonicalize() else {
            self.error = Some(format!("Cannot open {}", file.display()));
            return;
        };
        self.record_open(&absolute);
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.document.path == absolute)
        {
            if self.new_tab_gesture {
                self.open_source_note_at(&absolute, true);
                return;
            }
            self.active = index;
            self.tabs[index].show_document();
            self.focus_editor();
            return;
        }
        let Some(vault) = &mut self.vault else {
            return;
        };
        match vault.deferred_guest(&absolute) {
            Ok(document) => {
                let mut tab = Tab::new(document);
                self.editor_preferences.apply(&mut tab);
                self.tabs.push(tab);
                self.active = self.tabs.len() - 1;
                self.cache = CommonMarkCache::default();
                self.find = Default::default();
                self.focus_editor();
            }
            Err(error) => {
                self.error = Some(error);
                self.focus_editor();
            }
        }
    }

    fn open_system_selection(&mut self, kind: rustidian::native_picker::Kind, path: PathBuf) {
        self.open_system_target(kind, path, None);
    }

    fn open_system_target(
        &mut self,
        kind: rustidian::native_picker::Kind,
        path: PathBuf,
        fragment: Option<String>,
    ) {
        if kind == rustidian::native_picker::Kind::File && self.open_html_in_browser(&path) {
            return;
        }
        match self.resolve_system_selection(kind, &path) {
            Ok((root, document)) => {
                let target = document.map(|path| OpenDocument { path, fragment });
                self.request_open_input(root, target);
            }
            Err(error) => {
                self.error = Some(error);
                self.focus_editor();
            }
        }
    }

    fn manage_vaults(&mut self) {
        self.vault_manager
            .show_chooser(self.vault.as_ref().map(|vault| vault.root.as_path()));
    }

    fn save_bookmarks(&mut self, before: rustidian::bookmarks::Bookmarks) -> bool {
        self.ctx.request_repaint();
        if let Err(error) = self.write_session() {
            self.bookmarks = before;
            self.status = "Ready".into();
            self.error = Some(format!("Bookmark changes weren't saved. {error}"));
            return false;
        }
        self.status = "Bookmarks saved".into();
        if !self.dirty() {
            self.error = None;
        }
        true
    }

    fn add_bookmark(&mut self, path: &Path) {
        let Some(vault) = &self.vault else {
            return;
        };
        let before = self.bookmarks.clone();
        match self.bookmarks.add(vault, path) {
            Ok(true) => {
                self.save_bookmarks(before);
            }
            Ok(false) => self.status = "This file is already bookmarked".into(),
            Err(error) => self.error = Some(error),
        }
        self.ctx.request_repaint();
    }

    fn open_sidebar_note(&mut self, path: &Path, new_tab: bool) {
        self.open_note_at(path, new_tab);
        self.editor.focus = false;
        self.ctx.memory_mut(|memory| {
            let id = crate::file_tree::note_list_id();
            if !memory.has_focus(id) {
                memory.request_focus(id);
            }
        });
        self.ctx.request_repaint();
    }

    fn bookmark_list(
        &mut self,
        ui: &mut egui::Ui,
        visible_files: &mut Option<Vec<PathBuf>>,
    ) -> Option<PathBuf> {
        ui.add_space(theme::space::M);
        ui.label(RichText::new("Bookmarks").size(12.0).strong().weak());
        ui.add_space(theme::space::S);
        let can_add = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| !tab.document.is_blank());
        let add = ui.add_enabled(
            can_add,
            egui::Button::new(RichText::new("Bookmark current file").size(13.0))
                .frame_when_inactive(false),
        );
        crate::ui_probe::record(ui.ctx(), "bookmark-add-current", add.rect);
        if add.clicked()
            && let Some(path) = self
                .tabs
                .get(self.active)
                .map(|tab| tab.document.path.clone())
        {
            self.add_bookmark(&path);
        }
        ui.add_space(theme::space::S);
        if self.bookmarks.items.is_empty() {
            ui.label(RichText::new("No bookmarks yet").small().weak());
        }
        let mut open = None;
        let mut action = None;
        theme::sidebar_scroll()
            .id_salt("bookmarks")
            .max_height((ui.available_height() - 64.0).max(0.0))
            .show(ui, |ui| {
                for (index, item) in self.bookmarks.items.iter().enumerate() {
                    let active = self
                        .tabs
                        .get(self.active)
                        .is_some_and(|tab| tab.document.path == item.path);
                    let exists = self.vault.as_ref().is_some_and(|vault| {
                        vault.notes.iter().any(|note| note.path == item.path)
                            || vault.attachments.contains(&item.path)
                    });
                    if exists && let Some(paths) = visible_files.as_mut() {
                        paths.push(item.path.clone());
                    }
                    let label = if exists {
                        item.label()
                    } else {
                        format!("{} (missing)", item.label())
                    };
                    let response = crate::file_tree::file_row(ui, &item.path, &label, active)
                        .on_hover_text(item.path.display().to_string());
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("bookmark:{}", item.path.display()),
                        response.rect,
                    );
                    crate::file_tree::reveal_note_row(ui, &item.path, response.rect);
                    response.context_menu(|ui| {
                        theme::menu_style(ui);
                        for (name, label, enabled) in [
                            ("title", "Edit title…", true),
                            ("up", "Move up", index > 0),
                            ("down", "Move down", index + 1 < self.bookmarks.items.len()),
                            ("remove", "Remove bookmark", true),
                        ] {
                            let response = ui.add_enabled(enabled, egui::Button::new(label));
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("bookmark-{name}"),
                                response.rect,
                            );
                            if response.clicked() {
                                action = Some((item.path.clone(), name));
                                ui.close();
                            }
                        }
                    });
                    if response.clicked() {
                        open = Some(item.path.clone());
                    }
                }
            });
        if let Some((path, action)) = action {
            if action == "title" {
                let title = self
                    .bookmarks
                    .items
                    .iter()
                    .find(|item| item.path == path)
                    .and_then(|item| item.title.clone())
                    .unwrap_or_default();
                self.ask(Dialog::BookmarkTitle);
                self.dialog_path = Some(path);
                self.dialog_input = title;
            } else {
                let before = self.bookmarks.clone();
                match action {
                    "up" => self.bookmarks.move_item(&path, -1),
                    "down" => self.bookmarks.move_item(&path, 1),
                    "remove" => self.bookmarks.remove(&path),
                    _ => {}
                }
                self.save_bookmarks(before);
            }
        }
        open
    }

    pub(crate) fn workspace_layout(&self) -> rustidian::workspaces::Layout {
        rustidian::workspaces::Layout {
            tabs: self
                .tabs
                .iter()
                .map(|tab| rustidian::workspaces::SavedTab {
                    path: tab.document.path.clone(),
                    view: tab.view,
                    editing_view: tab.editing_view(),
                    pinned: tab.pinned,
                })
                .collect(),
            active: self.active,
            left: self.show_left,
            right: self.show_right,
            left_width: self.sidebar_widths[0],
            right_width: self.sidebar_widths[1],
            right_tab: self.right_tab,
        }
    }

    fn show_workspaces(&mut self, load_only: bool) {
        let Some(vault) = &self.vault else {
            self.error = Some("Open a vault first.".into());
            return;
        };
        self.workspace_manager.show_manager(&vault.root, load_only);
        self.dialog = None;
        self.editor.focus = false;
        self.ctx.memory_mut(|memory| {
            if let Some(id) = memory.focused() {
                memory.surrender_focus(id);
            }
        });
    }

    fn save_named_workspace(&mut self) -> Result<bool, String> {
        let vault = self.vault.as_ref().ok_or("Open a vault first.")?;
        let mut list = rustidian::workspaces::Workspaces::open(&vault.root)?;
        let Some(name) = list.active().map(str::to_owned) else {
            return Ok(false);
        };
        list.save(
            &name,
            self.workspace_layout(),
            chrono::Local::now().timestamp_millis(),
        )?;
        self.status = format!("Workspace saved: {name}");
        Ok(true)
    }

    fn request_workspace(&mut self, name: String) {
        if self.dirty() {
            self.workspace_manager.open = false;
            self.pending = Some(Pending::LoadWorkspace(name));
        } else {
            self.load_workspace(&name);
        }
    }

    fn load_workspace(&mut self, name: &str) {
        let load = || -> Result<_, String> {
            let vault = self.vault.as_ref().ok_or("Open a vault first.")?;
            let mut list = rustidian::workspaces::Workspaces::open(&vault.root)?;
            let layout = list
                .entries()
                .iter()
                .find(|entry| entry.name == name)
                .ok_or("This workspace no longer exists.")?
                .layout
                .clone();
            let restored = layout.restore(vault)?;
            list.activate(name)?;
            Ok((layout, restored))
        };
        match load() {
            Ok((layout, restored)) => {
                self.initial_open_fallback = None;
                self.tabs = restored.tabs;
                self.active = restored.active;
                self.show_left = layout.left;
                self.show_right = layout.right;
                self.right_tab = layout.right_tab.min(self.plugins.max_right_tab());
                self.sidebar_widths = [
                    layout.left_width.clamp(180.0, 450.0),
                    layout.right_width.clamp(170.0, 420.0),
                ];
                self.restore_sidebars = [true; 2];
                self.workspace_manager.open = false;
                self.error = None;
                self.find = Default::default();
                self.title = Default::default();
                self.properties = Default::default();
                self.pending_anchor = None;
                self.status = format!("Workspace loaded: {name}");
                self.focus_editor();
            }
            Err(error) => {
                if self.workspace_manager.open {
                    self.workspace_manager.show_error(error);
                } else {
                    self.error = Some(error);
                }
            }
        }
    }

    fn prepare_sidebar(&mut self, ui: &egui::Ui, salt: &str, index: usize) {
        if self.restore_sidebars[index] {
            let state = egui::containers::panel::PanelState {
                outer_rect: egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(self.sidebar_widths[index], 1.0),
                ),
            };
            ui.ctx()
                .data_mut(|data| data.insert_persisted(ui.scope_id().with(salt), state));
            self.restore_sidebars[index] = false;
        }
    }

    fn capture_sidebar(&mut self, ui: &egui::Ui, salt: &str, index: usize) {
        if let Some(state) =
            egui::containers::panel::PanelState::load(ui.ctx(), ui.scope_id().with(salt))
        {
            self.sidebar_widths[index] = state.size().x;
            crate::ui_probe::record(ui.ctx(), format!("sidebar:{salt}"), state.outer_rect);
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        if !self.show_left {
            return;
        }
        // The explorer follows the active note when it changes (open, tab switch,
        // link) and never otherwise, so the user's own scrolling stays put.
        let active = self
            .tabs
            .get(self.active)
            .map(|tab| tab.document.path.clone());
        if active != self.revealed_note {
            if !self.searching
                && !self.show_bookmarks
                && let Some(path) = &active
            {
                crate::file_tree::reveal(ui.ctx(), path);
            }
            self.revealed_note = active;
        }
        let mut selected = None;
        let navigation_enabled = ui.is_enabled() && !self.interaction_blocked();
        let collect_paths = navigation_enabled
            && ui.memory(|memory| memory.has_focus(crate::file_tree::note_list_id()))
            && ui.input(|input| {
                input.modifiers.is_none()
                    && [Key::ArrowUp, Key::ArrowDown, Key::Home, Key::End]
                        .iter()
                        .any(|key| input.key_pressed(*key))
            });
        let mut visible_files = collect_paths.then(Vec::new);
        self.prepare_sidebar(ui, "explorer", 0);
        let pane = egui::Panel::left("explorer")
            .default_size(300.0)
            .min_size(180.0)
            .max_size(450.0)
            .frame(
                egui::Frame::NONE
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(theme::space::margin(theme::space::M, 0.0)),
            )
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.set_max_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 40.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_min_height(40.0);
                        let strip = Strip::new(
                            ui.ctx(),
                            "explorer-tabs",
                            vec![
                                ("files", "Files"),
                                ("search", "Search"),
                                ("bookmarks", "Bookmarks"),
                            ],
                        );
                        strip.restore_if_empty(self, ui);
                        let current = if self.show_bookmarks {
                            "bookmarks"
                        } else if self.searching {
                            "search"
                        } else {
                            "files"
                        };
                        for &id in &strip.visible {
                            let (icon, tip) = match id {
                                "files" => (Icon::Files, "File explorer"),
                                "search" => (Icon::Search, "Search notes"),
                                _ => (Icon::Bookmark, "Bookmarks"),
                            };
                            let button = theme::icon_toggle(ui, icon, tip, id == current);
                            crate::ui_probe::record(ui.ctx(), format!("{id}-tab"), button.rect);
                            strip.attach(self, ui, &button, id);
                            if button.clicked() {
                                self.select_explorer(id);
                            }
                            if id == current {
                                ui.painter().line_segment(
                                    [button.rect.left_bottom(), button.rect.right_bottom()],
                                    Stroke::new(1.5, theme::accent(ui)),
                                );
                            }
                        }
                    },
                );
                if !self.show_bookmarks {
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), 40.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.set_min_height(40.0);
                            ui.spacing_mut().item_spacing.x = theme::space::XS;
                            let strip = Strip::new(
                                ui.ctx(),
                                "file-tools",
                                vec![
                                    ("file-new-note", "New note"),
                                    ("new-folder", "New folder"),
                                    ("file-sort", "Sort"),
                                    ("file-collapse", "Collapse folders"),
                                ],
                            );
                            strip.restore_if_empty(self, ui);
                            let controls_width = strip.visible.len().max(1) as f32
                                * (theme::space::CONTROL + theme::space::XS)
                                - theme::space::XS;
                            ui.add_space((ui.available_width() - controls_width).max(0.0));
                            for &id in &strip.visible {
                                let (icon, tip) = match id {
                                    "file-new-note" => (Icon::NewNote, "New note"),
                                    "new-folder" => (Icon::NewFolder, "New folder"),
                                    "file-sort" => (Icon::Sort, "Change sort order"),
                                    _ if self.any_folder_open => {
                                        (Icon::CollapseAll, "Collapse all folders")
                                    }
                                    _ => (Icon::ExpandAll, "Expand all folders"),
                                };
                                let tip = if id == "file-new-note" {
                                    format!("New note · {}", hotkeys::display("Ctrl+N"))
                                } else {
                                    tip.to_owned()
                                };
                                let button = theme::icon_toggle(
                                    ui,
                                    icon,
                                    &tip,
                                    id == "new-folder" && self.dialog == Some(Dialog::NewFolder),
                                );
                                crate::ui_probe::record(ui.ctx(), id, button.rect);
                                strip.attach(self, ui, &button, id);
                                if button.clicked() {
                                    match id {
                                        "file-new-note" => self.create_note(),
                                        "new-folder" => self.ask(Dialog::NewFolder),
                                        "file-collapse" => {
                                            self.folder_toggle.set_open(!self.any_folder_open);
                                            self.reveal_folder = None;
                                            ui.ctx().request_repaint();
                                        }
                                        _ => {}
                                    }
                                }
                                if id == "file-sort" {
                                    // The secondary click opens the toolbar layout menu.
                                    let sort_menu =
                                        egui::Popup::menu(&button).id(button.id.with("sort-order"));
                                    sort_menu.show(|ui| {
                                        theme::menu_style(ui);
                                        for (descending, label, probe) in [
                                            (false, "File name (A to Z)", "sort-ascending"),
                                            (true, "File name (Z to A)", "sort-descending"),
                                        ] {
                                            let response = ui.selectable_label(
                                                !self.custom_order
                                                    && self.sort_descending == descending,
                                                label,
                                            );
                                            crate::ui_probe::record(ui.ctx(), probe, response.rect);
                                            if response.clicked() {
                                                self.sort_descending = descending;
                                                self.custom_order = false;
                                                self.reset_tree_scroll = true;
                                                self.persist_session();
                                                ui.close();
                                            }
                                        }
                                        let custom = ui
                                    .selectable_label(self.custom_order, "Custom order")
                                    .on_hover_text(
                                        "Drag files and folders between rows to arrange them",
                                    );
                                        crate::ui_probe::record(
                                            ui.ctx(),
                                            "sort-custom",
                                            custom.rect,
                                        );
                                        if custom.clicked() {
                                            self.custom_order = true;
                                            self.persist_session();
                                            ui.close();
                                        }
                                    });
                                }
                            }
                        },
                    );
                    ui.add_space(theme::space::S);
                }

                if self.show_bookmarks {
                    selected = self
                        .bookmark_list(ui, &mut visible_files)
                        .map(FileAction::Open);
                } else if self.searching {
                    let search_id = ui.make_persistent_id("sidebar-search-input");
                    let search_focused = self.dialog.is_none()
                        && !self.search_cache.paths.is_empty()
                        && ui.memory(|memory| memory.has_focus(search_id));
                    let (move_down, move_up, open_selected) = if search_focused {
                        ui.ctx().input_mut(|i| {
                            (
                                i.consume_key(egui::Modifiers::NONE, Key::ArrowDown),
                                i.consume_key(egui::Modifiers::NONE, Key::ArrowUp),
                                i.consume_key(egui::Modifiers::NONE, Key::Enter),
                            )
                        })
                    } else {
                        (false, false, false)
                    };
                    let input = ui.add(theme::text_field(
                        TextEdit::singleline(&mut self.search)
                            .id(search_id)
                            .hint_text("Search your notes…")
                            .desired_width(f32::INFINITY),
                    ));
                    crate::ui_probe::record(ui.ctx(), "search-input", input.rect);
                    if self.search_focus {
                        input.request_focus();
                        self.search_focus = false;
                    }
                    ui.add_space(theme::space::S);
                    if let Some(vault) = &self.vault {
                        let wake = ui.ctx().clone();
                        let guests: Vec<_> = self
                            .tabs
                            .iter()
                            .map(|tab| &tab.document)
                            .filter(|document| {
                                document.loading().is_none() && vault.is_guest(&document.path)
                            })
                            .collect();
                        self.search_cache
                            .update(&self.search, vault, &guests, move || wake.request_repaint());
                        crate::ui_probe::metric(
                            ui.ctx(),
                            "search-pending",
                            f32::from(u8::from(self.search_cache.pending)),
                        );
                        let results = &self.search_cache.paths;
                        if input.changed() {
                            self.search_selected = 0;
                        }
                        if move_down {
                            self.search_selected =
                                (self.search_selected + 1).min(results.len().saturating_sub(1));
                        }
                        if move_up {
                            self.search_selected = self.search_selected.saturating_sub(1);
                        }
                        self.search_selected =
                            self.search_selected.min(results.len().saturating_sub(1));
                        if open_selected && let Some(note) = results.get(self.search_selected) {
                            selected = Some(FileAction::Open(note.clone()));
                        }
                        if let Some(paths) = visible_files.as_mut() {
                            paths.clone_from(results);
                        }
                        if let Some(error) = &self.search_cache.error {
                            crate::notices::once(
                                ui.ctx(),
                                ("search-warning", error),
                                error.clone(),
                            );
                        }
                        ui.label(
                            RichText::new(match results.len() {
                                1 => "1 result".to_owned(),
                                count => format!("{count} results"),
                            })
                            .small()
                            .weak(),
                        );
                        // A rule under the count: scrolled rows slide under it instead
                        // of looking cut into it.
                        ui.separator();
                        let target = crate::file_tree::pending_reveal(ui.ctx());
                        let mut search_scroll = theme::sidebar_scroll().id_salt("search-results");
                        let list_height = (ui.available_height() - 64.0).max(0.0);
                        let row_height = if self.search_cache.has_previews() {
                            70.0
                        } else {
                            52.0
                        };
                        let max_scroll = (results.len() as f32 * row_height - list_height).max(0.0);
                        if move_down || move_up {
                            search_scroll = search_scroll.vertical_scroll_offset(
                                (self.search_selected as f32 * row_height - list_height * 0.4)
                                    .clamp(0.0, max_scroll),
                            );
                        } else if let Some(index) = target
                            .as_ref()
                            .and_then(|path| results.iter().position(|item| item == path))
                        {
                            search_scroll = search_scroll.vertical_scroll_offset(
                                (index as f32 * row_height).min(max_scroll),
                            );
                        }
                        // Float the bar over the row's right edge so the viewport
                        // keeps its width when results start or stop scrolling.
                        let scrollbar_allocation = ui.spacing().scroll.floating_allocated_width;
                        ui.spacing_mut().scroll.floating_allocated_width = 0.0;
                        let scroll = search_scroll
                            .max_height((ui.available_height() - 64.0).max(0.0))
                            .show_rows(ui, row_height, results.len(), |ui, rows| {
                                for (offset, note) in results[rows.clone()].iter().enumerate() {
                                    let result_index = rows.start + offset;
                                    let row = ui.allocate_ui_with_layout(
                                        egui::vec2(ui.available_width(), row_height),
                                        egui::Layout::top_down(egui::Align::Min),
                                        |ui| {
                                            // Keep rendered rows aligned with show_rows' virtual stride.
                                            ui.set_min_height(row_height);
                                            // One clickable row; title and path share its inset.
                                            let (rect, _) = ui.allocate_exact_size(
                                                egui::vec2(
                                                    (ui.available_width()
                                                        - theme::space::SCROLL_WIDTH)
                                                        .max(0.0),
                                                    row_height - theme::space::XS,
                                                ),
                                                egui::Sense::hover(),
                                            );
                                            let result = ui.interact(
                                                rect,
                                                ui.scope_id().with(("search-result", note)),
                                                egui::Sense::click(),
                                            );
                                            if result_index == self.search_selected
                                                && input.has_focus()
                                            {
                                                ui.painter().rect_filled(
                                                    rect,
                                                    4,
                                                    ui.visuals().selection.bg_fill,
                                                );
                                            } else if result.hovered() || result.has_focus() {
                                                ui.painter().rect_filled(
                                                    rect,
                                                    4,
                                                    theme::hover_fill(ui),
                                                );
                                            }
                                            let mut text = ui.new_child(
                                                egui::UiBuilder::new()
                                                    .max_rect(rect.shrink2(egui::vec2(
                                                        theme::space::S,
                                                        theme::space::S,
                                                    )))
                                                    .layout(egui::Layout::top_down(
                                                        egui::Align::Min,
                                                    )),
                                            );
                                            text.spacing_mut().item_spacing.y = 0.0;
                                            let title = text.add(
                                                egui::Label::new(
                                                    RichText::new(
                                                        note.file_stem()
                                                            .unwrap_or_default()
                                                            .to_string_lossy(),
                                                    )
                                                    .size(14.0),
                                                )
                                                .selectable(false)
                                                .truncate(),
                                            );
                                            let path = text.add(
                                                egui::Label::new(
                                                    RichText::new(note.display().to_string())
                                                        .size(11.0)
                                                        .weak(),
                                                )
                                                .selectable(false)
                                                .truncate(),
                                            );
                                            if let Some(preview) =
                                                self.search_cache.preview(result_index)
                                            {
                                                let line = crate::editor_ui::match_preview(
                                                    &mut text, preview,
                                                );
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    format!("search-preview:{}", note.display()),
                                                    line.rect,
                                                );
                                            }
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("search-title:{}", note.display()),
                                                title.rect,
                                            );
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("search-path:{}", note.display()),
                                                path.rect,
                                            );
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("search:{}", note.display()),
                                                result.rect,
                                            );
                                            if result.clicked() {
                                                self.search_selected = result_index;
                                                selected = Some(FileAction::Open(note.clone()));
                                            }
                                        },
                                    );
                                    if target.as_ref() == Some(note) {
                                        crate::file_tree::reveal_note_row(
                                            ui,
                                            note,
                                            row.response.rect,
                                        );
                                    }
                                }
                            });
                        ui.spacing_mut().scroll.floating_allocated_width = scrollbar_allocation;
                        crate::ui_probe::record(ui.ctx(), "search-viewport", scroll.inner_rect);
                    }
                } else {
                    // The vault name and the tree outside every folder take a drop into
                    // the vault root; its highlight is painted behind both.
                    if let Some(vault) = &self.vault {
                        crate::explorer_selection::vault(ui.ctx(), &vault.root);
                    }
                    let root_drop = ui.painter().add(egui::Shape::Noop);
                    let root = ui.add(
                        egui::Label::new(
                            RichText::new(
                                self.vault
                                    .as_ref()
                                    .map(Vault::name)
                                    .unwrap_or("No vault".into()),
                            )
                            .size(12.0)
                            .strong()
                            .weak(),
                        )
                        .truncate(),
                    );
                    crate::ui_probe::record(ui.ctx(), "file-tree-root", root.rect);
                    let root = root.interact(egui::Sense::click());
                    if root.clicked() {
                        crate::explorer_selection::select_root(ui.ctx(), root.id);
                    }
                    ui.add_space(theme::space::S);
                    let mut tree_scroll = theme::sidebar_scroll()
                        .id_salt("file-tree")
                        .max_height((ui.available_height() - 64.0).max(0.0));
                    if self.reset_tree_scroll {
                        tree_scroll = tree_scroll.vertical_scroll_offset(0.0);
                        self.reset_tree_scroll = false;
                    }
                    let mut drop_folder = crate::file_tree::DropTarget::default();
                    let scroll = tree_scroll.show(ui, |ui| {
                        let (action, revealed, any_open) = self.tree.show(
                            ui,
                            "",
                            self.tabs
                                .get(self.active)
                                .map(|tab| tab.document.path.as_path()),
                            crate::file_tree::Sort {
                                reverse: self.sort_descending && !self.custom_order,
                                order: self.custom_order.then_some(&self.explorer_order),
                            },
                            self.folder_toggle,
                            self.reveal_folder.as_deref(),
                            &mut visible_files,
                            &mut drop_folder,
                        );
                        selected = action;
                        if self.any_folder_open != any_open {
                            self.any_folder_open = any_open;
                            ui.ctx().request_repaint();
                        }
                        if revealed {
                            self.reveal_folder = None;
                        }
                        crate::file_tree::drag_scroll(ui);
                    });
                    if self.vault.is_some() {
                        root.context_menu(|ui| {
                            theme::menu_style(ui);
                            crate::explorer_selection::clipboard_menu(
                                ui,
                                Path::new(""),
                                &mut selected,
                            );
                            crate::file_tree::creation_menu(ui, Path::new(""), &mut selected);
                            crate::file_tree::reveal_menu(ui, Path::new(""), &mut selected);
                        });
                    }
                    if let Some(action) = crate::file_tree::finish_drag(
                        ui,
                        drop_folder,
                        root.rect.union(scroll.inner_rect),
                        root_drop,
                    ) {
                        selected = Some(action);
                    }
                    crate::ui_probe::record(ui.ctx(), "file-tree-viewport", scroll.inner_rect);
                    crate::ui_probe::metric(
                        ui.ctx(),
                        "file-tree-offset",
                        scroll.state.clamped_offset().y,
                    );
                    // Scrolling the tree by hand drops a reveal still waiting for its row.
                    if ui.rect_contains_pointer(scroll.inner_rect.expand2(egui::vec2(8.0, 0.0)))
                        && ui.input(|input| {
                            input.pointer.any_down()
                                || input
                                    .events
                                    .iter()
                                    .any(|event| matches!(event, egui::Event::MouseWheel { .. }))
                        })
                    {
                        crate::file_tree::cancel_reveal(ui.ctx());
                    }
                }
                ui.allocate_ui_with_layout(
                    ui.available_size(),
                    Layout::bottom_up(Align::LEFT),
                    |ui| {
                        let name = self
                            .vault
                            .as_ref()
                            .map(Vault::name)
                            .unwrap_or_else(|| "Open vault…".into());
                        // A row as tall as its controls, clear of the status bar: a plain
                        // `horizontal` row is shorter, and the controls spilled under the bar.
                        ui.add_space(theme::space::XS);
                        ui.allocate_ui_with_layout(
                            egui::vec2(ui.available_width(), theme::space::CONTROL),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                let width = (ui.available_width()
                                    - theme::space::CONTROL
                                    - theme::space::S)
                                    .max(40.0);
                                let vault = ui.add_sized(
                                    [width, theme::space::CONTROL],
                                    egui::Button::new((
                                        theme::icon_image(
                                            Icon::Disclosure,
                                            ui.visuals().weak_text_color(),
                                        )
                                        .fit_to_exact_size(egui::vec2(12.0, 12.0))
                                        .rotate(
                                            std::f32::consts::FRAC_PI_2,
                                            egui::Vec2::splat(0.5),
                                        ),
                                        RichText::new(name).size(13.0),
                                    ))
                                    .frame(false)
                                    .truncate(),
                                );
                                crate::ui_probe::record(ui.ctx(), "vault-profile", vault.rect);
                                if vault.clicked() {
                                    self.manage_vaults();
                                }
                                let settings =
                                    icon_button(ui, Icon::Settings, "Open settings · Ctrl+,");
                                crate::ui_probe::record(ui.ctx(), "open-settings", settings.rect);
                                if settings.clicked() {
                                    self.ask(Dialog::Settings);
                                }
                            },
                        );
                        ui.separator();
                    },
                );
            });
        self.capture_sidebar(ui, "explorer", 0);
        let list = ui.interact(
            pane.response.rect,
            crate::file_tree::note_list_id(),
            egui::Sense::focusable_noninteractive(),
        );
        let visible_files = visible_files.as_deref().unwrap_or_default();
        if list.has_focus()
            && navigation_enabled
            && let Some(key) = crate::file_tree::note_list_key(ui)
        {
            if key == Key::Enter {
                list.surrender_focus();
                self.focus_editor();
            } else if !visible_files.is_empty() {
                let current = self.tabs.get(self.active).and_then(|tab| {
                    visible_files
                        .iter()
                        .position(|path| *path == tab.document.path)
                });
                let last = visible_files.len() - 1;
                let index = match key {
                    Key::Home => 0,
                    Key::End => last,
                    Key::ArrowUp => current.map_or(last, |index| index.saturating_sub(1)),
                    _ => current.map_or(0, |index| (index + 1).min(last)),
                };
                let path = visible_files[index].clone();
                crate::file_tree::reveal(ui.ctx(), &path);
                selected = Some(FileAction::Open(path));
            }
        }
        if let Some(action) = selected {
            match action {
                FileAction::Open(path) => self.open_sidebar_note(
                    &path,
                    self.new_tab_gesture || ui.ctx().input(|i| i.modifiers.command),
                ),
                FileAction::NewNote(folder) => self.create_note_in(&folder),
                FileAction::NewFolder(folder) => {
                    self.ask(Dialog::NewFolder);
                    self.dialog_path = Some(folder);
                    self.dialog_input = "Untitled".into();
                }
                FileAction::OpenInNewTab(path) => self.open_note_at(&path, true),
                FileAction::EditSource(path) => self.edit_html_source(&path),
                FileAction::Clipboard { paths, cut } => {
                    let count = paths.len();
                    crate::explorer_selection::stage(ui.ctx(), paths, cut);
                    self.status = format!(
                        "{count} selected · Ctrl+V to {}",
                        if cut { "move" } else { "copy" }
                    );
                }
                FileAction::Paste(target) => {
                    if let Some(clip) = crate::explorer_selection::clipboard(ui.ctx())
                        && let Some(vault) = &self.vault
                    {
                        let folder = if vault.folders.contains(&target) {
                            target
                        } else {
                            target.parent().unwrap_or(Path::new("")).to_owned()
                        };
                        if clip.cut {
                            self.move_entries(&clip.paths, &folder, false);
                        } else {
                            self.paste_copies(clip.paths, folder);
                        }
                    }
                }
                FileAction::MoveMany(paths) => {
                    if let Some(vault) = &self.vault {
                        self.file_move.open_many(vault, paths);
                        self.editor.focus = false;
                    }
                }
                FileAction::TrashMany(paths) => {
                    if self.confirm_trash {
                        self.file_move.ask_trash(paths);
                        self.editor.focus = false;
                    } else {
                        self.trash_entries(ui.ctx(), &paths);
                    }
                }
                FileAction::MoveManyInto { sources, folder } => {
                    self.move_entries(&sources, &folder, false)
                }
                FileAction::Reveal(path) => self.reveal_in_file_manager(path),
                FileAction::CopyPath(path) => {
                    if let Some(vault) = &self.vault {
                        ui.ctx()
                            .copy_text(vault.root.join(path).display().to_string());
                    }
                }
                FileAction::Rename(path) => self.ask_file(Dialog::RenameNote, path),
                FileAction::Trash(path) => self.ask_file(Dialog::TrashNote, path),
                FileAction::Bookmark(path) => self.add_bookmark(&path),
                FileAction::MoveInto { source, folder } => self.drop_into(&source, &folder),
                FileAction::Reorder { folder, group } => {
                    self.explorer_order.set(&folder, group);
                    self.custom_order = true;
                    self.persist_session();
                }
            }
        }
    }

    fn details(&mut self, ui: &mut egui::Ui) {
        let plugin_specs = self.plugins.panel_specs();
        let plugin_ordinal =
            (self.right_tab as usize).checked_sub(crate::plugins::CORE_PANEL_COUNT);
        let plugin_panel = plugin_ordinal.is_some_and(|ordinal| ordinal < plugin_specs.len());
        let minimum = plugin_ordinal
            .and_then(|ordinal| plugin_specs.get(ordinal))
            .map_or(700.0, |spec| spec.minimum_editor_width);
        if !self.show_right || ui.available_width() < minimum || self.view() == View::Graph {
            return;
        }
        let document = self.tabs.get(self.active).map(|tab| &tab.document);
        if document.is_none() && !plugin_panel {
            return;
        }
        let outline = document
            .filter(|_| self.right_tab == 0)
            .map(|document| rustidian::structure::outline(&document.text))
            .unwrap_or_default();
        let outgoing = document
            .filter(|_| self.right_tab == 2)
            .map(|document| outgoing_links(&document.text))
            .unwrap_or_default();
        let backlinks = document
            .filter(|_| self.right_tab == 1)
            .zip(self.vault.as_ref())
            .map(|(document, vault)| {
                // A hidden, unread tab must not shadow the indexed text with an empty draft.
                let sources: Vec<_> = self
                    .tabs
                    .iter()
                    .filter(|tab| {
                        tab.document.loading().is_none()
                            && !tab.document.is_blank()
                            && tab.document.path != document.path
                    })
                    .collect();
                let key = (
                    vault.revision(),
                    document.path.clone(),
                    sources
                        .iter()
                        .map(|tab| (tab.id(), tab.document.saved_revision(), tab.edited_at))
                        .collect::<Vec<_>>(),
                );
                let id = egui::Id::unique("linked-mention-cache");
                type Cached = (
                    (u64, PathBuf, Vec<(u64, u64, Option<Instant>)>),
                    Arc<Vec<rustidian::vault::LinkedMention>>,
                );
                if let Some((old, mentions)) = ui.ctx().data(|data| data.get_temp::<Cached>(id))
                    && old == key
                {
                    return mentions;
                }
                let open: Vec<_> = sources
                    .iter()
                    .map(|tab| (tab.document.path.as_path(), tab.document.text.as_str()))
                    .collect();
                let mentions = Arc::new(vault.backlink_mentions(&document.path, &open));
                ui.ctx()
                    .data_mut(|data| data.insert_temp::<Cached>(id, (key, mentions.clone())));
                mentions
            });
        let backlinks = backlinks.as_deref().map(Vec::as_slice).unwrap_or_default();
        let mut selected_backlink = None;
        let mut follow = None;
        let mut jump = None;
        self.prepare_sidebar(ui, "details", 1);
        egui::Panel::right("details")
            .default_size(234.0)
            .min_size(170.0)
            .max_size((ui.available_width() - 300.0).clamp(170.0, 640.0))
            .frame(
                egui::Frame::NONE
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(theme::space::margin(theme::space::INSET, theme::space::M)),
            )
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.set_max_width(ui.available_width());
                ui.horizontal(|ui| {
                    let mut active_rect = None;
                    let mut tabs = vec![
                        ("outline", Icon::Outline, "Outline"),
                        ("backlinks", Icon::Back, "Backlinks"),
                        ("outgoing", Icon::OpenLink, "Outgoing links"),
                    ];
                    tabs.extend(
                        plugin_specs
                            .iter()
                            .map(|spec| (spec.id, spec.icon, spec.tooltip)),
                    );
                    let strip = Strip::new(
                        ui.ctx(),
                        "detail-tabs",
                        tabs.iter().map(|&(id, _, tip)| (id, tip)).collect(),
                    );
                    strip.restore_if_empty(self, ui);
                    for &key in &strip.visible {
                        let tab = tabs.iter().position(|(id, _, _)| *id == key).unwrap();
                        let (_, icon, tip) = tabs[tab];
                        let selected = self.right_tab == tab as u8;
                        let response = theme::icon_toggle(ui, icon, tip, selected);
                        if response.clicked() {
                            self.right_tab = tab as u8;
                        }
                        if selected {
                            active_rect = Some(response.rect);
                        }
                        crate::ui_probe::record(ui.ctx(), format!("panel:{key}"), response.rect);
                        strip.attach(self, ui, &response, key);
                    }
                    if let Some(rect) = active_rect {
                        ui.painter().line_segment(
                            [rect.left_bottom(), rect.right_bottom()],
                            Stroke::new(1.5, theme::accent(ui)),
                        );
                    }
                });
                ui.add_space(theme::space::S);
                if plugin_panel && let Some(ordinal) = plugin_ordinal {
                    // The editor's code font.
                    let font = ui
                        .scope(|ui| {
                            theme::document_style(ui, self.document_font_size);
                            egui::TextStyle::Monospace.resolve(ui.style())
                        })
                        .inner;
                    let context = crate::plugins::PanelContext {
                        vault_root: self.vault.as_ref().map(|vault| vault.root.as_path()),
                        monospace_font: font,
                    };
                    self.plugins.show_panel(ordinal, ui, context);
                    return;
                }
                theme::sidebar_scroll().show(ui, |ui| {
                    if self.right_tab == 0 {
                        ui.horizontal(|ui| {
                            ui.add(theme::icon_image(
                                Icon::Outline,
                                ui.visuals().weak_text_color(),
                            ));
                            ui.label(RichText::new("Outline").size(14.0).strong());
                        });
                        ui.add_space(theme::space::S);
                        if outline.is_empty() {
                            ui.label(RichText::new("No headings yet").size(13.0).weak());
                        }
                        for heading in outline {
                            let depth = heading.level;
                            ui.horizontal_wrapped(|ui| {
                                ui.add_space((depth.saturating_sub(1) * 10) as f32);
                                if ui
                                    .selectable_label(
                                        false,
                                        RichText::new(&heading.title).size(13.0),
                                    )
                                    .clicked()
                                {
                                    jump = Some(heading.title);
                                }
                            });
                        }
                    }
                    if self.right_tab == 1 {
                        ui.label(RichText::new("Backlinks").size(14.0).strong());
                        ui.add_space(theme::space::S);
                        let count = ui.label(
                            RichText::new(format!("{} linked mentions", backlinks.len()))
                                .size(12.0)
                                .weak(),
                        );
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("backlink-count:{}", backlinks.len()),
                            count.rect,
                        );
                        ui.add_space(theme::space::S);
                        let mut previous_source = None;
                        for mention in backlinks {
                            let first = previous_source.as_ref() != Some(&mention.path);
                            if first {
                                ui.add_space(theme::space::S);
                                ui.label(
                                    RichText::new(rustidian::paths::display_path(&mention.path))
                                        .size(13.0)
                                        .strong(),
                                );
                                previous_source = Some(mention.path.clone());
                            }
                            let format = egui::TextFormat {
                                font_id: egui::FontId::proportional(12.0),
                                color: ui.visuals().text_color(),
                                ..Default::default()
                            };
                            let label = mention.label().replace(['\r', '\n'], " ");
                            let mut job = egui::text::LayoutJob::default();
                            job.wrap.max_width = (ui.available_width() - 12.0).max(24.0);
                            job.append(
                                &format!("{}: {}", mention.line, mention.before),
                                0.0,
                                format.clone(),
                            );
                            job.append(
                                &label,
                                0.0,
                                egui::TextFormat {
                                    color: theme::accent(ui),
                                    ..format.clone()
                                },
                            );
                            job.append(&mention.after, 0.0, format);
                            let row = ui
                                .add(egui::Button::new(job).frame_when_inactive(false))
                                .on_hover_text(mention.path.display().to_string());
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("backlink-label:{label}"),
                                row.rect,
                            );
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!(
                                    "backlink-mention:{}:{}",
                                    mention.path.display(),
                                    mention.range.start
                                ),
                                row.rect,
                            );
                            if first {
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    format!("backlink:{}", mention.path.display()),
                                    row.rect,
                                );
                            }
                            if theme::link_clicked(&row) {
                                selected_backlink = Some(mention.clone());
                            }
                            ui.add_space(theme::space::XS);
                        }
                    }
                    if self.right_tab == 2 {
                        ui.label(RichText::new("Outgoing links").size(14.0).strong());
                        ui.add_space(theme::space::S);
                        if outgoing.is_empty() {
                            ui.label(
                                RichText::new("Connect a note with a link")
                                    .size(12.0)
                                    .weak(),
                            );
                        }
                        for (target, label) in outgoing {
                            let row = ui.add(
                                egui::Button::new(
                                    RichText::new(label).size(13.0).color(theme::accent(ui)),
                                )
                                .frame_when_inactive(false),
                            );
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("outgoing:{target}"),
                                row.rect,
                            );
                            if theme::link_clicked(&row) {
                                follow = Some(target);
                            }
                        }
                    }
                });
            });
        self.capture_sidebar(ui, "details", 1);
        if let Some(fragment) = jump {
            self.jump_to_anchor(&fragment);
        }
        if let Some(mention) = selected_backlink {
            self.open_linked_mention(mention);
        }
        if let Some(target) = follow {
            self.follow_link(&target);
        }
    }

    fn open_linked_mention(&mut self, mention: rustidian::vault::LinkedMention) {
        let new_tab = self.new_tab_gesture
            || self.ctx.input(|input| {
                input.modifiers.command || input.pointer.button_clicked(egui::PointerButton::Middle)
            });
        // A backlink identifies a precise range, possibly in an unsaved draft.
        // Reuse that editor and its Undo history even when preserving the target.
        if let Some(index) = self
            .tabs
            .iter()
            .position(|tab| tab.document.path == mention.path && tab.view != View::Graph)
        {
            self.initial_open_fallback = None;
            self.record_open(&mention.path);
            self.active = index;
            self.tabs[index].show_document();
            self.focus_editor();
        } else {
            self.open_note_at(&mention.path, new_tab);
        }
        self.reveal_mention(mention);
    }

    fn reveal_mention(&mut self, mention: rustidian::vault::LinkedMention) {
        let Some(tab) = self
            .tabs
            .get_mut(self.active)
            .filter(|tab| tab.document.path == mention.path)
        else {
            return;
        };
        if tab.document.loading().is_some() {
            tab.destination = Some(Destination::Mention(mention));
            return;
        }
        if tab.document.text.get(mention.range.clone()) != Some(mention.link.as_str()) {
            self.error = Some(
                "The linked mention changed. Select it again to open its current location.".into(),
            );
            return;
        }
        if matches!(tab.view, View::Read | View::Graph) {
            tab.set_view(tab.editing_view());
        }
        let start = tab.document.text[..mention.range.start].chars().count();
        let end = start + mention.link.chars().count();
        self.editor.reveal = Some((tab.id(), start..end));
        self.focus_editor();
    }

    fn open_global_graph(&mut self) {
        if self.vault.is_none() || self.view() == View::Graph {
            return;
        }
        if self.save_active_then(Self::open_global_graph) {
            return;
        }
        if self.tabs.is_empty() || self.tabs[self.active].pinned {
            self.new_tab();
        }
        self.tabs[self.active].set_view(View::Graph);
        self.find = Default::default();
        self.page_preview.close();
        self.focus_editor();
    }

    fn local_graph_available(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|tab| {
            tab.view != View::Graph
                && !tab.document.is_blank()
                && !tab.document.is_image()
                && !tab.document.is_plain_text()
        })
    }

    fn interaction_blocked(&self) -> bool {
        self.rename_job.is_some()
            || self.dialog.is_some()
            || self.open_picker.active()
            || self.pending.is_some()
            || self.opening_unlisted()
            || self.vault_manager.open
            || self.workspace_manager.open
            || self.recovery_manager.active()
            || self.file_move.active()
    }

    fn graph_view(&mut self, ui: &mut egui::Ui, local: bool) {
        let blocked = self.interaction_blocked();
        self.graph.set_active_note(
            self.tabs
                .get(self.active)
                .map(|tab| tab.document.path.as_path()),
        );
        let root = local.then(|| self.tabs[self.active].document.path.clone());
        let action = self
            .vault
            .as_ref()
            .and_then(|vault| self.graph.show(ui, vault, root, local, blocked));
        match action {
            Some(crate::graph_ui::Action::Move(path)) => self.ask_move_file(path),
            Some(crate::graph_ui::Action::Rename(path)) => self.ask_file(Dialog::RenameNote, path),
            Some(crate::graph_ui::Action::NewTab(path)) => self.open_note_at(&path, true),
            Some(crate::graph_ui::Action::Reveal(path)) => self.reveal_in_file_manager(path),
            Some(crate::graph_ui::Action::CloseLocal) => self.graph.local_open = false,
            Some(crate::graph_ui::Action::Open { path, kind }) => match kind {
                rustidian::graph::Kind::Note | rustidian::graph::Kind::Attachment => {
                    self.open_note(&path)
                }
                rustidian::graph::Kind::Unresolved => {
                    self.follow_link_from(Path::new(""), &path.to_string_lossy())
                }
                rustidian::graph::Kind::Tag => {
                    self.search = format!("tag:{}", path.display());
                    self.searching = true;
                    self.show_left = true;
                    self.show_bookmarks = false;
                    self.search_focus = true;
                    self.editor.focus = false;
                }
                rustidian::graph::Kind::Author => {}
            },
            None => {}
        }
    }

    fn content(&mut self, ui: &mut egui::Ui) {
        let background = ui.visuals().window_fill;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(background))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if self.open_picker.active() {
                    ui.disable();
                }
                if self.opening_unlisted() && !self.has_provisional() {
                    ui.centered_and_justified(|ui| {
                        ui.label("Opening vault…");
                    });
                    return;
                }
                self.tab_strip(ui);
                if self.view() == View::Graph {
                    egui::Frame::NONE
                        .inner_margin(theme::space::margin(theme::space::M, theme::space::M))
                        .show(ui, |ui| self.graph_view(ui, false));
                    return;
                }
                if self
                    .tabs
                    .get(self.active)
                    .is_none_or(|tab| tab.document.is_blank())
                {
                    ui.vertical_centered(|ui| {
                        ui.add_space((ui.available_height() * 0.35).max(60.0));
                        ui.label(
                            RichText::new(if self.opening_unlisted() {
                                "Opening vault…"
                            } else {
                                "No file is open"
                            })
                            .size(24.0),
                        );
                        ui.add_space(theme::space::XL);
                        if ui.link("Create new note (Ctrl+N)").clicked() {
                            self.create_note();
                        }
                        if ui.link("Go to file (Ctrl+O)").clicked() {
                            self.ask(Dialog::QuickOpen);
                        }
                        if !self.tabs.is_empty() && ui.link("Close").clicked() {
                            self.close_tab(self.active);
                        }
                    });
                    return;
                }
                let mut local_graph_resize = None;
                if self.graph.local_open && self.local_graph_available() {
                    let maximum = (ui.available_width() - 180.0).max(160.0);
                    let panel = egui::Panel::right("local-graph-pane")
                        .default_size(440.0)
                        .size_range(160.0..=maximum)
                        .resizable(true)
                        .frame(
                            egui::Frame::side_top_panel(ui.style())
                                .inner_margin(theme::space::margin(theme::space::INSET, 0.0)),
                        );
                    let resize_id = panel.resize_id(ui);
                    let panel = panel.show(ui, |ui| {
                        crate::ui_probe::record(ui.ctx(), "local-graph-pane", ui.max_rect());
                        self.graph_view(ui, true);
                    });
                    crate::ui_probe::record(
                        ui.ctx(),
                        "local-graph-panel-outer",
                        panel.response.rect,
                    );
                    let resize_rect = egui::Rect::from_x_y_ranges(
                        egui::Rangef::point(panel.response.rect.left()),
                        panel.response.rect.y_range(),
                    )
                    .expand2(egui::vec2(
                        ui.style().interaction.resize_grab_radius_side,
                        0.0,
                    ));
                    crate::ui_probe::record(ui.ctx(), "local-graph-resize-handle", resize_rect);
                    local_graph_resize = Some((resize_id, resize_rect));
                }
                egui::Frame::NONE
                    .inner_margin(theme::space::margin(theme::space::S, 0.0))
                    .show(ui, |ui| {
                        ui.allocate_ui_with_layout(
                            egui::vec2(
                                ui.available_width(),
                                theme::space::CONTROL + 2.0 * theme::space::XS,
                            ),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                if ui
                                    .add_enabled_ui(
                                        self.tabs[self.active].history.can_back(),
                                        |ui| {
                                            icon_button(ui, Icon::Back, "Navigate back · Alt+Left")
                                        },
                                    )
                                    .inner
                                    .clicked()
                                {
                                    self.navigate(true);
                                }
                                if ui
                                    .add_enabled_ui(
                                        self.tabs[self.active].history.can_forward(),
                                        |ui| {
                                            icon_button(
                                                ui,
                                                Icon::Forward,
                                                "Navigate forward · Alt+Right",
                                            )
                                        },
                                    )
                                    .inner
                                    .clicked()
                                {
                                    self.navigate(false);
                                }
                                let path = rustidian::paths::display_path(
                                    &self.tabs[self.active].document.path,
                                )
                                .replace('/', " / ");
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if self.tabs[self.active].document.is_image() {
                                        let more = icon_button(ui, Icon::More, "More options");
                                        egui::Popup::menu(&more).show(|ui| {
                                            theme::menu_style(ui);
                                            for (label, dialog) in [
                                                ("Rename or move…", Dialog::RenameNote),
                                                ("Delete file", Dialog::TrashNote),
                                            ] {
                                                let activated = if dialog == Dialog::TrashNote {
                                                    theme::delete_menu_item(ui, label).1
                                                } else {
                                                    ui.button(label).clicked()
                                                };
                                                if activated {
                                                    self.ask_file(
                                                        dialog,
                                                        self.tabs[self.active]
                                                            .document
                                                            .path
                                                            .clone(),
                                                    );
                                                    ui.close();
                                                }
                                            }
                                        });
                                        use rustidian::tab::ImageScale;
                                        for (label, scale) in
                                            [("100%", ImageScale::Actual), ("Fit", ImageScale::Fit)]
                                        {
                                            let response = ui.selectable_label(
                                                self.tabs[self.active].image_scale == scale,
                                                label,
                                            );
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("image-scale:{label}"),
                                                response.rect,
                                            );
                                            if response.clicked() {
                                                self.tabs[self.active].image_scale = scale;
                                            }
                                        }
                                    } else {
                                        let more = icon_button(ui, Icon::More, "More options");
                                        egui::Popup::menu(&more).show(|ui| {
                                            theme::menu_style(ui);
                                            if ui.button("Save · Ctrl+S").clicked() {
                                                self.save(self.active);
                                                ui.close();
                                            }
                                            if ui.button("Save a copy…").clicked() {
                                                self.ask(Dialog::SaveCopy);
                                                ui.close();
                                            }
                                            ui.separator();
                                            for (label, dialog) in [
                                                ("Rename or move…", Dialog::RenameNote),
                                                ("Delete file", Dialog::TrashNote),
                                            ] {
                                                let (response, activated) =
                                                    if dialog == Dialog::TrashNote {
                                                        theme::delete_menu_item(ui, label)
                                                    } else {
                                                        let response = ui.button(label);
                                                        let activated = response.clicked();
                                                        (response, activated)
                                                    };
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    format!("note-menu:{label}"),
                                                    response.rect,
                                                );
                                                if activated {
                                                    self.ask_file(
                                                        dialog,
                                                        self.tabs[self.active]
                                                            .document
                                                            .path
                                                            .clone(),
                                                    );
                                                    ui.close();
                                                }
                                            }
                                            ui.separator();
                                            for (label, view) in [
                                                ("Reading view", View::Read),
                                                ("Live preview", View::Live),
                                                ("Source editing", View::Source),
                                                ("Split source and preview", View::Split),
                                            ] {
                                                if ui
                                                    .selectable_label(self.view() == view, label)
                                                    .clicked()
                                                {
                                                    self.set_view(view);
                                                    ui.close();
                                                }
                                            }
                                            ui.separator();
                                            if ui.button(rustidian::commands::OPEN_GRAPH).clicked()
                                            {
                                                self.open_global_graph();
                                                ui.close();
                                            }
                                            if self.local_graph_available()
                                                && ui
                                                    .button(rustidian::commands::OPEN_LOCAL_GRAPH)
                                                    .clicked()
                                            {
                                                self.graph.local_open = true;
                                                ui.close();
                                            }
                                        });
                                        let reading = self.view() == View::Read;
                                        if icon_button(
                                            ui,
                                            if reading { Icon::Edit } else { Icon::Reading },
                                            if reading {
                                                "Current view: reading\nClick to edit · Ctrl+E"
                                            } else {
                                                "Current view: editing\nClick to read · Ctrl+E"
                                            },
                                        )
                                        .clicked()
                                        {
                                            self.toggle_reading();
                                        }
                                        let dictation_enabled = self.plugins.is_loaded("dictation");
                                        if dictation_enabled {
                                            let (mic_rect, mic) = {
                                                ui.allocate_exact_size(
                                                    egui::Vec2::splat(theme::space::CONTROL),
                                                    egui::Sense::click(),
                                                )
                                            };
                                            if dictation_enabled {
                                                theme::control_feedback(ui, &mic);
                                                let color = if crate::dictation_service::recording()
                                                {
                                                    theme::accent(ui)
                                                } else if mic.hovered() {
                                                    ui.visuals().text_color()
                                                } else {
                                                    ui.visuals().weak_text_color()
                                                };
                                                let center = mic_rect.center();
                                                let painter = ui.painter();
                                                painter.rect_stroke(
                                                    egui::Rect::from_center_size(
                                                        center + egui::vec2(0.0, -3.0),
                                                        egui::vec2(7.0, 10.0),
                                                    ),
                                                    3.0,
                                                    Stroke::new(1.5, color),
                                                    egui::StrokeKind::Middle,
                                                );
                                                painter.line_segment(
                                                    [
                                                        center + egui::vec2(-5.5, 0.0),
                                                        center + egui::vec2(-5.5, 2.0),
                                                    ],
                                                    Stroke::new(1.5, color),
                                                );
                                                painter.line_segment(
                                                    [
                                                        center + egui::vec2(5.5, 0.0),
                                                        center + egui::vec2(5.5, 2.0),
                                                    ],
                                                    Stroke::new(1.5, color),
                                                );
                                                painter.line_segment(
                                                    [
                                                        center + egui::vec2(-5.5, 2.0),
                                                        center + egui::vec2(0.0, 5.5),
                                                    ],
                                                    Stroke::new(1.5, color),
                                                );
                                                painter.line_segment(
                                                    [
                                                        center + egui::vec2(0.0, 5.5),
                                                        center + egui::vec2(5.5, 2.0),
                                                    ],
                                                    Stroke::new(1.5, color),
                                                );
                                                painter.line_segment(
                                                    [
                                                        center + egui::vec2(0.0, 5.5),
                                                        center + egui::vec2(0.0, 8.0),
                                                    ],
                                                    Stroke::new(1.5, color),
                                                );
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    "dictation-toolbar",
                                                    mic_rect,
                                                );
                                                let tip = if crate::dictation_service::recording() {
                                                    "Stop recording and transcribe"
                                                } else {
                                                    "Start dictation"
                                                };
                                                let mic = mic.on_hover_text(tip);
                                                if mic.clicked() {
                                                    self.toggle_dictation();
                                                }
                                                self.plugin_menu_action(&mic, "dictation");
                                            }
                                        }
                                        let read_aloud_enabled =
                                            self.plugins.is_loaded("read-aloud");
                                        if read_aloud_enabled {
                                            let (speaker_rect, speaker) = {
                                                ui.allocate_exact_size(
                                                    egui::Vec2::splat(theme::space::CONTROL),
                                                    egui::Sense::click(),
                                                )
                                            };
                                            if speaker.hovered() {
                                                crate::read_aloud_service::warm_up();
                                            }
                                            theme::control_feedback(ui, &speaker);
                                            let speaker_color = if speaker.hovered() {
                                                ui.visuals().text_color()
                                            } else {
                                                ui.visuals().weak_text_color()
                                            };
                                            crate::read_aloud_service::paint_speaker(
                                                ui.painter(),
                                                egui::Rect::from_center_size(
                                                    speaker_rect.center(),
                                                    egui::Vec2::splat(theme::space::ICON),
                                                ),
                                                speaker_color,
                                            );
                                            if read_aloud_enabled {
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    "read-aloud-toolbar",
                                                    speaker_rect,
                                                );
                                            }
                                            let speaker = speaker.on_hover_text(
                                                "Read selection or note aloud · Ctrl+Shift+R",
                                            );
                                            if read_aloud_enabled && speaker.clicked() {
                                                self.read_aloud(ui.ctx(), true);
                                            }
                                            if read_aloud_enabled {
                                                self.plugin_menu_action(&speaker, "read-aloud");
                                            }
                                        }
                                    }
                                    let available = ui.available_width();
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(available.max(0.0), theme::space::CONTROL),
                                        Layout::left_to_right(Align::Center)
                                            .with_main_align(Align::Center),
                                        |ui| {
                                            let (rect, _) = ui.allocate_exact_size(
                                                egui::vec2(
                                                    available.max(0.0),
                                                    theme::space::CONTROL,
                                                ),
                                                egui::Sense::hover(),
                                            );
                                            let galley = egui::WidgetText::from(
                                                RichText::new(path).size(13.0).weak(),
                                            )
                                            .into_galley(
                                                ui,
                                                Some(egui::TextWrapMode::Truncate),
                                                rect.width(),
                                                FontId::proportional(13.0),
                                            );
                                            let position = rect.center() - galley.size() / 2.0;
                                            ui.painter().galley(
                                                position,
                                                galley,
                                                ui.visuals().weak_text_color(),
                                            );
                                        },
                                    );
                                });
                            },
                        );
                    });
                self.document_view(ui);
                if let Some((resize_id, resize_rect)) = local_graph_resize {
                    ui.interact_opt(
                        resize_rect,
                        resize_id,
                        egui::Sense::click_and_drag(),
                        egui::InteractOptions { move_to_top: true },
                    );
                }
            });
    }

    fn toggle_dictation(&mut self) {
        if crate::dictation_service::finish(self.ctx.clone()) {
            return;
        }
        if crate::dictation_service::transcribing() {
            self.error = Some("Transcription is still in progress.".into());
            return;
        }
        use rustidian::voice_account::{DictationBackend, Engine, VoiceChoice, choose_engine};
        let preferred = if self.voice.dictation_backend == DictationBackend::OpenRouter {
            Engine::OpenRouter
        } else {
            Engine::Local
        };
        let transcriber = match choose_engine(
            preferred,
            crate::dictation_service::available(),
            self.voice.selected_account().is_some(),
        ) {
            VoiceChoice::Setup => {
                self.open_voice_setup();
                return;
            }
            VoiceChoice::OfferHosted => {
                self.offer_voice_fallback(VoiceFallback::Dictation);
                return;
            }
            VoiceChoice::Local => {
                crate::dictation_service::Transcriber::WhisperType(self.voice.dictation_backend)
            }
            VoiceChoice::Hosted => {
                match self.voice.route(rustidian::voice_account::Stores::app()) {
                    Ok(route) => crate::dictation_service::Transcriber::OpenRouter {
                        route,
                        model: self.voice.transcription_model.clone(),
                    },
                    Err(error) => {
                        self.error = Some(error);
                        return;
                    }
                }
            }
        };
        let reading = self.view() == View::Read;
        if reading {
            self.set_view(View::Live);
        }
        let tab = &self.tabs[self.active];
        let selection = if reading {
            Some(self.editor.caret_at_end(tab))
        } else {
            self.editor.dictation_selection(tab)
        };
        let Some(selection) = selection else {
            self.error = Some("Place the cursor in the editor before dictating.".into());
            return;
        };
        let target = DictationTarget {
            tab: tab.id(),
            path: tab.document.path.clone(),
            source: tab.document.text.clone(),
            selection,
        };
        match crate::dictation_service::start(transcriber) {
            Ok(()) => {
                self.dictation_target = Some(target);
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn open_voice_setup(&mut self) {
        self.ask(Dialog::Settings);
        self.settings_page = settings_ui::Page::ReadAloud;
        self.dialog_focus = false;
        self.voice_form.setup = true;
        self.voice_form.focus_key = true;
    }

    fn offer_voice_fallback(&mut self, fallback: VoiceFallback) {
        self.error = Some(fallback.message().into());
        self.voice_fallback = Some(fallback);
        self.ctx.request_repaint();
    }

    fn use_hosted_voice(&mut self, fallback: VoiceFallback) {
        let mut next = self.voice.clone();
        match &fallback {
            VoiceFallback::Dictation => {
                next.dictation_backend = rustidian::voice_account::DictationBackend::OpenRouter;
            }
            VoiceFallback::Speech(_) => {
                next.engine = rustidian::voice_account::Engine::OpenRouter;
            }
        }
        let result = rustidian::voice_account::state_base()
            .ok_or_else(|| "No voice settings folder is available.".to_string())
            .and_then(|base| next.save(&base));
        self.voice_fallback = None;
        match result {
            Ok(()) => {
                self.voice = next;
                self.error = None;
                match fallback {
                    VoiceFallback::Dictation => self.toggle_dictation(),
                    VoiceFallback::Speech(chunks) => {
                        crate::read_aloud_service::speak(&self.ctx, chunks)
                    }
                }
            }
            Err(error) => {
                self.reload_voice_on_conflict(&error);
                self.error = Some(format!(
                    "OpenRouter was not selected; the previous voice choice is unchanged: {error}"
                ));
            }
        }
    }

    fn document_view(&mut self, ui: &mut egui::Ui) {
        let view = self.view();
        if view == View::Graph {
            return;
        }
        if self.active >= self.tabs.len() {
            return;
        }
        let current = &mut self.tabs[self.active];
        if current.document.loading().is_some() {
            current.document.request_contents(ui.ctx());
            current.document.finish_loading();
            if current.document.loading().is_none()
                && self
                    .vault
                    .as_ref()
                    .is_some_and(|vault| vault.busy_notes().contains(&current.document.path))
            {
                // Unlocking a file need not emit a filesystem event. Coalesce
                // this with any pending refresh instead of waiting for a save.
                self.refresh_required = true;
                self.refresh_due = Some(Instant::now());
                ui.ctx().request_repaint();
            }
            if current.document.path.is_absolute()
                && let Some(Err(error)) = current
                    .document
                    .loading()
                    .and_then(|load| load.result.get())
            {
                self.error = Some(error.clone());
                self.close_tab(self.active);
                return;
            }
        }
        if current.document.loading().is_none()
            && let Some(target) = current.destination.take()
        {
            match target {
                Destination::Heading(heading) => self.jump_to_anchor(&heading),
                Destination::Mention(mention) => self.reveal_mention(mention),
            }
        }
        let drawing_root = self
            .vault
            .as_ref()
            .map_or_else(|| Path::new("."), |vault| vault.root.as_path());
        let (before, after) = self.tabs.split_at_mut(self.active);
        let (tab, after) = after.split_first_mut().expect("active tab was checked");
        let open_notes: Vec<_> = before
            .iter()
            .chain(after.iter())
            .filter(|tab| tab.document.loading().is_none())
            .map(|tab| (tab.document.path.as_path(), tab.document.text.as_str()))
            .collect();
        if tab.document.is_image() {
            self.pending_anchor = None;
            if let Some(vault) = &self.vault {
                crate::image_view::show(
                    ui,
                    &vault.root.join(&tab.document.path),
                    ui.scope_id().with(("image", tab.id(), &tab.document.path)),
                    tab.image_scale,
                );
            }
            return;
        }
        if let Some(Err(error)) = tab.document.loading().and_then(|load| load.result.get()) {
            ui.label(format!("Cannot open this file. {error}"));
            let retry = ui.button("Retry");
            crate::ui_probe::record(ui.ctx(), "retry-file", retry.rect);
            if retry.clicked()
                && let Some(vault) = &self.vault
            {
                match vault.deferred_tab(&tab.document.path) {
                    Ok(document) => {
                        tab.document = document;
                        self.focus_editor();
                    }
                    Err(error) => self.error = Some(error),
                }
            }
            return;
        }
        if crate::paged_ui::show(ui, tab) {
            self.pending_anchor = None;
            if tab.document.loading().is_none() {
                self.editor.focus = false;
            }
            return;
        }
        let document_key = (tab.id(), tab.document.path.clone());
        match self
            .plugins
            .render_document(ui, &document_key, &mut tab.document, drawing_root)
        {
            crate::plugins::DocumentRender::Handled { changed } => {
                if changed {
                    tab.edited();
                }
                return;
            }
            crate::plugins::DocumentRender::Fallthrough => {}
            crate::plugins::DocumentRender::NotHandled => {}
        }
        let id = ui
            .scope_id()
            .with(("note-editor", tab.id(), tab.editor_path()));
        if let Some(vault) = &self.vault {
            self.deletions.observe(ui.ctx(), &vault.root, tab, id);
            let shared =
                crate::editor_ui::document_history(ui.ctx(), &vault.root, &tab.document.path);
            let mut state =
                egui::widgets::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            state.share_undoer_with(&shared);
            self.plugins
                .dispatch(&crate::plugins::PluginEvent::NoteContext {
                    path: &tab.document.path,
                    text: &tab.document.text,
                    cursor: state.cursor.char_range(),
                });
            crate::table_layout::replay_input(ui.ctx(), &tab.document.path);
            let history_key =
                ui.input(|input| input.key_pressed(Key::Z) || input.key_pressed(Key::Y));
            let shortcuts = history_key
                && self.dialog.is_none()
                && self.pending.is_none()
                && !self.open_picker.active()
                && !self.vault_manager.open
                && !self.workspace_manager.open
                && !self.recovery_manager.active()
                && !self.file_move.active()
                && ui.is_enabled()
                && ui.memory(|memory| memory.allows_interaction(ui.layer_id()))
                && (self.editor.has_focus(ui.ctx(), id)
                    || crate::table_layout::has_focus(ui.ctx(), &tab.document.path)
                    || view == View::Read && !ui.ctx().egui_wants_keyboard_input());
            while crate::table_layout::history(
                ui.ctx(),
                &tab.document.path,
                &tab.document.text,
                &mut state,
                shortcuts,
            ) {}
            if view == View::Read && shortcuts {
                let request = ui.input_mut(|input| {
                    if input.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z)
                        || input.consume_key(egui::Modifiers::COMMAND, Key::Y)
                    {
                        Some(true)
                    } else if input.consume_key(egui::Modifiers::COMMAND, Key::Z) {
                        Some(false)
                    } else {
                        None
                    }
                });
                if let Some(redo) = request {
                    let mut history = state.undoer();
                    let current = (
                        state.cursor.char_range().unwrap_or_default(),
                        tab.document.text.clone(),
                    );
                    let restored = if redo {
                        history.redo(&current)
                    } else {
                        history.undo(&current)
                    }
                    .cloned();
                    if let Some((cursor, text)) = restored {
                        tab.document.text = text;
                        state.cursor.set_char_range(Some(cursor));
                        tab.edited();
                        ui.ctx().request_repaint();
                    }
                    state.set_undoer(history);
                }
            }
            state.store(ui.ctx(), id);
        }
        crate::editor_ui::find_bar(ui, &mut self.find, tab, id);
        if view == View::Read
            && self.palette == theme::palette::Palette::Custom
            && !self.find.open
            && self.pending_anchor.is_none()
            && !crate::read_aloud_service::player_visible()
        {
            let blocked = self.dialog.is_some()
                || self.pending.is_some()
                || !ui.is_enabled()
                || !ui.memory(|m| m.allows_interaction(ui.layer_id()));
            if let Some(target) = self.css_reader.show(
                ui,
                tab,
                self.editor_preferences.inline_title,
                self.document_font_size,
                blocked,
            ) {
                if let Some(target) = target
                    && let Some(path) = self
                        .vault
                        .as_ref()
                        .and_then(|v| v.resolve(&tab.document.path, &target))
                    && !path.is_absolute()
                    && rustidian::vault::is_markdown(&path)
                {
                    self.open_note(&path);
                    self.jump_to_link_fragment(&target);
                }
                return;
            }
        } else {
            self.css_reader.stop();
        }
        let mut follow = None;
        let anchor = self.pending_anchor.take();
        let mut add_property = false;
        let mut renamed_title = None;
        let title = tab.document.title();
        let mut area = ScrollArea::vertical()
            .id_salt(("document", tab.id(), tab.editor_path()))
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .auto_shrink([true, false]);
        // A tab restored from the last session returns to where it was read, once.
        if let Some(offset) = tab.restore_scroll.take() {
            area = area.vertical_scroll_offset(offset);
        }
        // Edge auto-scroll computed after last frame's output applies here, so
        // one frame of pause never resets the position mid-drag.
        if let Some(offset) = self.selection_scroll.take() {
            area = area.vertical_scroll_offset(offset);
        }
        if crate::read_aloud_service::player_visible() {
            area = area.max_height(
                (ui.available_height() - crate::read_aloud_service::PLAYER_STRIP).max(0.0),
            );
        }
        let home_pressed = ui.input(|input| {
            input.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: Key::Home,
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.command
                )
            })
        });
        if home_pressed && ui.memory(|memory| memory.has_focus(id)) {
            area = area.vertical_scroll_offset(0.0);
        }
        let scroll_id =
            ui.make_persistent_id(egui::IdSalt::new(("document", tab.id(), tab.editor_path())));
        let scroll = self.page_pan.scroll_area(scroll_id, area).show(ui, |ui| {
            theme::document_style(ui, self.document_font_size);
            let width = ui.available_width();
            ui.set_min_width(width);
            let document_layout =
                theme::document_layout(ui, width, self.editor_preferences.readable_line_length);
            let content_width = document_layout.width;
            crate::ui_probe::metric(ui.ctx(), "document-content-width", content_width);
            let margin = document_layout.margin;
            if view == View::Split {
                ui.columns(2, |columns| {
                    follow = self.editor.show(
                        &mut columns[0],
                        tab,
                        id,
                        &mut self.find,
                        &mut self.files,
                        self.vault.as_mut(),
                        &open_notes,
                    );
                    let preview_find = self.find.open.then(|| preview::FindState {
                        query: self.find.query(),
                        selected: self.find.selected(),
                        scroll_to_selected: false,
                    });
                    let preview_link = preview::show_with_find(
                        &mut columns[1],
                        &mut self.cache,
                        tab,
                        anchor.as_deref(),
                        self.vault.as_ref(),
                        preview_find,
                    );
                    follow = follow.take().or(preview_link);
                });
            } else {
                ui.horizontal_top(|ui| {
                    ui.add_space(margin);
                    ui.allocate_ui_with_layout(
                        egui::vec2(content_width, 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(content_width);
                            ui.add_space(document_layout.top);
                            if self.editor_preferences.inline_title {
                                let name = self.title.show(ui, &tab.document.path, &title);
                                let enter = self.title.take_body_focus();
                                if let Some(name) = name {
                                    renamed_title = Some((tab.document.path.clone(), name, enter));
                                }
                                if enter {
                                    self.editor.focus = true;
                                }
                            }
                            if self.editor_preferences.inline_title {
                                ui.add_space(16.218); // obsidian metric: inline title gap
                            }
                            if matches!(view, View::Live | View::Read) {
                                let properties = crate::editor_ui::slow(
                                    "properties",
                                    tab.document.text.len(),
                                    || self.properties.show(ui, tab),
                                );
                                add_property = properties.add;
                                follow = follow.take().or(properties.follow);
                            }
                            if view == View::Read {
                                let scroll_to_selected = self.find.take_scroll_to_match().is_some();
                                let find_state = self.find.open.then(|| preview::FindState {
                                    query: self.find.query(),
                                    selected: self.find.selected(),
                                    scroll_to_selected,
                                });
                                follow = follow.take().or(preview::show_with_find(
                                    ui,
                                    &mut self.cache,
                                    tab,
                                    anchor.as_deref(),
                                    self.vault.as_ref(),
                                    find_state,
                                ));
                            } else {
                                let bytes = tab.document.text.len();
                                follow = follow.take().or(crate::editor_ui::slow(
                                    "editor show",
                                    bytes,
                                    || {
                                        self.editor.show(
                                            ui,
                                            tab,
                                            id,
                                            &mut self.find,
                                            &mut self.files,
                                            self.vault.as_mut(),
                                            &open_notes,
                                        )
                                    },
                                ));
                            }
                            ui.add_space(ui.available_height().max(80.0));
                        },
                    );
                });
            }
        });
        crate::ui_probe::record(ui.ctx(), "document-viewport", scroll.inner_rect);
        let previous_speed = self.voice.speed;
        if crate::read_aloud_service::player_bar(ui.ctx(), scroll.inner_rect, &mut self.voice.speed)
        {
            let result = rustidian::voice_account::state_base()
                .ok_or_else(|| "No voice settings folder is available.".to_string())
                .and_then(|base| self.voice.save(&base));
            if let Err(error) = result {
                if !voice_ui::reload_voice_settings_on_conflict(&mut self.voice, &error) {
                    self.voice.speed = previous_speed;
                }
                crate::read_aloud_service::set_speed(self.voice.speed);
                self.error = Some(format!("Voice speed was not saved: {error}. Try again."));
            }
        }
        self.page_pan.viewport(&scroll);
        // egui's TextEdit never scrolls the viewport for a selection drag
        // (emilk/egui#7251), so a drag held at or past the top/bottom edge keeps
        // the scroll running per frame until release.
        if crate::editor_ui::selection_dragging(ui.ctx(), id)
            && let Some(pointer) = ui.ctx().input(|input| input.pointer.interact_pos())
        {
            let delta = rustidian::editor::edge_scroll(
                scroll.inner_rect.top(),
                scroll.inner_rect.bottom(),
                pointer.y,
                ui.ctx().input(|input| input.stable_dt),
            );
            if delta != 0.0 {
                let maximum = (scroll.content_size.y - scroll.inner_rect.height()).max(0.0);
                let current = scroll.state.clamped_offset().y;
                let next = (current + delta).clamp(0.0, maximum);
                // Repaint only while the viewport actually moves: at either scroll
                // end the drag is inert, and a repaint flood here starves the very
                // selection gestures that never leave the edge band.
                if next != current {
                    self.selection_scroll = Some(next);
                    ui.ctx().request_repaint();
                }
            }
        }
        crate::ui_probe::metric(
            ui.ctx(),
            "document-scroll-y",
            scroll.state.clamped_offset().y,
        );
        // Remembered for the session file, so a restart returns to this spot.
        tab.scroll_y = scroll.state.clamped_offset().y;
        if let Some((source, name, enter)) = renamed_title {
            if name.is_empty() || name.contains(['/', '\\']) || matches!(name.as_str(), "." | "..")
            {
                self.error = Some("Enter a file name without folder separators.".into());
                self.title.reject();
            } else {
                let extension = source
                    .extension()
                    .and_then(|value| value.to_str())
                    .unwrap_or("md");
                let target = source.with_file_name(format!("{name}.{extension}"));
                self.rename(source, target, rename::Origin::Title { enter });
            }
        }
        if add_property {
            self.ask(Dialog::AddProperty);
        }
        if let Some(request) = self.editor.block_completion.take()
            && let Err(error) = self.complete_block_link(ui.ctx(), request)
        {
            self.error = Some(error);
            self.focus_editor();
        }
        for action in std::mem::take(&mut self.editor.embed_actions) {
            self.apply_preview_action(ui.ctx(), Some(action));
        }
        if let Some(target) = follow {
            self.follow_link(&target);
        }
    }

    fn complete_block_link(
        &mut self,
        ctx: &egui::Context,
        request: crate::editor_ui::BlockCompletion,
    ) -> Result<(), String> {
        if self.autosave.any_busy() {
            let ctx = ctx.clone();
            self.defer_saves(self.tab_ids(), false, None, false, move |app| {
                if let Err(error) = app.complete_block_link(&ctx, request) {
                    app.error = Some(error);
                }
            });
            return Ok(());
        }
        self.settle_saves();
        let source_index = self
            .tabs
            .iter()
            .position(|tab| tab.id() == request.tab)
            .ok_or("The source tab is no longer open.")?;
        let source = self.tabs[source_index].document.clone();
        let query = format!("[[{}", request.completion.query);
        let typed = source
            .text
            .get(request.completion.range.clone())
            .ok_or("The link changed. Choose the block again.")?;
        if typed != query && typed != format!("{query}]]") {
            return Err("The link changed. Choose the block again.".into());
        }
        let target_indices: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(index, tab)| (tab.document.path == request.path).then_some(index))
            .collect();
        let target = if let Some(&index) = target_indices.first() {
            self.tabs[index].document.clone()
        } else {
            self.vault
                .as_ref()
                .ok_or("No vault is open.")?
                .read(&request.path)?
        };
        if target.text.get(request.block.range.clone()) != Some(request.block.text.as_str())
            || target_indices
                .iter()
                .any(|&index| self.tabs[index].document.text != target.text)
            || self
                .tabs
                .iter()
                .any(|tab| tab.document.path == source.path && tab.document.text != source.text)
        {
            return Err("The block or an open draft changed. Choose the block again; nothing was overwritten.".into());
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let mut id = format!("r{stamp:x}");
        while rustidian::structure::find_anchor(&target.text, &format!("^{id}")).is_some() {
            id.push('a');
        }
        let (position, insertion) = request.block.id_edit(&id);
        let mut changed = target.clone();
        if position > changed.text.len() || !changed.text.is_char_boundary(position) {
            return Err("The block changed. Choose it again.".into());
        }
        changed.text.insert_str(position, &insertion);
        let mut completion = request.completion;
        let destination = format!("{}{id}", request.prefix);
        let mut caret = None;
        if source.path == target.path {
            if position <= completion.range.start {
                completion.range.start += insertion.len();
                completion.range.end += insertion.len();
            }
            caret = Some(rustidian::editor::complete_link(
                &mut changed.text,
                &completion,
                &destination,
            ));
        }
        let root = self.vault.as_ref().ok_or("No vault is open.")?.root.clone();
        let source_id = self.tabs[source_index].id();
        let ctx = ctx.clone();
        // A failed target write leaves both drafts and the link untouched.
        self.write_document(changed, move |app, result| {
            let changed = match result { Ok(changed) => changed, Err(error) => { app.error = Some(error); return; } };
            if app.tabs.iter().any(|tab| (tab.document.path == source.path && tab.document.text != source.text)
                || (tab.document.path == target.path && tab.document.text != target.text)) {
                app.error = Some("The draft changed while saving the block. The new block ID is on disk; choose the block again to insert its link.".into());
                return;
            }
            crate::editor_ui::record_document_edit(&ctx, &root, &target, &changed);
            for tab in &mut app.tabs {
                if tab.document.path == target.path { tab.replace(changed.clone()); }
            }
            if source.path != target.path {
                let mut after = source.clone();
                caret = Some(rustidian::editor::complete_link(&mut after.text, &completion, &destination));
                crate::editor_ui::record_document_edit(&ctx, &root, &source, &after);
                for tab in &mut app.tabs {
                    if tab.document.path == source.path { tab.document.text.clone_from(&after.text); tab.edited(); }
                }
            }
            app.editor.jump = caret;
            if let Some(index) = app.tabs.iter().position(|tab| tab.id() == source_id) { app.active = index; }
            app.focus_editor();
            app.refresh_file_views();
            app.error = None;
            app.status = "Block reference inserted".into();
        });
        Ok(())
    }

    fn tab_strip(&mut self, ui: &mut egui::Ui) {
        crate::ui_probe::metric(ui.ctx(), "tab-count", self.tabs.len() as f32);
        let mut close = None;
        let mut close_others = None;
        let mut close_right = None;
        let mut pin = None;
        let mut moved = None;
        let strip = egui::Frame::NONE
            .fill(ui.visuals().panel_fill)
            .inner_margin(theme::space::margin(theme::space::S, 0.0))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing = egui::vec2(theme::space::XS, 0.0);
                ui.horizontal(|ui| {
                    let labels: Vec<String> = self
                        .tabs
                        .iter()
                        .map(|tab| {
                            format!(
                                "{}{}",
                                tab.title(),
                                if tab.document.dirty() { " •" } else { "" }
                            )
                        })
                        .collect();
                    let panel_width = if self.plugins.is_loaded(crate::plugins::SIDEBAR.id) {
                        theme::space::CONTROL + theme::space::XS
                    } else {
                        0.0
                    };
                    let available_for_tabs = (ui.available_width() - 108.0 - panel_width).max(80.0);
                    let natural: Vec<f32> = ui.fonts_mut(|fonts| {
                        labels
                            .iter()
                            .map(|label| {
                                fonts
                                    .layout_no_wrap(
                                        label.clone(),
                                        FontId::proportional(13.0),
                                        Color32::WHITE,
                                    )
                                    .size()
                                    .x
                                    + 48.0
                            })
                            .collect()
                    });
                    let widths = rustidian::tab::tab_widths(&natural, available_for_tabs, 4.0);
                    // With no tabs the strip takes no room, so New tab sits at the left as in Obsidian.
                    let width = if self.tabs.is_empty() {
                        0.0
                    } else {
                        (widths.iter().sum::<f32>() + 4.0 * (widths.len().saturating_sub(1) as f32))
                            .min(available_for_tabs)
                    };
                    let selected = self.tabs.get(self.active);
                    let reveal_key = (
                        selected.map_or(0, Tab::id),
                        selected.map(|tab| tab.document.path.clone()),
                        self.tabs.len(),
                        width.to_bits(),
                    );
                    let state_id = ui.scope_id().with("tab-reveal");
                    let reveal_active = ui.data_mut(|data| {
                        let changed = data
                            .get_temp::<(u64, Option<PathBuf>, usize, u32)>(state_id)
                            .as_ref()
                            != Some(&reveal_key);
                        data.insert_temp(state_id, reveal_key);
                        changed
                    });
                    ui.allocate_ui_with_layout(
                        egui::vec2(width, theme::space::CONTROL + 2.0 * theme::space::XS),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_min_size(egui::vec2(
                                width,
                                theme::space::CONTROL + 2.0 * theme::space::XS,
                            ));
                            ScrollArea::horizontal()
                                .id_salt("tab-strip")
                                .max_height(40.0)
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysHidden,
                                )
                                .show(ui, |ui| {
                                    ui.add_space(theme::space::S);
                                    ui.horizontal(|ui| {
                                        let mut previous_highlighted = true;
                                        for (index, tab) in self.tabs.iter().enumerate() {
                                            let tab_width = widths[index];
                                            let (_, rect) =
                                                ui.allocate_space(egui::vec2(tab_width, 33.0));
                                            let response = ui.interact(
                                                rect,
                                                ui.scope_id().with(("tab", tab.id())),
                                                egui::Sense::click_and_drag(),
                                            );
                                            if response.dragged_by(egui::PointerButton::Primary) {
                                                response.dnd_set_drag_payload(DraggedTab(tab.id()));
                                            }
                                            if response
                                                .drag_started_by(egui::PointerButton::Primary)
                                            {
                                                self.active = index;
                                                self.editor.focus = false;
                                                response.request_focus();
                                            }
                                            response.widget_info(|| {
                                                egui::WidgetInfo::selected(
                                                    egui::Role::Tab,
                                                    ui.is_enabled(),
                                                    index == self.active,
                                                    tab.title(),
                                                )
                                            });
                                            let active = index == self.active;
                                            let highlighted = active || response.hovered();
                                            if index > 0 && !previous_highlighted && !highlighted {
                                                ui.painter().line_segment(
                                                    [
                                                        egui::pos2(
                                                            rect.left() - 2.0,
                                                            rect.top() + 8.0,
                                                        ),
                                                        egui::pos2(
                                                            rect.left() - 2.0,
                                                            rect.bottom() - 8.0,
                                                        ),
                                                    ],
                                                    Stroke::new(
                                                        1.0,
                                                        ui.visuals()
                                                            .weak_text_color()
                                                            .gamma_multiply(0.18),
                                                    ),
                                                );
                                            }
                                            previous_highlighted = highlighted;
                                            let show_close = tab.pinned
                                                || active
                                                || ui.rect_contains_pointer(rect);
                                            if active
                                                && reveal_active
                                                && !egui::DragAndDrop::has_payload_of_type::<
                                                    DraggedTab,
                                                >(
                                                    ui.ctx()
                                                )
                                            {
                                                ui.scroll_to_rect_animation(
                                                    rect,
                                                    Some(Align::Center),
                                                    egui::style::ScrollAnimation::none(),
                                                );
                                            }
                                            if rect.intersects(ui.clip_rect()) {
                                                let probe_path =
                                                    tab.document.path.display().to_string();
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    format!("tab:{probe_path}"),
                                                    rect.intersect(ui.clip_rect()),
                                                );
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    format!("tab-full:{probe_path}"),
                                                    rect,
                                                );
                                            }
                                            if active || response.hovered() {
                                                ui.painter().rect_filled(
                                                    rect,
                                                    6,
                                                    if active {
                                                        ui.visuals().window_fill
                                                    } else {
                                                        ui.visuals().widgets.hovered.weak_bg_fill
                                                    },
                                                );
                                            }
                                            let label = &labels[index];
                                            let galley = egui::WidgetText::from(
                                                RichText::new(label).size(13.0),
                                            )
                                            .into_galley(
                                                ui,
                                                Some(egui::TextWrapMode::Truncate),
                                                (tab_width - if show_close { 46.0 } else { 20.0 })
                                                    .max(1.0),
                                                FontId::proportional(13.0),
                                            );
                                            ui.painter().galley(
                                                egui::pos2(
                                                    rect.left() + 10.0,
                                                    rect.center().y - galley.size().y / 2.0,
                                                ),
                                                galley,
                                                ui.visuals().text_color(),
                                            );
                                            let cross = egui::Rect::from_center_size(
                                                rect.right_center() - egui::vec2(16.0, 0.0),
                                                egui::vec2(24.0, 26.0),
                                            );
                                            let closing = ui
                                                .interact(
                                                    cross,
                                                    ui.scope_id().with(("close-tab", tab.id())),
                                                    egui::Sense::click(),
                                                )
                                                .on_hover_text(if tab.pinned {
                                                    "Unpin"
                                                } else {
                                                    "Close tab · Ctrl+W"
                                                });
                                            if show_close {
                                                theme::control_feedback(ui, &closing);
                                                theme::icon_image(
                                                    if tab.pinned {
                                                        Icon::Pin
                                                    } else {
                                                        Icon::Close
                                                    },
                                                    if closing.hovered() {
                                                        ui.visuals().text_color()
                                                    } else if tab.pinned {
                                                        theme::accent(ui)
                                                    } else {
                                                        ui.visuals().weak_text_color()
                                                    },
                                                )
                                                .fit_to_exact_size(egui::vec2(12.0, 12.0))
                                                .paint_at(
                                                    ui,
                                                    egui::Rect::from_center_size(
                                                        cross.center(),
                                                        egui::vec2(12.0, 12.0),
                                                    ),
                                                );
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    format!(
                                                        "{}:{}",
                                                        if tab.pinned {
                                                            "unpin-tab"
                                                        } else {
                                                            "close-tab"
                                                        },
                                                        tab.document.path.display()
                                                    ),
                                                    cross,
                                                );
                                            }
                                            let action = tab_pointer_action(
                                                closing.clicked(),
                                                response.clicked_by(egui::PointerButton::Middle)
                                                    || closing
                                                        .clicked_by(egui::PointerButton::Middle),
                                                response.clicked(),
                                                tab.pinned,
                                            );
                                            match action {
                                                TabPointerAction::Unpin => pin = Some(index),
                                                TabPointerAction::Close => close = Some(index),
                                                TabPointerAction::Activate => {
                                                    self.active = index;
                                                    self.editor.focus = false;
                                                    response.request_focus();
                                                }
                                                TabPointerAction::None => {}
                                            }
                                            if response.has_focus() {
                                                ui.memory_mut(|memory| {
                                                    memory.set_focus_lock_filter(
                                                        response.id,
                                                        egui::EventFilter {
                                                            horizontal_arrows: true,
                                                            ..Default::default()
                                                        },
                                                    );
                                                });
                                                let target = ui.input_mut(|input| {
                                                    if input.consume_key(
                                                        egui::Modifiers::NONE,
                                                        Key::ArrowLeft,
                                                    ) {
                                                        Some(
                                                            (index + self.tabs.len() - 1)
                                                                % self.tabs.len(),
                                                        )
                                                    } else if input.consume_key(
                                                        egui::Modifiers::NONE,
                                                        Key::ArrowRight,
                                                    ) {
                                                        Some((index + 1) % self.tabs.len())
                                                    } else if input.consume_key(
                                                        egui::Modifiers::NONE,
                                                        Key::Home,
                                                    ) {
                                                        Some(0)
                                                    } else if input.consume_key(
                                                        egui::Modifiers::NONE,
                                                        Key::End,
                                                    ) {
                                                        Some(self.tabs.len() - 1)
                                                    } else {
                                                        None
                                                    }
                                                });
                                                if let Some(target) = target {
                                                    self.active = target;
                                                    self.editor.focus = false;
                                                    ui.memory_mut(|memory| {
                                                        memory.request_focus(
                                                            ui.scope_id().with((
                                                                "tab",
                                                                self.tabs[target].id(),
                                                            )),
                                                        )
                                                    });
                                                    ui.ctx().request_repaint();
                                                }
                                            }
                                            // The note's full path; a blank tab has none to copy.
                                            let copy_target = if tab.document.is_blank() {
                                                None
                                            } else {
                                                self.vault.as_ref().map(|vault| {
                                                    vault.root.join(&tab.document.path)
                                                })
                                            };
                                            response.context_menu(|ui| {
                                                theme::menu_style(ui);
                                                let action =
                                                    theme::menu_item(ui, Icon::Close, "Close");
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    "tab-menu-close",
                                                    action.rect,
                                                );
                                                if action.clicked() {
                                                    close = Some(index);
                                                    ui.close();
                                                }
                                                let action = ui
                                                    .add_enabled_ui(
                                                        !rustidian::tab::other_tab_indices(
                                                            &self.tabs,
                                                            tab.id(),
                                                        )
                                                        .is_empty(),
                                                        |ui| {
                                                            theme::menu_item(
                                                                ui,
                                                                Icon::Close,
                                                                "Close others",
                                                            )
                                                        },
                                                    )
                                                    .inner;
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    "tab-menu-close-others",
                                                    action.rect,
                                                );
                                                if action.clicked() {
                                                    close_others = Some(tab.id());
                                                    ui.close();
                                                }
                                                let action = ui
                                                    .add_enabled_ui(
                                                        !rustidian::tab::right_tab_indices(
                                                            &self.tabs,
                                                            tab.id(),
                                                        )
                                                        .is_empty(),
                                                        |ui| {
                                                            theme::menu_item(
                                                                ui,
                                                                Icon::Close,
                                                                "Close tabs to the right",
                                                            )
                                                        },
                                                    )
                                                    .inner;
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    "tab-menu-close-right",
                                                    action.rect,
                                                );
                                                if action.clicked() {
                                                    close_right = Some(tab.id());
                                                    ui.close();
                                                }
                                                ui.separator();
                                                let action = theme::menu_item(
                                                    ui,
                                                    Icon::Pin,
                                                    if tab.pinned { "Unpin" } else { "Pin" },
                                                );
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    "tab-menu-pin",
                                                    action.rect,
                                                );
                                                if action.clicked() {
                                                    pin = Some(index);
                                                    ui.close();
                                                }
                                                ui.separator();
                                                let action = ui
                                                    .add_enabled_ui(copy_target.is_some(), |ui| {
                                                        theme::menu_item(
                                                            ui,
                                                            Icon::Copy,
                                                            "Copy path",
                                                        )
                                                    })
                                                    .inner;
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    "tab-menu-copy-path",
                                                    action.rect,
                                                );
                                                if action.clicked() {
                                                    if let Some(path) = &copy_target {
                                                        ui.ctx()
                                                            .copy_text(path.display().to_string());
                                                    }
                                                    ui.close();
                                                }
                                                let action = ui
                                                    .add_enabled_ui(copy_target.is_some(), |ui| {
                                                        theme::menu_item(
                                                            ui,
                                                            Icon::Copy,
                                                            "Copy file name",
                                                        )
                                                    })
                                                    .inner;
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    "tab-menu-copy-name",
                                                    action.rect,
                                                );
                                                if action.clicked() {
                                                    if let Some(name) = copy_target
                                                        .as_ref()
                                                        .and_then(|path| path.file_name())
                                                    {
                                                        ui.ctx().copy_text(
                                                            name.to_string_lossy().into_owned(),
                                                        );
                                                    }
                                                    ui.close();
                                                }
                                            });
                                            if response.dnd_hover_payload::<DraggedTab>().is_some()
                                            {
                                                let after = ui
                                                    .input(|input| input.pointer.latest_pos())
                                                    .is_some_and(|pointer| {
                                                        pointer.x > rect.center().x
                                                    });
                                                let x =
                                                    if after { rect.right() } else { rect.left() };
                                                ui.painter().line_segment(
                                                    [
                                                        egui::pos2(x, rect.top() + 3.0),
                                                        egui::pos2(x, rect.bottom() - 3.0),
                                                    ],
                                                    Stroke::new(3.0, theme::accent(ui)),
                                                );
                                                if let Some(payload) =
                                                    response.dnd_release_payload::<DraggedTab>()
                                                {
                                                    moved = Some((
                                                        payload.0,
                                                        index + usize::from(after),
                                                    ));
                                                }
                                            }
                                            if active {
                                                ui.painter().line_segment(
                                                    [rect.left_bottom(), rect.right_bottom()],
                                                    Stroke::new(2.0, theme::interactive(ui)),
                                                );
                                            }
                                        }
                                    });
                                    if egui::DragAndDrop::has_payload_of_type::<DraggedTab>(
                                        ui.ctx(),
                                    ) && let Some(pointer) =
                                        ui.input(|input| input.pointer.latest_pos())
                                    {
                                        let clip = ui.clip_rect();
                                        if (clip.top()..=clip.bottom()).contains(&pointer.y) {
                                            let direction = if pointer.x < clip.left() + 24.0 {
                                                1.0
                                            } else if pointer.x > clip.right() - 24.0 {
                                                -1.0
                                            } else {
                                                0.0
                                            };
                                            if direction != 0.0 {
                                                ui.scroll_with_delta(egui::vec2(
                                                    direction * 12.0,
                                                    0.0,
                                                ));
                                                ui.ctx().request_repaint();
                                            }
                                        }
                                    }
                                });
                        },
                    );
                    let new_tab = icon_button(ui, Icon::NewTab, "New tab · Ctrl+T");
                    crate::ui_probe::record(ui.ctx(), "new-tab", new_tab.rect);
                    if new_tab.clicked() {
                        self.new_tab();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let toggle = icon_button(ui, Icon::SidebarRight, "Toggle right sidebar");
                        crate::ui_probe::record(ui.ctx(), "toggle-right-sidebar", toggle.rect);
                        if toggle.clicked() {
                            self.show_right = !self.show_right;
                        }
                        let panel_specs = self.plugins.panel_specs();
                        for (ordinal, spec) in panel_specs.iter().enumerate() {
                            let tab = (crate::plugins::CORE_PANEL_COUNT + ordinal) as u8;
                            let showing = self.show_right && self.right_tab == tab;
                            let enabled = !spec.requires_vault || self.vault.is_some();
                            let panel = ui
                                .add_enabled_ui(enabled, |ui| {
                                    theme::icon_toggle(ui, spec.icon, spec.action_tooltip, showing)
                                        .on_disabled_hover_text("Open a vault first.")
                                })
                                .inner;
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("toggle-{}", spec.id),
                                panel.rect,
                            );
                            if panel.clicked() {
                                if showing {
                                    self.show_right = false;
                                } else {
                                    self.open_panel(spec.id);
                                }
                            }
                            self.plugin_menu_action(&panel, spec.id);
                        }
                    });
                });
            });
        crate::ui_probe::record(ui.ctx(), "tab-strip-background", strip.response.rect);
        if let Some((id, slot)) = moved
            && let Some(from) = self.tabs.iter().position(|tab| tab.id() == id)
        {
            let to = slot.saturating_sub(usize::from(from < slot));
            if from != to {
                let tab = self.tabs.remove(from);
                self.tabs.insert(to, tab);
                self.active = to;
                self.persist_session();
            }
        }
        if let Some(index) = close {
            self.request_close_tab(index);
        }
        if let Some(keep) = close_others {
            self.request_close_other_tabs_for(keep);
        }
        if let Some(keep) = close_right {
            self.request_close_tabs_to_right(keep);
        }
        if let Some(index) = pin {
            self.toggle_pin(index);
        }
    }

    fn pending_save_ids(&self, pending: &Pending) -> Vec<u64> {
        let indices: Vec<usize> = match pending {
            Pending::CloseTab(id) => self
                .tabs
                .iter()
                .position(|tab| tab.id() == *id)
                .into_iter()
                .collect(),
            Pending::CloseGroup { keep, ids } => {
                rustidian::tab::other_tab_indices(&self.tabs, *keep)
                    .into_iter()
                    .filter(|&index| ids.contains(&self.tabs[index].id()))
                    .collect()
            }
            _ => (0..self.tabs.len()).collect(),
        };
        indices
            .into_iter()
            .filter(|&index| {
                self.tabs[index].document.dirty() || self.autosave.busy(self.tabs[index].id())
            })
            .map(|index| self.tabs[index].id())
            .collect()
    }

    fn save_pending(&mut self, pending: Pending, ctx: &egui::Context) {
        let ids = self.pending_save_ids(&pending);
        for id in &ids {
            self.storage.errors.remove(id);
        }
        let next = pending.clone();
        let wake = ctx.clone();
        if !self.defer_saves(ids, true, None, true, move |app| {
            app.finish_pending_save(next, &wake)
        }) {
            self.finish_pending_save(pending, ctx);
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.rename_job.is_some() {
            egui::Modal::new(egui::Id::unique("main-dialog"))
                .frame(theme::dialog_frame(ctx))
                .show(ctx, |ui| {
                    theme::dialog_style(ui);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Renaming…");
                    });
                    crate::ui_probe::record(ctx, "rename-pending", ui.max_rect());
                });
            return;
        }
        if self.open_picker.active() {
            let kind = self.open_picker.kind();
            if let Some(result) = self.open_picker.poll() {
                match result {
                    Ok(Some(path)) => self.open_system_selection(kind, path),
                    Ok(None) => self.focus_editor(),
                    Err(error) => {
                        self.error = Some(error);
                        self.focus_editor();
                    }
                }
                ctx.request_repaint();
            } else {
                let mut cancel = false;
                let response = egui::Modal::new(egui::Id::unique("system-open-picker"))
                    .frame(theme::dialog_frame(ctx))
                    .show(ctx, |ui| {
                        theme::dialog_style(ui);
                        ui.set_width(400.0);
                        ui.heading(match kind {
                            rustidian::native_picker::Kind::File => "Open file",
                            rustidian::native_picker::Kind::Folder => "Open folder",
                        });
                        ui.label("Choose an existing item in the file browser.");
                        ui.add_space(theme::space::L);
                        let button = ui.button("Cancel");
                        crate::ui_probe::record(ctx, "system-open-cancel", button.rect);
                        crate::ui_probe::record(ctx, "system-open-picker", ui.max_rect());
                        cancel = button.clicked();
                    });
                if cancel || response.should_close() {
                    self.open_picker.cancel();
                    self.focus_editor();
                } else {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
            return;
        }
        if matches!(self.pending, Some(Pending::ConfirmQuit)) {
            if crate::window::quit_dialog(ctx).is_some() {
                self.pending = None;
            }
            if self.pending.is_none() && self.dialog.is_none() && !self.allow_close {
                self.focus_editor();
            }
            return;
        }
        if let Some(pending) = self.pending.clone() {
            let failure = self.pending_save_ids(&pending).into_iter().find_map(|id| {
                self.storage
                    .errors
                    .get(&id)
                    .filter(|(path, _)| {
                        self.tabs
                            .iter()
                            .any(|tab| tab.id() == id && tab.document.path == *path)
                    })
                    .map(|(_, error)| (id, error.clone()))
            });
            let response = egui::Modal::new(egui::Id::unique("unsaved-changes"))
            .frame(theme::dialog_frame(ctx)).show(ctx, |ui| {
                theme::dialog_style(ui);
                ui.set_width(440.0);
                ui.heading("Keep your changes?");
                let conflict = failure.as_ref().is_some_and(|(id, _)| self.storage.conflicts.get(id).is_some_and(|path| self.tabs.iter().any(|tab| tab.id() == *id && tab.document.path == *path)));
                if conflict {
                    ui.label("This note changed on disk. Save your edits to a copy or explicitly overwrite the disk version before continuing.");
                    if let Some((_, error)) = &failure && !error.contains("changed outside Rustidian") {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                } else {
                    ui.label("You have unsaved edits. Save them before continuing, or discard them explicitly.");
                    if let Some((_, error)) = &failure { ui.colored_label(ui.visuals().error_fg_color, error); }
                }
                ui.add_space(theme::space::L);
                if conflict && let Some((id, _)) = &failure {
                        ui.horizontal(|ui| {
                            let busy = self.storage.conflict_writing(*id);
                            let copy = ui.add_enabled(!busy, egui::Button::new("Save copy & continue"));
                            crate::ui_probe::record(ctx, "pending-save-copy", copy.rect);
                            if copy.clicked() { self.resolve_pending_conflict(*id, true); }
                            let overwrite = ui.add_enabled(!busy, egui::Button::new("Overwrite & continue"));
                            crate::ui_probe::record(ctx, "pending-overwrite", overwrite.rect);
                            if overwrite.clicked() { self.resolve_pending_conflict(*id, false); }
                        });
                        if self.storage.conflict_writing(*id) { ui.label("Saving…"); }
                }
                ui.horizontal(|ui| {
                    // A retry still performs the normal external-change check.
                    // Only the explicit Overwrite action can bypass that check.
                    if !conflict || !self.storage.writing() {
                        let save = ui.button(if conflict { "Retry save" } else { "Save & continue" });
                        crate::ui_probe::record(ctx, "pending-save", save.rect);
                        if save.clicked() { self.save_pending(pending.clone(), ctx); }
                    }
                    let discard = ui.button("Discard");
                    crate::ui_probe::record(ctx, "pending-discard", discard.rect);
                    if discard.clicked() { self.cancel_save_actions(); self.storage.requests.clear(); self.pending = None; self.run_pending(pending.clone(), ctx); }
                    let cancel = ui.button("Cancel");
                    crate::ui_probe::record(ctx, "pending-cancel", cancel.rect);
                    if cancel.clicked() { self.cancel_save_actions(); self.pending = None; }
                });
            });
            if response.should_close() {
                self.cancel_save_actions();
                self.pending = None;
            }
            if self.pending.is_none() && self.dialog.is_none() && !self.allow_close {
                self.focus_editor();
            }
            return;
        }
        if self.vault_manager.open {
            let root = self.vault_manager.show(
                ctx,
                self.vault.as_ref().map(|vault| vault.root.as_path()),
                self.opening_unlisted(),
            );
            if let Some(root) = root {
                self.request_vault(root);
            } else if !self.vault_manager.open {
                if self.opening_unlisted() {
                    // The chooser closed while a switch was still uncommitted:
                    // cancel it. A listed vault keeps its background content index.
                    self.loading_root = None;
                    self.vault_listed = false;
                    self.loading = None;
                    self.status = "Ready".into();
                    if self.vault.is_some() {
                        self.open = self.vault_mode.clone();
                    }
                    self.resume_listed_index();
                    self.flush_refresh_pending();
                }
                self.focus_editor();
            }
            return;
        }
        if self.file_move.active() {
            if let Some(action) = self.file_move.show(ctx) {
                match action {
                    crate::file_move_ui::Action::Move {
                        sources,
                        folder,
                        create,
                    } => {
                        if sources.len() == 1
                            && self
                                .vault
                                .as_ref()
                                .is_some_and(|vault| !vault.folders.contains(&sources[0]))
                        {
                            self.move_file(&sources[0], &folder, create);
                        } else {
                            self.move_entries(&sources, &folder, create);
                        }
                    }
                    crate::file_move_ui::Action::Trash {
                        paths,
                        skip_confirmation,
                    } => {
                        if skip_confirmation {
                            self.remember_skip_trash();
                        }
                        self.trash_entries(ctx, &paths);
                    }
                    crate::file_move_ui::Action::Update { updates, always } => {
                        if always {
                            self.always_update_links = true;
                        }
                        self.apply_move_links(updates);
                        if let Err(error) = self.write_session() {
                            self.error = Some(error);
                        }
                    }
                }
            }
            if !self.file_move.active() {
                self.focus_editor();
            }
            return;
        }
        if self.workspace_manager.open {
            let layout = self.workspace_layout();
            if let Some(name) = self.workspace_manager.show(ctx, &layout) {
                self.request_workspace(name);
            } else if !self.workspace_manager.open {
                self.focus_editor();
            }
            return;
        }
        if self.recovery_manager.open {
            if let (Some(vault), Some(recorder)) = (&self.vault, &self.recovery_recorder) {
                if let Some(request) = self.recovery_manager.show(ctx, vault, recorder) {
                    if self.tabs.iter().any(|tab| {
                        tab.document.path == request.expected.path && tab.document.dirty()
                    }) {
                        self.pending = Some(Pending::RestoreSnapshot(Box::new(request)));
                    } else {
                        self.restore_snapshot(request);
                    }
                } else if !self.recovery_manager.active() {
                    self.focus_editor();
                }
            }
            return;
        }
        let Some(dialog) = self.dialog else {
            return;
        };
        // egui's top-modal layer comes from the previous frame. Handle a
        // newly opened dialog's Escape here before its first modal pass.
        if self.dialog_focus
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            self.dialog = None;
            self.template_source = None;
            self.focus_editor();
            return;
        }
        let title = match dialog {
            Dialog::QuickOpen => "Open a file",
            Dialog::NewFolder => "New folder",
            Dialog::SaveCopy => "Save a copy",
            Dialog::OpenVault => "Open vault",
            Dialog::Commands => "Command palette",
            Dialog::RenameNote => "Rename or move",
            Dialog::TrashNote => "Move to Trash?",
            Dialog::AddProperty => "Add property",
            Dialog::BookmarkTitle => "Edit bookmark title",
            Dialog::Settings => "Settings",
            Dialog::InsertTemplate => "Insert template",
        };
        let mut close = false;
        let mut submit = false;
        let submit_enter = ctx.input(|i| {
            i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::Key {
                        key: Key::Enter,
                        pressed: true,
                        ..
                    }
                )
            })
        });
        let open_in_new_tab = ctx.input(|i| i.events.iter().any(|event| matches!(event, egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if modifiers.command)));
        let navigate_down = matches!(
            dialog,
            Dialog::QuickOpen | Dialog::Commands | Dialog::InsertTemplate
        ) && ctx
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown));
        let navigate_up = matches!(
            dialog,
            Dialog::QuickOpen | Dialog::Commands | Dialog::InsertTemplate
        ) && ctx
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowUp));
        let navigate_home = matches!(
            dialog,
            Dialog::QuickOpen | Dialog::Commands | Dialog::InsertTemplate
        ) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Home));
        let navigate_end = matches!(
            dialog,
            Dialog::QuickOpen | Dialog::Commands | Dialog::InsertTemplate
        ) && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::End));
        let navigate_typeahead = |index, count| {
            if navigate_down {
                rustidian::shared_behavior::typeahead_move(
                    index,
                    count,
                    rustidian::shared_behavior::TypeaheadMove::Down,
                )
            } else if navigate_up {
                rustidian::shared_behavior::typeahead_move(
                    index,
                    count,
                    rustidian::shared_behavior::TypeaheadMove::Up,
                )
            } else if navigate_home {
                rustidian::shared_behavior::typeahead_move(
                    index,
                    count,
                    rustidian::shared_behavior::TypeaheadMove::Home,
                )
            } else if navigate_end {
                rustidian::shared_behavior::typeahead_move(
                    index,
                    count,
                    rustidian::shared_behavior::TypeaheadMove::End,
                )
            } else {
                None
            }
        };
        let navigate_moved = navigate_down || navigate_up || navigate_home || navigate_end;
        let mut select = None;
        let mut create_note = false;
        let mut run_command = None;
        let mut recovery_action = None;
        let mut configure_templates = false;
        let modal_id = egui::Id::unique("main-dialog");
        let previous_size = egui::AreaState::load(ctx, modal_id).and_then(|state| state.size);
        let mut modal = egui::Modal::new(modal_id).frame(theme::dialog_frame(ctx));
        if dialog == Dialog::Settings {
            modal = modal.frame(theme::dialog_frame(ctx).inner_margin(0));
        }
        let response = modal.show(ctx, |ui| {
            theme::dialog_style(ui);
            if dialog == Dialog::Settings {
                self.settings_ui(ui, ctx, &mut close, &mut recovery_action);
                return;
            }
            ui.set_width(if matches!(dialog, Dialog::Commands | Dialog::Settings) {
                650.0
            } else {
                500.0
            });
            if dialog != Dialog::Commands {
                close |= theme::dialog_header(ui, title, "Close dialog").clicked();
                ui.add_space(theme::space::S);
            }
            if dialog == Dialog::NewFolder && let Some(parent) = &self.dialog_path {
                let location = if parent.as_os_str().is_empty() {
                    "Vault root".to_owned()
                } else {
                    parent.display().to_string()
                };
                let label = ui.label(RichText::new(format!("Location: {location}")).weak());
                crate::ui_probe::record(ui.ctx(), format!("folder-create-location:{}", parent.display()), label.rect);
            }
            let hint = match dialog {
                Dialog::QuickOpen => "Find a file…",
                Dialog::SaveCopy => "Folder/Note.md",
                Dialog::NewFolder if self.dialog_path.is_some() => "New folder",
                Dialog::NewFolder => "Folder/New folder",
                Dialog::OpenVault => "/path/to/your/vault",
                Dialog::Commands => "Select a command…",
                Dialog::Settings => "Search settings and shortcuts…",
                Dialog::InsertTemplate => "Search templates…",
                Dialog::BookmarkTitle => "Leave blank to use the file name",
                Dialog::RenameNote
                    if self.vault.as_ref().is_some_and(|vault| {
                        self.dialog_path
                            .as_ref()
                            .is_some_and(|path| vault.folders.contains(path))
                    }) =>
                {
                    "Folder/New name"
                }
                Dialog::RenameNote
                    if self
                        .tabs
                        .get(self.active)
                        .is_some_and(|tab| tab.document.is_image()) =>
                {
                    "Folder/New filename"
                }
                Dialog::RenameNote | Dialog::TrashNote => "Folder/Note.md",
                Dialog::AddProperty => "Property name",
            };
            let input_id = ui.make_persistent_id(("dialog-input", title));
            let focus_settled = ui.memory(|memory| {
                memory.has_focus(input_id) && memory.had_focus_last_frame(input_id)
            });
            if dialog != Dialog::TrashNote
                && self.dialog_focus && !ui.memory(|memory| memory.has_focus(input_id)) {
                ui.memory_mut(|memory| memory.request_focus(input_id));
            }
            let input = if dialog == Dialog::TrashNote {
                let response = ui.strong(&self.dialog_input);
                crate::ui_probe::record(ctx, "trash-target", response.rect);
                response
            } else {
                ui.add(theme::text_field(TextEdit::singleline(&mut self.dialog_input)
                    .id(input_id)
                    .desired_width(f32::INFINITY)
                    .hint_text(hint)))
            };
            if self.dialog_focus && dialog != Dialog::TrashNote {
                // A new Area/menu may still be completing its first layout pass.
                // Claim before input, then retain focus until it survives a pass.
                if !ui.memory(|memory| memory.has_focus(input_id)) {
                    input.request_focus();
                }
                if dialog == Dialog::RenameNote && !self.dialog_stem_selected {
                    let (start, end) = rename_stem_selection(&self.dialog_input);
                    let mut state = egui::widgets::text_edit::TextEditState::load(ctx, input_id)
                        .unwrap_or_default();
                    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(end),
                        egui::text::CCursor::new(start),
                    )));
                    state.store(ctx, input_id);
                    self.dialog_stem_selected = true;
                }
                self.dialog_focus =
                    dialog != Dialog::TrashNote && (!focus_settled || ui.is_sizing_pass());
                if self.dialog_focus {
                    ctx.request_repaint();
                }
            }
            if dialog != Dialog::TrashNote {
                crate::ui_probe::record(ui.ctx(), "dialog-input", input.rect);
            }
            if input.has_focus() {
                crate::ui_probe::record(ui.ctx(), "dialog-input-focused", input.rect);
            }
            let enter = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
            ui.add_space(theme::space::M);
            match dialog {
                Dialog::QuickOpen => {
                    let matches = self.quick_open_matches(ctx);
                    if input.changed() {
                        self.dialog_selected = 0;
                    }
                    if let Some(selected) = navigate_typeahead(self.dialog_selected, matches.len()) {
                        self.dialog_selected = selected;
                    }
                    self.dialog_selected =
                        self.dialog_selected.min(matches.len().saturating_sub(1));
                    let enter = submit_enter;
                    #[cfg(target_os = "linux")]
                    if !enter && !self.dialog_input.trim().is_empty()
                        && let Some(path) = matches.get(self.dialog_selected)
                        && let Some(vault) = &self.vault
                        && path.is_relative() && rustidian::vault::is_text_document(path)
                        && !self.tabs.iter().any(|tab| tab.document.path == *path)
                    {
                        rustidian::paged::prefetch(ctx, vault, path);
                    }
                    if enter {
                        select = matches.get(self.dialog_selected).cloned();
                    }
                    ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                        theme::list_style(ui);
                        for (index, path) in matches.iter().enumerate() {
                            let mut label = match rustidian::elsewhere::root()
                                .filter(|_| path.is_absolute())
                                .and_then(|home| path.strip_prefix(&home).ok().map(Path::to_owned))
                            {
                                Some(below_home) => format!("~/{}", below_home.display()),
                                None => rustidian::paths::display_path(path),
                            };
                            if self.history_path(path).is_dir() {
                                label.push('/');
                            }
                            let is_selected = index == self.dialog_selected;
                            let row = ui.add(
                                egui::Button::new(label)
                                    .selected(is_selected)
                                    .frame_when_inactive(is_selected)
                                    .min_size(egui::vec2(ui.available_width(), theme::space::CONTROL)),
                            );
                            if crate::ui_probe::enabled() {
                                crate::ui_probe::record(
                                    ctx,
                                    format!("quick-open:{}", path.display()),
                                    row.rect,
                                );
                            }
                            if row.clicked() {
                                select = Some(path.clone());
                            }
                            if is_selected && (enter || navigate_moved) {
                                rustidian::shared_behavior::reveal_row(&row, ui.clip_rect());
                            }
                        }
                    });
                    if matches.is_empty() {
                        ui.label("No matching files");
                        if !self.dialog_input.trim().is_empty() {
                            let create = ui.button("Create note");
                            crate::ui_probe::record(ui.ctx(), "quick-create", create.rect);
                            create_note = create.clicked() || enter;
                        }
                    }
                    ui.label(
                        RichText::new(if matches.is_empty() && !self.dialog_input.trim().is_empty() {
                            "Enter to create · Ctrl+Enter for a new tab"
                        } else {
                            "↑ ↓ to navigate · Enter to open · Ctrl+Enter for a new tab"
                        })
                            .size(11.0)
                            .weak(),
                    );
                }
                Dialog::InsertTemplate => {
                    match &mut self.template_choices {
                        Err(_) => {
                            let configure = ui.button("Open Templates settings");
                            crate::ui_probe::record(ctx, "template-configure", configure.rect);
                            configure_templates = configure.clicked();
                        }
                        Ok(matcher) => {
                            let folder = Path::new(self.note_aids.templates.folder.trim());
                            let matches = matcher.rank(&self.dialog_input, 100);
                            if input.changed() {
                                self.dialog_selected = 0;
                            }
                            if let Some(selected) =
                                navigate_typeahead(self.dialog_selected, matches.len())
                            {
                                self.dialog_selected = selected;
                            }
                            self.dialog_selected =
                                self.dialog_selected.min(matches.len().saturating_sub(1));
                            ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                                theme::list_style(ui);
                                for (index, path) in matches.iter().enumerate() {
                                    let label = rustidian::paths::display_path(
                                        path.strip_prefix(folder).unwrap_or(path),
                                    );
                                    let is_selected = index == self.dialog_selected;
                                    let row = ui.add(
                                        egui::Button::new(label)
                                            .selected(is_selected)
                                            .frame_when_inactive(is_selected)
                                            .min_size(egui::vec2(ui.available_width(), theme::space::CONTROL)),
                                    );
                                    crate::ui_probe::record(
                                        ctx,
                                        format!("template:{}", path.display()),
                                        row.rect,
                                    );
                                    if row.clicked()
                                        || submit_enter && index == self.dialog_selected
                                    {
                                        select = Some(path.clone());
                                    }
                                    if index == self.dialog_selected && navigate_moved {
                                        rustidian::shared_behavior::reveal_row(&row, ui.clip_rect());
                                    }
                                }
                            });
                            if matches.is_empty() {
                                ui.weak("No matching templates");
                            }
                        }
                    }
                    ui.weak("↑ ↓ navigate · Enter to insert template · Esc to dismiss");
                }
                Dialog::Commands => {
                    let tab = self.tabs.get(self.active);
                    let scope = if tab.is_none() {
                        Scope::Global
                    } else if tab
                        .is_some_and(|tab| tab.document.is_blank() || tab.view == View::Graph)
                    {
                        Scope::Tab
                    } else if tab.is_some_and(|tab| tab.document.is_image()) {
                        Scope::File
                    } else if self.can_edit_active() {
                        Scope::Editor
                    } else {
                        Scope::Document
                    };
                    let mut matches = rustidian::commands::ranked(&self.dialog_input, scope);
                    matches.retain(|command| self.plugin_command_available(command.name));
                    if !self.local_graph_available() {
                        matches.retain(|command| {
                            command.name != rustidian::commands::OPEN_LOCAL_GRAPH
                        });
                    }
                    if self.view() == View::Graph {
                        matches.retain(|command| {
                            !matches!(
                                command.name,
                                "Rename or move file"
                                    | "Move file to system Trash"
                                    | "Bookmark current file"
                            )
                        });
                    }
                    if tab.is_none_or(|tab| {
                        rustidian::tab::other_tab_indices(&self.tabs, tab.id()).is_empty()
                    }) {
                        matches.retain(|command| {
                            command.name != rustidian::commands::CLOSE_OTHER_TABS
                        });
                    }
                    if self.closed_tabs.is_empty() {
                        matches
                            .retain(|command| command.name != rustidian::commands::UNDO_CLOSE_TAB);
                    }
                    if input.changed() {
                        self.dialog_selected = 0;
                    }
                    if let Some(selected) = navigate_typeahead(self.dialog_selected, matches.len()) {
                        self.dialog_selected = selected;
                    }
                    self.dialog_selected =
                        self.dialog_selected.min(matches.len().saturating_sub(1));
                    ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                        theme::list_style(ui);
                        for (index, command) in matches.iter().enumerate() {
                            let is_selected = index == self.dialog_selected;
                            let row = ui.add(
                                egui::Button::new(command.name)
                                    .shortcut_text(hotkeys::label(ui.ctx(),command))
                                    .selected(is_selected)
                                    .frame_when_inactive(is_selected)
                                    .min_size(egui::vec2(ui.available_width(), theme::space::CONTROL)),
                            );
                            crate::ui_probe::record(
                                ctx,
                                format!("command:{}", command.name),
                                row.rect,
                            );
                            if row.clicked() {
                                run_command = Some(command.name);
                            }
                            if index == self.dialog_selected && navigate_moved {
                                rustidian::shared_behavior::reveal_row(&row, ui.clip_rect());
                            }
                        }
                    });
                    if matches.is_empty() {
                        ui.label("No matching commands");
                    }
                    ui.label(
                        RichText::new("↑ ↓ navigate · Enter to run · Esc to close")
                            .size(11.0)
                            .weak(),
                    );
                    if submit_enter {
                        run_command = matches
                            .get(self.dialog_selected)
                            .map(|command| command.name);
                    }
                }
                _ => {
                    if dialog == Dialog::TrashNote {
                        ui.label(if self.dialog_path.as_ref().is_some_and(|path| {
                            self.vault
                                .as_ref()
                                .is_some_and(|vault| vault.folders.contains(path))
                        }) {
                            "The folder and everything in it will be recoverable from your desktop’s Trash."
                        } else {
                            "The file will be recoverable from your desktop’s Trash."
                        });
                    }
                    if dialog == Dialog::TrashNote {
                        let response = ui.checkbox(&mut self.dialog_skip_trash, "Don’t ask again");
                        crate::ui_probe::record(ui.ctx(), "trash-dont-ask", response.rect);
                    }
                    if dialog == Dialog::RenameNote {
                        ui.label(if self.always_update_links {
                            "Links will be updated. Enter a new path inside this vault."
                        } else {
                            "Enter a new path inside this vault. You can choose whether to update affected links."
                        });
                    }
                    if dialog == Dialog::OpenVault {
                        ui.label(
                            RichText::new("Opening a vault does not modify its files.")
                                .small()
                                .weak(),
                        );
                    }
                    let (action, cancel) = theme::dialog_actions(ui, match dialog {
                        Dialog::OpenVault => "Open folder",
                        Dialog::NewFolder => "Create folder",
                        Dialog::RenameNote => "Rename",
                        Dialog::TrashNote => "Move to Trash",
                        Dialog::AddProperty => "Add property",
                        Dialog::SaveCopy => "Save copy",
                        Dialog::BookmarkTitle => "Save title",
                        _ => unreachable!(),
                    }, dialog == Dialog::TrashNote);
                    submit = action.clicked() || (enter && !cancel.has_focus());
                    close |= cancel.clicked() || (enter && cancel.has_focus());
                }
            }
        });
        // egui centers the dialog using the previous size. After resizing the
        // window, draw once more with the measured size even if input stops.
        if previous_size.is_some_and(|size| (size - response.response.rect.size()).length() > 0.5) {
            ctx.request_repaint();
        }
        crate::ui_probe::record(ctx, "dialog-bounds", response.response.rect);
        if response.should_close() {
            close = true;
        }
        if configure_templates && !close {
            self.template_source = None;
            self.ask(Dialog::Settings);
            self.settings_page = settings_ui::Page::Templates;
            return;
        }
        if let Some(clear) = recovery_action {
            if clear {
                self.recovery_manager.request_clear();
            } else {
                self.open_recovery(false);
                return;
            }
        }
        if self.recovery_manager.active()
            && !self.recovery_manager.open
            && let (Some(vault), Some(recorder)) = (&self.vault, &self.recovery_recorder)
        {
            let _ = self.recovery_manager.show(ctx, vault, recorder);
            if let Some(error) = self.recovery_manager.take_error() {
                self.error = Some(error);
            }
            if let Some(notice) = self.recovery_manager.take_notice() {
                self.status = notice;
            }
        }
        if let Some(command) = run_command {
            self.dialog = None;
            self.command(command, ctx);
            return;
        }
        if create_note {
            let name = self.dialog_input.clone();
            close = self
                .create_quick_note(&name, open_in_new_tab || ctx.input(|i| i.modifiers.command));
        }
        if let Some(path) = select {
            if dialog == Dialog::InsertTemplate {
                if !self.insert_template(&path) {
                    return;
                }
            } else if dialog == Dialog::QuickOpen && self.history_path(&path).is_dir() {
                self.open_quick_folder(&path);
            } else if path.is_absolute() {
                // Ctrl+O found it outside the vault: it opens as a tab beside the notes.
                self.open_guest_tab(&path);
            } else {
                self.open_note_at(&path, open_in_new_tab || ctx.input(|i| i.modifiers.command));
            }
            close = true;
        }
        if submit && !close {
            close = self.submit_dialog(dialog);
        }
        if close {
            self.dialog = None;
            self.template_source = None;
            if matches!(dialog, Dialog::RenameNote | Dialog::TrashNote)
                && !submit
                && self.tabs.iter().all(|tab| !tab.document.dirty())
            {
                self.error = None;
            }
            self.focus_editor();
        }
    }

    fn relocate_paths(&mut self, source: &Path, destination: &Path) {
        crate::explorer_selection::moved(&self.ctx, source, destination);
        self.explorer_order.renamed(source, destination);
        self.page_preview.close();
        if let Some(vault) = &self.vault {
            crate::editor_ui::relocate_histories(&self.ctx, &vault.root, source, destination);
        }
        self.bookmarks.rename(source, destination);
        for closed in &mut self.closed_tabs {
            closed.rename_path(source, destination);
        }
        for tab in &mut self.tabs {
            tab.history.rename_path(source, destination);
            let moved = rustidian::paths::moved_path(&tab.document.path, source, destination, true);
            if moved != tab.document.path
                && tab.document.loading().is_some()
                && let Some(vault) = &self.vault
                && let Ok(next) = vault.deferred_tab(&moved)
            {
                tab.replace(next);
            } else {
                tab.document.path = moved;
            }
        }
    }

    fn relocate_tabs(&mut self, source: &Path, destination: &Path) {
        self.relocate_paths(source, destination);
        for tab in &mut self.tabs {
            if let Some(vault) = &self.vault
                && !tab.document.is_blank()
                && !tab.document.dirty()
                && let Ok(document) = vault.open_tab(&tab.document.path)
            {
                tab.replace(document);
            }
        }
    }

    fn refresh_file_views(&mut self) {
        self.storage.generation += 1;
        if let Some(vault) = &self.vault {
            self.tree = Tree::from_vault(vault);
            self.files = rustidian::search::FileMatcher::from_vault(vault);
        }
        self.search_cache.invalidate();
        self.graph.invalidate();
        self.cache = CommonMarkCache::default();
        self.ctx.request_repaint();
    }

    fn show_page_preview(&mut self, ctx: &egui::Context) {
        let blocked = self.interaction_blocked() || self.view() == View::Graph;
        let action = self.page_preview.show(
            ctx,
            self.vault.as_ref(),
            &self.tabs,
            self.active,
            blocked,
            self.document_font_size,
        );
        self.apply_preview_action(ctx, action);
    }

    fn apply_preview_action(
        &mut self,
        ctx: &egui::Context,
        action: Option<crate::page_preview::Action>,
    ) {
        match action {
            Some(crate::page_preview::Action::Open { from, target }) => {
                self.follow_link_from(&from, &target)
            }
            Some(crate::page_preview::Action::Edit { before, after }) => {
                let indices: Vec<_> = self
                    .tabs
                    .iter()
                    .enumerate()
                    .filter(|(_, tab)| {
                        tab.document.path == before.path && tab.document.loading().is_none()
                    })
                    .map(|(index, _)| index)
                    .collect();
                if indices
                    .iter()
                    .any(|&index| self.tabs[index].document.text != before.text)
                {
                    self.error = Some("The target changed while its preview was open. Reopen the preview before editing it.".into());
                    self.page_preview.close();
                    return;
                }
                if !indices.is_empty()
                    && let Some(vault) = &self.vault
                {
                    crate::editor_ui::record_document_edit(ctx, &vault.root, &before, &after);
                }
                for &index in &indices {
                    self.tabs[index].document.text.clone_from(&after.text);
                    self.tabs[index].edited();
                }
                if let Some(&index) = indices.first() {
                    if self.autosave_enabled {
                        self.save(index);
                    }
                } else {
                    self.write_preview(&before, after);
                }
            }
            None => {}
        }
    }

    fn move_entries(&mut self, sources: &[PathBuf], folder: &Path, create: bool) {
        let next_sources = sources.to_vec();
        let next_folder = folder.to_owned();
        let picker = self.file_move.active();
        let revision = self.file_move.revision();
        if self.defer_saves(self.tab_ids(), true, None, false, move |app| {
            if !picker || app.file_move.active() && app.file_move.revision() == revision {
                app.move_entries(&next_sources, &next_folder, create);
            }
        }) {
            return;
        }
        let result = self
            .vault
            .as_mut()
            .ok_or_else(|| "Open a vault first.".to_owned())
            .and_then(|vault| vault.begin_move_entries(sources, folder, create));
        match result {
            Ok(Some(moved)) => {
                crate::explorer_selection::clear_cut(&self.ctx, sources);
                let count = moved.paths.len();
                for (from, to) in &moved.paths {
                    self.relocate_tabs(from, to);
                }
                self.reveal_folder = Some(folder.to_owned());
                if self.always_update_links || moved.updates.counts().0 == 0 {
                    self.file_move.moved(None);
                    self.apply_move_links(moved.updates);
                } else {
                    self.file_move.moved(Some(moved.updates));
                }
                self.status = format!(
                    "Moved {count} items to {}",
                    if folder.as_os_str().is_empty() {
                        "/".into()
                    } else {
                        folder.display().to_string()
                    }
                );
                self.refresh_file_views();
            }
            Ok(None) => self.file_move.moved(None),
            Err(error) => {
                self.move_failed(error);
                self.refresh_file_views();
            }
        }
        if let Err(error) = self.write_session() {
            self.error = Some(error);
        }
    }

    fn trash_entries(&mut self, ctx: &egui::Context, sources: &[PathBuf]) {
        let next_sources = sources.to_vec();
        let wake = ctx.clone();
        if self.defer_saves(self.tab_ids(), true, None, false, move |app| {
            app.trash_entries(&wake, &next_sources)
        }) {
            return;
        }
        if let Err(error) = self.trash_for_undo(sources) {
            self.error = Some(error);
        }
        crate::explorer_selection::reset(ctx);
    }

    fn remember_skip_trash(&mut self) {
        let previous = self.confirm_trash;
        self.confirm_trash = false;
        if let Err(error) = self.write_session() {
            self.confirm_trash = previous;
            self.error = Some(format!(
                "Trash confirmation preference wasn’t saved: {error}"
            ));
        }
    }

    fn reveal_in_file_manager(&mut self, relative: PathBuf) {
        let Some(vault) = &self.vault else {
            return;
        };
        let path = vault.root.join(&relative);
        if relative
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
            || !path.exists()
        {
            self.error = Some("This file or folder is no longer in the vault.".into());
            return;
        }
        let (sender, result) = mpsc::channel();
        self.reveal_result = Some(result);
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(rustidian::native_picker::reveal(&path));
            ctx.request_repaint();
        });
        self.error = None;
        self.status = "Opening system file manager…".into();
    }

    fn ask_move_file(&mut self, source: PathBuf) {
        if let Some(vault) = &self.vault {
            self.file_move.open(vault, source);
            self.editor.focus = false;
        }
    }

    fn apply_move_links(&mut self, updates: rustidian::operations::LinkUpdates) {
        let Some(vault) = &mut self.vault else {
            return;
        };
        let outcome = vault.finish_link_updates(updates);
        // The file is already moved; only reload clean documents whose links changed.
        for tab in &mut self.tabs {
            if !tab.document.is_blank()
                && !tab.document.dirty()
                && let Ok(document) = vault.open_tab(&tab.document.path)
            {
                tab.replace(document);
            }
        }
        self.error = (!outcome.warnings.is_empty()).then(|| {
            format!(
                "File moved. Some links need review: {}",
                outcome.warnings.join("; ")
            )
        });
        self.status = format!(
            "Moved to {} · updated {} files",
            outcome.path.display(),
            outcome.updated_notes
        );
        self.refresh_file_views();
    }

    fn move_file(&mut self, source: &Path, folder: &Path, create: bool) {
        let next_source = source.to_owned();
        let next_folder = folder.to_owned();
        let picker = self.file_move.active();
        let revision = self.file_move.revision();
        if self.defer_saves(self.tab_ids(), true, None, false, move |app| {
            if !picker || app.file_move.active() && app.file_move.revision() == revision {
                app.move_file(&next_source, &next_folder, create);
            }
        }) {
            return;
        }
        let result = self
            .vault
            .as_mut()
            .ok_or_else(|| "Open a vault first.".to_owned())
            .and_then(|vault| vault.begin_move_file(source, folder, create));
        match result {
            Ok(Some(updates)) => {
                self.relocate_tabs(source, updates.path());
                self.reveal_folder = Some(folder.to_owned());
                self.status = format!("Moved to {}", updates.path().display());
                self.error = None;
                let automatic = self.always_update_links || updates.counts().0 == 0;
                self.file_move.moved(None);
                if automatic {
                    self.apply_move_links(updates);
                } else {
                    self.file_move.moved(Some(updates));
                }
                self.refresh_file_views();
            }
            Ok(None) => self.file_move.moved(None),
            Err(error) => self.move_failed(error),
        }
        if let Err(error) = self.write_session() {
            self.error = Some(error);
        }
    }

    /// The Move picker shows a failed move; a drag in the explorer has no picker.
    fn move_failed(&mut self, error: String) {
        if self.file_move.active() {
            self.file_move.error(error);
        } else {
            self.error = Some(error);
        }
    }

    /// A drag in the explorer let go of `source` over `folder` ("" is the vault root).
    /// A file takes the Move dialog's operation, a folder the folder rename, with a
    /// number after a taken folder name as Obsidian does. The tree stays where it is.
    fn drop_into(&mut self, source: &Path, folder: &Path) {
        let Some(vault) = &self.vault else {
            return;
        };
        if vault.folders.iter().any(|path| path == source) {
            let name = source
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let mut target = folder.join(&name);
            let mut counter = 0;
            while std::fs::symlink_metadata(vault.root.join(&target)).is_ok() {
                counter += 1;
                target = folder.join(format!("{name} {counter}"));
            }
            self.rename(source.to_owned(), target, rename::Origin::Drop);
        } else {
            self.move_file(source, folder, false);
        }
        self.reveal_folder = None;
    }

    fn submit_dialog(&mut self, dialog: Dialog) -> bool {
        let input = self.dialog_input.trim().to_owned();
        if dialog == Dialog::BookmarkTitle {
            let Some(path) = self.dialog_path.clone() else {
                return false;
            };
            let before = self.bookmarks.clone();
            self.bookmarks.set_title(&path, &input);
            return self.save_bookmarks(before);
        }
        if dialog == Dialog::NewFolder {
            if input.is_empty() {
                self.error = Some("Enter a folder name.".into());
                return false;
            }
            let path = self
                .dialog_path
                .as_ref()
                .map_or_else(|| PathBuf::from(&input), |parent| parent.join(&input));
            let result = self
                .vault
                .as_mut()
                .ok_or("Open a vault first.".to_owned())
                .and_then(|vault| vault.create_folder(&path));
            return match result {
                Ok(()) => {
                    self.tree = Tree::from_vault(self.vault.as_ref().unwrap());
                    self.reveal_folder = Some(path.clone());
                    self.searching = false;
                    self.show_bookmarks = false;
                    self.status = format!("Created folder {}", path.display());
                    self.error = None;
                    true
                }
                Err(error) => {
                    self.error = Some(error);
                    false
                }
            };
        }
        if dialog == Dialog::AddProperty {
            let Some(tab) = self.tabs.get_mut(self.active) else {
                return false;
            };
            let result =
                rustidian::metadata::frontmatter(&tab.document.text).and_then(|existing| {
                    if existing.is_some_and(|properties| {
                        properties
                            .values
                            .contains_key(serde_yaml_ng::Value::String(input.clone()))
                    }) {
                        return Err("This property already exists.".into());
                    }
                    let value = if matches!(input.as_str(), "aliases" | "tags" | "cssclasses") {
                        serde_yaml_ng::Value::Sequence(Vec::new())
                    } else {
                        serde_yaml_ng::Value::String(String::new())
                    };
                    rustidian::metadata::set_property(&mut tab.document.text, &input, value)
                });
            return match result {
                Ok(()) => {
                    tab.edited();
                    tab.set_view(View::Live);
                    self.error = None;
                    true
                }
                Err(error) => {
                    self.error = Some(error);
                    false
                }
            };
        }
        if matches!(dialog, Dialog::RenameNote | Dialog::TrashNote) {
            let Some(source) = self.dialog_path.clone() else {
                self.error = Some("Choose a file first.".into());
                return false;
            };
            if dialog == Dialog::RenameNote {
                self.rename(source, PathBuf::from(input), rename::Origin::Dialog);
                return false;
            }
            let instance = self.dialog_instance;
            if self.defer_saves(self.tab_ids(), true, None, false, move |app| {
                // A dismissed confirmation must stay canceled even if the
                // user has reopened the same file's dialog in the meantime.
                if app.dialog == Some(dialog)
                    && app.dialog_instance == instance
                    && app.submit_dialog(dialog)
                {
                    app.dialog = None;
                    app.focus_editor();
                }
            }) {
                return false;
            }
            return match self.trash_for_undo(std::slice::from_ref(&source)) {
                Ok(()) => {
                    if self.dialog_skip_trash {
                        self.remember_skip_trash();
                    }
                    true
                }
                Err(error) => {
                    self.error = Some(error);
                    false
                }
            };
        }
        if input.is_empty() {
            self.error = Some("Enter a name or folder path first.".into());
            return false;
        }
        if dialog == Dialog::OpenVault {
            match rustidian::vaults::folder(Path::new(&input)) {
                Ok(root) => {
                    self.load_vault(VaultRequest {
                        root,
                        document: None,
                        explicit: true,
                    });
                    return true;
                }
                Err(error) => {
                    self.error = Some(error);
                    return false;
                }
            }
        }
        let mut path = PathBuf::from(input);
        if path.extension().is_none() {
            path.set_extension("md");
        }
        if self.tabs.iter().any(|tab| tab.document.path == path) {
            self.error = Some("This note is already open. Choose another name.".into());
            return false;
        }
        let mut document = Document::new(path);
        document.text = self
            .tabs
            .get(self.active)
            .map(|tab| tab.document.text.clone())
            .unwrap_or_default();
        let Some(_) = &self.vault else {
            self.error = Some("Open a vault before creating a note.".into());
            return false;
        };
        // A successful create validates containment and prevents name collisions.
        let expected_path = self.dialog_path.clone();
        let expected_input = self.dialog_input.clone();
        self.write_document(document, move |app, result| match result {
            Ok(document) => {
                app.refresh_file_views();
                app.error = None;
                app.status = format!("Created {}", document.path.display());
                app.tabs.push(Tab::new(document));
                app.active = app.tabs.len() - 1;
                app.set_view(View::Live);
                if app.dialog == Some(dialog)
                    && app.dialog_path == expected_path
                    && app.dialog_input == expected_input
                {
                    app.dialog = None;
                }
            }
            Err(error) => {
                app.error = Some(error);
            }
        });
        false
    }

    fn command(&mut self, command: &str, ctx: &egui::Context) {
        if !self.plugin_command_available(command) {
            self.error = Some("That plugin is not installed or enabled.".into());
            return;
        }
        if let Some(color) = rustidian::highlight::NativeColor::ALL
            .into_iter()
            .find(|color| command == color.command())
        {
            if let Some(tab) = self.tabs.get(self.active).filter(|tab| {
                !tab.document.is_blank()
                    && !tab.document.is_image()
                    && !matches!(tab.view, View::Read | View::Graph)
            }) {
                self.editor.native_highlight(tab, color);
                ctx.request_repaint();
            } else {
                self.error = Some("Choose an editable Markdown note to highlight text.".into());
            }
            return;
        }
        let highlight = rustidian::highlight::Color::ALL
            .into_iter()
            .find(|color| color.command() == command)
            .or_else(|| {
                (command == "Highlight selection").then_some(rustidian::highlight::Color::Yellow)
            });
        if let Some(color) = highlight {
            if let Some(tab) = self.tabs.get(self.active).filter(|tab| {
                !tab.document.is_image() && !matches!(tab.view, View::Read | View::Graph)
            }) {
                self.editor.highlight(tab, color);
                ctx.request_repaint();
            } else {
                self.error = Some("Choose an editable Markdown note to highlight text.".into());
            }
            return;
        }
        match command {
            rustidian::commands::PREVIOUS_SECTION => self.section(false),
            rustidian::commands::NEXT_SECTION => self.section(true),
            "Read aloud: read selection" => self.read_aloud(ctx, true),
            "Read aloud: read note" => self.read_aloud(ctx, false),
            "Read aloud: stop" => crate::read_aloud_service::stop(ctx),
            "Read aloud: toggle floating button" => self.toggle_floating_button(ctx),
            rustidian::commands::OPEN_AGENT => self.open_agent(),
            rustidian::commands::OPEN_GRAPH => self.open_global_graph(),
            rustidian::commands::OPEN_LOCAL_GRAPH if self.local_graph_available() => {
                self.graph.local_open = true;
                self.ctx.request_repaint();
            }
            rustidian::commands::MOVE_FILE
            | rustidian::commands::DUPLICATE_FILE
            | "Rename or move file"
            | "Move file to system Trash"
            | "Bookmark current file"
                if self.view() == View::Graph => {}
            rustidian::commands::MOVE_FILE => {
                if let Some(path) = self
                    .tabs
                    .get(self.active)
                    .map(|tab| tab.document.path.clone())
                {
                    self.ask_move_file(path);
                }
            }
            rustidian::commands::DUPLICATE_FILE => {
                if let Some(path) = self
                    .tabs
                    .get(self.active)
                    .map(|tab| tab.document.path.clone())
                {
                    self.duplicate_file(&path);
                }
            }
            "Toggle pin" => self.toggle_pin(self.active),
            rustidian::commands::UNDO_CLOSE_TAB => self.undo_close_tab(),
            rustidian::commands::CLOSE_OTHER_TABS => self.request_close_other_tabs(),
            rustidian::commands::INCREASE_FONT_SIZE => {
                self.set_document_font_size(self.document_font_size.saturating_add(1))
            }
            rustidian::commands::DECREASE_FONT_SIZE => {
                self.set_document_font_size(self.document_font_size.saturating_sub(1))
            }
            "New tab" => self.new_tab(),
            "Close current tab" if !self.tabs.is_empty() => self.request_close_tab(self.active),
            "Go to next tab" => self.step_tab(false),
            "Go to previous tab" => self.step_tab(true),
            "File recovery: Open local history" => self.open_recovery(true),
            "Workspaces: Manage workspace layouts" => self.show_workspaces(false),
            "Workspaces: Load workspace layout" => self.show_workspaces(true),
            "Workspaces: Save layout" | "Workspaces: Save and load another layout" => {
                match self.save_named_workspace() {
                    Ok(true) => {
                        if command == "Workspaces: Save and load another layout" {
                            self.show_workspaces(true);
                        }
                    }
                    Ok(false) => self.show_workspaces(false),
                    Err(error) => self.error = Some(error),
                }
            }
            "Daily notes: Open today's daily note" => self.open_daily(),
            rustidian::commands::OPEN_WEEKLY_NOTE => {
                self.open_periodic(rustidian::note_aids::Periodicity::Weekly)
            }
            rustidian::commands::OPEN_MONTHLY_NOTE => {
                self.open_periodic(rustidian::note_aids::Periodicity::Monthly)
            }
            rustidian::commands::OPEN_QUARTERLY_NOTE => {
                self.open_periodic(rustidian::note_aids::Periodicity::Quarterly)
            }
            rustidian::commands::OPEN_YEARLY_NOTE => {
                self.open_periodic(rustidian::note_aids::Periodicity::Yearly)
            }
            rustidian::commands::OPEN_HOME => self.open_home(),
            "Unique note creator: Create new unique note" => {
                self.open_created_note(rustidian::note_aids::Config::create_unique);
            }
            rustidian::commands::ADD_UNIQUE_LINK if self.editable_note() => {
                if let Some(vault) = &self.vault {
                    match self
                        .note_aids
                        .unique_link(vault, chrono::Local::now().fixed_offset())
                    {
                        Ok(text) => self.editor.insert_wiki_link(&self.tabs[self.active], text),
                        Err(error) => self.error = Some(error),
                    }
                }
            }
            "Random note: Open random note" => {
                if let Some(path) = self
                    .vault
                    .as_ref()
                    .and_then(rustidian::note_aids::random_note)
                {
                    self.open_note(&path);
                } else {
                    self.error =
                        Some("No Markdown notes in this vault. Create a note first.".into());
                }
            }
            "Templates: Insert template" if self.editable_note() => {
                self.ask(Dialog::InsertTemplate);
            }
            "Templates: Insert current date" | "Templates: Insert current time"
                if self.editable_note() =>
            {
                let variable = if command.ends_with("date") {
                    "{{date}}"
                } else {
                    "{{time}}"
                };
                let tab = &self.tabs[self.active];
                let text = self.note_aids.expand(
                    variable,
                    &tab.document.title(),
                    chrono::Local::now().fixed_offset(),
                );
                self.editor.insert_text(tab, text);
            }
            "Open settings" => self.ask(Dialog::Settings),
            "Excalidraw: Create new drawing" => self.create_drawing(),
            "New note" => self.create_note(),
            "New folder" => self.ask(Dialog::NewFolder),
            "Add property" => self.ask(Dialog::AddProperty),
            "Rename or move file" => {
                if let Some(path) = self
                    .tabs
                    .get(self.active)
                    .map(|tab| tab.document.path.clone())
                {
                    self.ask_file(Dialog::RenameNote, path);
                }
            }
            "Move file to system Trash" => {
                if let Some(path) = self
                    .tabs
                    .get(self.active)
                    .map(|tab| tab.document.path.clone())
                {
                    self.ask_file(Dialog::TrashNote, path);
                }
            }
            rustidian::commands::OPEN_FILE => {
                self.start_open_picker(rustidian::native_picker::Kind::File)
            }
            rustidian::commands::OPEN_FOLDER => {
                self.start_open_picker(rustidian::native_picker::Kind::Folder)
            }
            "Open a file" => self.ask(Dialog::QuickOpen),
            "Open vault" => self.change_vault(),
            "Open another vault" => self.manage_vaults(),
            "Create new vault" => {
                self.vault_manager
                    .show_create(self.vault.as_ref().map(|vault| vault.root.as_path()));
            }
            "Bookmark current file" => {
                if let Some(path) = self
                    .tabs
                    .get(self.active)
                    .map(|tab| tab.document.path.clone())
                {
                    self.add_bookmark(&path);
                }
            }
            "Show bookmarks" => {
                self.show_left = true;
                self.show_bookmarks = true;
            }
            "Save note" => {
                self.save(self.active);
            }
            "Save a copy" => self.ask(Dialog::SaveCopy),
            "Live preview" => self.set_view(View::Live),
            "Reading view" => self.set_view(View::Read),
            "Source editing" => self.set_view(View::Source),
            "Split source and preview" => self.set_view(View::Split),
            "Toggle left sidebar" => self.show_left = !self.show_left,
            "Toggle right sidebar" if !self.agent_fullscreen() => {
                self.show_right = !self.show_right;
            }
            "Switch appearance" => {
                self.dark = !self.dark;
                self.appearance = theme::Appearance::from_dark(self.dark);
                theme::palette::remember_appearance(self.appearance);
                theme::apply(ctx, self.dark);
            }
            "Refresh vault" => {
                if let Some(vault) = &self.vault {
                    self.queue_index(vault.root.clone());
                }
            }
            _ => {}
        }
    }

    fn paste_copies(&mut self, mut paths: Vec<PathBuf>, folder: PathBuf) {
        if paths.iter().any(|source| folder.starts_with(source)) {
            self.error = Some("Choose a destination outside the copied folder.".into());
            return;
        }
        let ids = self
            .tabs
            .iter()
            .filter(|tab| paths.iter().any(|path| tab.document.path.starts_with(path)))
            .map(|tab| tab.id())
            .collect();
        let pending = paths.clone();
        let destination = folder.clone();
        if self.defer_saves(ids, true, None, false, move |app| {
            app.paste_copies(pending, destination)
        }) {
            return;
        }
        while let Some(path) = paths.pop() {
            let Some(vault) = &mut self.vault else {
                return;
            };
            if vault.folders.contains(&path) {
                let parent = folder.clone();
                self.copy_folder(
                    &path,
                    folder,
                    Some(Box::new(move |app| {
                        if !paths.is_empty() {
                            app.paste_copies(paths, parent);
                        }
                    })),
                );
                return;
            }
            match vault.copy_file_into(&path, &folder) {
                Ok(copy) => {
                    self.status = format!("Copied to {}", copy.display());
                    self.error = None;
                    self.reveal_folder = Some(folder.clone());
                    crate::explorer_selection::select(&self.ctx, &copy);
                }
                Err(error) => {
                    self.error = Some(error);
                    break;
                }
            }
        }
        self.refresh_file_views();
    }

    fn duplicate_file(&mut self, path: &Path) {
        let ids = self
            .tabs
            .iter()
            .filter(|tab| tab.document.path == path)
            .map(|tab| tab.id())
            .collect();
        let next = path.to_owned();
        if self.defer_saves(ids, true, None, false, move |app| app.duplicate_file(&next)) {
            return;
        }
        let Some(vault) = &mut self.vault else {
            return;
        };
        let copied = vault.duplicate_file(path);
        match copied {
            Ok(copy) => {
                self.refresh_file_views();
                self.error = None;
                self.open_note_at(&copy, true);
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn editable_note(&mut self) -> bool {
        if self.can_edit_active() {
            true
        } else {
            self.error = Some("Open a note in an editing view first.".into());
            false
        }
    }

    fn can_edit_active(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|tab| {
            !tab.document.is_blank()
                && !tab.document.is_image()
                && tab.document.loading().is_none()
                && tab.pages.is_none()
                && !matches!(tab.view, View::Read | View::Graph)
        })
    }

    fn create_quick_note(&mut self, name: &str, new_tab: bool) -> bool {
        let name = name.trim();
        if name.is_empty() {
            return false;
        }
        let path = rustidian::paths::markdown_name(Path::new(name));
        if path
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
            || rustidian::vault::is_ignored_path(&path)
        {
            self.error = Some("Choose a visible note path inside this vault.".into());
            return false;
        }
        let new_tab = new_tab || self.tabs.get(self.active).is_some_and(|tab| tab.pinned);
        if !new_tab {
            let name = name.to_owned();
            if self.save_active_then(move |app| {
                app.create_quick_note(&name, false);
            }) {
                return false;
            }
        }
        let Some(_) = &self.vault else {
            self.error = Some("Open a vault before creating a note.".into());
            return false;
        };
        self.write_document(
            Document::new(path.clone()),
            move |app, result| match result {
                Ok(_) => {
                    app.refresh_file_views();
                    app.error = None;
                    app.dialog = None;
                    app.open_note_at(&path, new_tab);
                    app.set_view(View::Live);
                    app.status = format!("Created {}", path.display());
                }
                Err(error) => app.error = Some(error),
            },
        );
        false
    }

    fn create_drawing(&mut self) {
        let Some(vault) = &mut self.vault else {
            return;
        };
        match vault.create_drawing(chrono::Local::now().fixed_offset()) {
            Ok(document) => self.show_created_note(document),
            Err(error) => self.error = Some(error),
        }
    }

    fn create_note(&mut self) {
        self.create_note_in(Path::new(""));
    }

    fn create_note_in(&mut self, folder: &Path) {
        self.create_untitled(folder);
    }

    fn show_created_note(&mut self, document: Document) {
        let path = document.path.clone();
        let title = document.title();
        self.refresh_file_views();
        self.dialog = None;
        self.error = None;
        self.status = format!("Created {}", path.display());
        if self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.document.is_blank() && !tab.pinned)
        {
            self.tabs[self.active] = Tab::new(document);
        } else {
            self.tabs.push(Tab::new(document));
            self.active = self.tabs.len() - 1;
        }
        self.set_view(View::Live);
        if self.editor_preferences.inline_title {
            self.editor.focus = false;
            self.title.begin_edit(&path, &title);
        }
    }

    fn open_home(&mut self) {
        let configured = match rustidian::home_note::configured_path(&self.home_note) {
            Ok(configured) => configured,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        let Some(path) = configured else {
            self.ask(Dialog::Settings);
            self.settings_page = settings_ui::Page::Home;
            self.error =
                Some("Choose the one home note once; it then opens from every vault.".into());
            return;
        };
        let Some(vault) = &self.vault else {
            self.error = Some("Open a vault first.".into());
            return;
        };
        let home_vault = self
            .home_note_vault
            .clone()
            .unwrap_or_else(|| vault.root.clone());
        let file = home_vault.join(&path);
        if !file.is_file() {
            self.error = Some(format!(
                "Home note not found: {} in {}",
                rustidian::paths::display_path(&path),
                home_vault.display()
            ));
            return;
        }
        self.error = None;
        let same_vault = vault.root.canonicalize().ok() == home_vault.canonicalize().ok();
        if same_vault {
            self.open_note(&path);
        } else {
            self.open_guest_tab(&file);
        }
    }

    pub(crate) fn restore_home_note(&mut self, vault_root: &Path, legacy: Option<&str>) {
        match rustidian::home_note::load() {
            Ok(rustidian::home_note::State::Note(home)) => {
                self.home_note = home.note;
                self.home_note_vault = Some(home.vault);
            }
            Ok(rustidian::home_note::State::Empty) => {
                self.home_note.clear();
                self.home_note_vault = None;
            }
            Ok(rustidian::home_note::State::Missing) => {
                if self.home_note_vault.is_none()
                    && let Some(legacy) = legacy.filter(|value| !value.trim().is_empty())
                {
                    self.home_note = legacy.to_owned();
                    self.home_note_vault = Some(vault_root.to_owned());
                    let _ = rustidian::home_note::save(vault_root, legacy);
                }
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub(crate) fn save_home_note(&mut self) {
        let Some(vault) = &self.vault else {
            return;
        };
        match rustidian::home_note::save(&vault.root, &self.home_note) {
            Ok(()) => {
                self.home_note_vault = (!self.home_note.trim().is_empty()).then(|| {
                    vault
                        .root
                        .canonicalize()
                        .unwrap_or_else(|_| vault.root.clone())
                });
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn open_daily(&mut self) {
        use rustidian::note_aids::Config;
        // A vault without daily notes of its own opens the default vault's day page.
        let elsewhere = rustidian::vaults::default_vault().filter(|default| {
            self.vault.as_ref().is_some_and(|vault| {
                !self.note_aids.uses_daily_setup(&vault.root)
                    && default.canonicalize().ok() != vault.root.canonicalize().ok()
            }) && Config::has_daily_setup(default)
        });
        if let Some(root) = elsewhere {
            match Config::daily_in(&root, chrono::Local::now().fixed_offset()) {
                Ok(file) => self.open_guest_tab(&file),
                Err(error) => self.error = Some(error),
            }
            return;
        }
        self.open_created_note(Config::create_daily);
    }

    fn open_periodic(&mut self, periodicity: rustidian::note_aids::Periodicity) {
        self.open_created_note(move |config, vault, now| {
            config.create_periodic(vault, periodicity, now)
        });
    }

    fn open_created_note(
        &mut self,
        create: impl FnOnce(
            &rustidian::note_aids::Config,
            &mut Vault,
            chrono::DateTime<chrono::FixedOffset>,
        ) -> rustidian::vault::Result<PathBuf>
        + 'static,
    ) {
        if self.active_needs_save() {
            self.save_active_then(move |app| app.open_created_note(create));
            return;
        }
        let Some(vault) = &mut self.vault else {
            return;
        };
        match create(&self.note_aids, vault, chrono::Local::now().fixed_offset()) {
            Ok(path) => {
                self.tree = Tree::from_vault(vault);
                self.files = rustidian::search::FileMatcher::from_vault(vault);
                self.search_cache.invalidate();
                self.error = None;
                self.open_note(&path);
            }
            Err(error) => self.error = Some(error),
        }
    }

    fn insert_template(&mut self, path: &Path) -> bool {
        if !self.editable_note() {
            return false;
        }
        let tab = &self.tabs[self.active];
        if !self
            .template_source
            .as_ref()
            .is_some_and(|(id, source)| *id == tab.id() && source == &tab.document.text)
        {
            self.error = Some("This note changed while the template chooser was open. Close and reopen the chooser to choose an insertion point.".into());
            return false;
        }
        let Some(vault) = &self.vault else {
            return false;
        };
        match self.note_aids.render_template(
            vault,
            path,
            &tab.document.title(),
            chrono::Local::now().fixed_offset(),
        ) {
            Ok(text) => {
                self.editor.insert_text(tab, text);
                self.error = None;
                true
            }
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }
}

impl Drop for NotesApp {
    fn drop(&mut self) {
        self.css_reader.shutdown();
        self.retire_recorder();
        for worker in self.closing_recorders.drain(..) {
            if worker.join().is_err() {
                eprintln!("The local recovery worker stopped before shutdown.");
            }
        }
    }
}

impl eframe::App for NotesApp {
    /// Window geometry is the only state eframe owns for Rustidian. Workspace,
    /// session and interface state already live in Rustidian's versioned JSON
    /// files, so restoring egui's opaque memory as well could reapply stale
    /// widget state after upgrades.
    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if self.show_right
            && let Some(ordinal) =
                (self.right_tab as usize).checked_sub(crate::plugins::CORE_PANEL_COUNT)
        {
            self.plugins.raw_input_panel(ordinal, ctx, raw);
        }
        self.system_theme.update(ctx, raw, self.appearance);
        self.page_pan.raw_input(
            ctx,
            raw,
            !self.interaction_blocked() && self.view() != View::Graph,
        );
        let editing_tab = self
            .tabs
            .get(self.active)
            .filter(|tab| {
                matches!(tab.view, View::Live | View::Source | View::Split)
                    && !tab.document.is_image()
            })
            .map(Tab::id);
        self.route_rename_input(raw, editing_tab);
        self.editor
            .raw_input(ctx, raw, editing_tab, self.view() == View::Live);
    }

    /// Runs before every `ui` pass and alone while the window is hidden, so
    /// hand-offs, signals and close requests never wait for a drawn frame.
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // Defer watcher results, hand-offs and other writes until the move commits.
        if self.poll_rename(ctx) {
            return;
        }
        let finished = self.autosave.finished();
        self.commit_saves(finished);
        self.poll_save_actions(ctx);
        if self.rename_job.is_some() {
            return;
        }
        self.poll_import(ctx);
        self.poll_folder_copy();
        self.poll_deletions();
        let setup = ctx.data_mut(|data| {
            let id = egui::Id::unique("voice-setup");
            let requested = data.get_temp::<bool>(id).unwrap_or(false);
            data.remove::<bool>(id);
            requested
        });
        if setup {
            self.open_voice_setup();
        }
        self.follow_reading(ctx);
        let speech_fallback = ctx.data_mut(|data| {
            let id = egui::Id::unique("voice-fallback-speech");
            let chunks = data.get_temp::<Vec<String>>(id);
            data.remove::<Vec<String>>(id);
            chunks
        });
        if let Some(chunks) = speech_fallback {
            self.offer_voice_fallback(VoiceFallback::Speech(chunks));
        }
        let dictated = crate::dictation_service::take_result();
        if let Some(result) = dictated {
            let target = self.dictation_target.take();
            match (result, target, self.tabs.get(self.active)) {
                (Ok(text), Some(target), Some(tab))
                    if tab.id() == target.tab
                        && tab.document.path == target.path
                        && tab.document.text == target.source
                        && matches!(tab.view, View::Live | View::Source | View::Split) =>
                {
                    self.editor.insert_dictation(tab, text, target.selection);
                    ctx.request_repaint();
                }
                (Ok(_), _, _) => {
                    self.error =
                        Some("The note changed while dictating; no text was inserted.".into())
                }
                (Err(error), _, _) => self.error = Some(error),
            }
        }
        let result = self
            .reveal_result
            .as_ref()
            .and_then(|receiver| match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                    "The file-manager request was interrupted. Try again.".into(),
                )),
            });
        if let Some(result) = result {
            self.reveal_result = None;
            match result {
                Ok(()) => self.status = "Revealed in system file manager".into(),
                Err(error) => {
                    self.status.clear();
                    eprintln!("File-manager request failed: {error}");
                    self.error = Some(
                        "Could not reveal this item in the system file manager. Try again.".into(),
                    );
                }
            }
        }
        #[cfg(unix)]
        let launches: Vec<_> = self
            .launches
            .as_ref()
            .map(|launches| launches.try_iter().collect())
            .unwrap_or_default();
        #[cfg(unix)]
        for crate::instance::Request {
            path,
            token,
            fragment,
            shown,
        } in launches
        {
            let kind = |path: &Path| {
                if path.is_dir() {
                    rustidian::native_picker::Kind::Folder
                } else {
                    rustidian::native_picker::Kind::File
                }
            };
            // What is on screen stays. A file of another vault opens as a tab
            // beside the notes being read, so a second agent's file never
            // replaces the first; a folder of another vault, which has no tab,
            // gets a window of its own.
            let other_vault = path.as_ref().and_then(|path| {
                let kind = kind(path);
                self.resolve_system_selection(kind, path)
                    .ok()
                    .filter(|(root, _)| {
                        self.vault.as_ref().is_some_and(|vault| vault.root != *root)
                    })
                    .map(|_| kind)
            });
            match (&path, other_vault) {
                (Some(path), Some(rustidian::native_picker::Kind::File)) => {
                    eprintln!(
                        "hand-off: {} is another vault; opening a tab",
                        path.display()
                    );
                    crate::window::bring_forward(ctx, frame, token.as_deref());
                    self.showing.push(shown);
                    self.open_guest_tab(path);
                    if let Some(fragment) = fragment
                        && self
                            .tabs
                            .get(self.active)
                            .is_some_and(|tab| tab.document.path == *path)
                    {
                        self.jump_to_anchor(&fragment);
                    }
                    continue;
                }
                (Some(path), Some(rustidian::native_picker::Kind::Folder)) => {
                    eprintln!(
                        "hand-off: {} is another vault; this window stays",
                        path.display()
                    );
                    let _ = shown.send(crate::instance::Reply::Separate);
                    continue;
                }
                _ => {}
            }
            crate::window::bring_forward(ctx, frame, token.as_deref());
            self.showing.push(shown);
            if let Some(path) = path {
                self.open_system_target(kind(&path), path, fragment);
            }
        }
        #[cfg(target_os = "macos")]
        {
            for kind in crate::macos_menu::take_pending() {
                if self.file_actions_enabled() {
                    self.start_open_picker(kind);
                }
            }
            self.pending_uris.extend(crate::macos_url::take_pending());
            if !self.pending_uris.is_empty() {
                if self.vault.is_some() && !self.opening_unlisted() {
                    let urls = std::mem::take(&mut self.pending_uris);
                    for url in urls {
                        self.open_app_uri(&url);
                    }
                    self.ctx
                        .send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    self.ctx
                        .send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                            egui::UserAttentionType::Informational,
                        ));
                } else {
                    self.ctx.request_repaint();
                }
            }
        }
        // A launch exits once this window has the focus. One that waits in
        // vain opens a window of its own instead; see `instance`.
        #[cfg(unix)]
        if !self.showing.is_empty() && ctx.input(|input| input.viewport().focused) == Some(true) {
            for shown in self.showing.drain(..) {
                let _ = shown.send(crate::instance::Reply::Shown);
            }
        }
        if let Some(signal) = crate::window::take_signal() {
            self.quit(ctx, signal);
        }
        if ctx.input(|input| input.viewport().close_requested()) {
            self.on_close_request(ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let frame_started = Instant::now();
        let ctx = ui.ctx().clone();
        if self.view() != View::Read || self.palette != theme::palette::Palette::Custom {
            self.css_reader.stop();
        }
        // Only a running feature consumes frame context; plugins decide that
        // themselves so a vault without an agent gets no `.rustidian` folder.
        self.plugins
            .dispatch(&crate::plugins::PluginEvent::FrameBegin {
                ctx: &ctx,
                vault_root: self.vault.as_ref().map(|vault| vault.root.as_path()),
                input_blocked: self.interaction_blocked(),
            });
        if let Some(due) = self.attention_check {
            let now = Instant::now();
            if now < due {
                ctx.request_repaint_after(due - now);
            } else {
                self.attention_check = None;
                if ctx.input(|input| input.viewport().focused) != Some(true) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                        egui::UserAttentionType::Informational,
                    ));
                }
            }
        }
        if theme::palette::current(&ctx) == theme::palette::Palette::Custom {
            let revision = theme::custom::revision(&ctx);
            let id = egui::Id::unique("applied-custom-theme-revision");
            if ctx.data(|data| data.get_temp::<u64>(id)) != Some(revision) {
                theme::apply_appearance(&ctx, self.appearance);
                ctx.data_mut(|data| data.insert_temp(id, revision));
            }
        }
        theme::refresh_theme_fonts(&ctx, &self.fonts, &mut self.missing_fonts);
        self.dark = ctx.theme() == egui::Theme::Dark;
        crate::ui_probe::metric(
            &ctx,
            "appearance-system",
            if self.appearance == theme::Appearance::System {
                1.0
            } else {
                0.0
            },
        );
        crate::ui_probe::metric(&ctx, "appearance-dark", if self.dark { 1.0 } else { 0.0 });
        let local_graph_open = self.graph.local_open;
        // Event modifiers retain the gesture even if Control was released in
        // this frame. The editor consumes Ctrl+Enter before following its link.
        self.new_tab_gesture = ctx.input(|input| {
            input.events.iter().any(|event| match event {
                egui::Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    modifiers,
                    ..
                } => modifiers.command,
                egui::Event::PointerButton {
                    button,
                    pressed: false,
                    modifiers,
                    ..
                } => modifiers.command || *button == egui::PointerButton::Middle,
                _ => false,
            })
        });
        if self.first_frame {
            // Paint the shell before installing a listing or restoring a session.
            ctx.request_repaint();
        } else if self.rename_job.is_none() {
            self.background(&ctx);
        }
        if crate::table_layout::take_changed(&ctx)
            && let Err(error) = self.write_session()
        {
            self.error = Some(format!("Table widths weren’t saved: {error}"));
        }
        if self.rename_job.is_none() {
            self.shortcuts(&ctx);
        }
        let title = format!(
            "{} — {} — {}",
            self.tabs
                .get(self.active)
                .map(Tab::title)
                .unwrap_or("New tab".into()),
            self.vault.as_ref().map(Vault::name).unwrap_or_default(),
            rustidian::APP_NAME
        );
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
        let file_actions_enabled = self.file_actions_enabled();
        #[cfg(target_os = "macos")]
        {
            crate::macos_menu::set_enabled(file_actions_enabled);
            // A remapped shortcut is handled by the app's own key handler, so
            // the menu item must not keep the default chord.
            crate::macos_menu::set_default_shortcut(
                rustidian::native_picker::Kind::File,
                !hotkeys::overridden(&ctx, rustidian::commands::OPEN_FILE_SHORTCUT),
            );
            crate::macos_menu::set_default_shortcut(
                rustidian::native_picker::Kind::Folder,
                !hotkeys::overridden(&ctx, rustidian::commands::OPEN_FOLDER_SHORTCUT),
            );
        }
        #[cfg(not(target_os = "macos"))]
        if let Some(kind) = crate::window::title_bar(ui, &self.window_title, file_actions_enabled) {
            self.start_open_picker(kind);
        }
        let mut status_text_right = 0.0;
        let mut status_controls_left = ctx.content_rect().right();
        let failed_tab = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.autosave_failed && tab.document.dirty())
            .min_by_key(|(index, tab)| (*index != self.active, std::cmp::Reverse(tab.edited_at)))
            .map(|(index, _)| index);
        let mut save_copy = false;
        let status = egui::Panel::bottom("status")
            .exact_size(28.0)
            .resizable(false)
            .frame(egui::Frame::NONE.fill(ui.visuals().panel_fill))
            .show(ui, |ui| {
                ui.spacing_mut().interact_size.y = 20.0;
                ui.spacing_mut().button_padding.y = 0.0;
                ui.horizontal_centered(|ui| {
                    ui.add_space(theme::space::S);
                    let message = ui
                        .add_sized(
                            egui::vec2((ctx.content_rect().width() * 0.18).min(200.0), 18.0),
                            egui::Label::new(RichText::new(&self.status).size(11.0).weak())
                                .halign(egui::Align::Min)
                                .truncate(),
                        )
                        .on_hover_text(&self.status);
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("status:{}", self.status),
                        message.rect,
                    );
                    status_text_right = message.rect.right();
                    if self.loading.is_some() && self.vault_listed {
                        // Non-blocking: the vault is usable while its content index builds.
                        let spinner = ui.add(egui::Spinner::new().size(12.0));
                        crate::ui_probe::record(ui.ctx(), "vault-indexing-indicator", spinner.rect);
                        let progress = self.index_progress_text();
                        let label = ui.label(RichText::new(progress).size(11.0).weak());
                        crate::ui_probe::record(ui.ctx(), "vault-indexing-progress", label.rect);
                        status_text_right = label.rect.right();
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(theme::space::M);
                        if let Some(index) = failed_tab {
                            let copy = ui.small_button("Save a copy…").on_hover_text(format!(
                                "Save a copy of {}",
                                self.tabs[index].document.title()
                            ));
                            crate::ui_probe::record(ui.ctx(), "error-save-copy", copy.rect);
                            save_copy = copy.clicked();
                        }
                        if self
                            .tabs
                            .get(self.active)
                            .is_some_and(|tab| tab.document.is_image() && tab.view != View::Graph)
                        {
                            ui.label(RichText::new("Image").size(11.0).weak());
                            status_controls_left = ui.cursor().right();
                            return;
                        }
                        if let Some(tab) = self.tabs.get(self.active)
                            && (tab.pages.is_some() || tab.document.loading().is_some())
                        {
                            if let Some(load) = tab.document.loading() {
                                ui.weak(if matches!(load.result.get(), Some(Err(_))) {
                                    "Unavailable"
                                } else {
                                    "Opening…"
                                });
                            } else {
                                ui.weak(format!("{} bytes", tab.document.text.len()));
                            }
                            status_controls_left = ui.cursor().right();
                            return;
                        }
                        if self.editor_preferences.show_mode {
                            self.show_view_mode(ui);
                        }
                        if let Some(tab) = self.tabs.get(self.active)
                            && self.view() != View::Graph
                        {
                            let document = &tab.document;
                            if let Some(range) = self.editor.selection_range(tab) {
                                let range = range.as_sorted_char_range();
                                let byte_of = |character: usize| {
                                    document
                                        .text
                                        .char_indices()
                                        .nth(character)
                                        .map_or(document.text.len(), |(byte, _)| byte)
                                };
                                let selected =
                                    &document.text[byte_of(range.start.0)..byte_of(range.end.0)];
                                let label = ui.label(
                                    RichText::new(format!(
                                        "{} words   {} characters selected",
                                        selected.split_whitespace().count(),
                                        selected.chars().count()
                                    ))
                                    .size(11.0)
                                    .weak(),
                                );
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    "status-selection-count",
                                    label.rect,
                                );
                            }
                            let id = egui::Id::unique("document-counts");
                            let key = (
                                tab.id(),
                                document.saved_revision(),
                                tab.edited_at,
                                document.text.len(),
                            );
                            type Counts = ((u64, u64, Option<Instant>, usize), usize, usize);
                            let (words, characters) = match ui
                                .ctx()
                                .data(|data| data.get_temp::<Counts>(id))
                            {
                                Some((old, words, characters)) if old == key => (words, characters),
                                _ => {
                                    let words = document.text.split_whitespace().count();
                                    let characters = document.text.chars().count();
                                    ui.ctx().data_mut(|data| {
                                        data.insert_temp::<Counts>(id, (key, words, characters))
                                    });
                                    (words, characters)
                                }
                            };
                            ui.label(
                                RichText::new(format!("{words} words   {characters} characters"))
                                    .size(11.0)
                                    .weak(),
                            );
                            let saving = self.autosave.busy(tab.id())
                                || self.storage.conflict_writing(tab.id());
                            if !document.is_blank() {
                                let (state, color) = if saving {
                                    ("Saving…", theme::accent(ui))
                                } else if document.dirty() {
                                    ("Unsaved", theme::accent(ui))
                                } else {
                                    ("Saved", ui.visuals().weak_text_color())
                                };
                                let label = ui.label(RichText::new(state).size(11.0).color(color));
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    format!("note-save:{state}"),
                                    label.rect,
                                );
                            }
                        }
                        status_controls_left = ui.cursor().right();
                    });
                });
            });
        crate::ui_probe::record(ui.ctx(), "status-bar", status.response.rect);
        if save_copy && let Some(index) = failed_tab {
            self.active = index;
            self.ask(Dialog::SaveCopy);
        }
        if self.plugins.fullscreen_panel_tab() == Some(self.right_tab) && self.show_right {
            egui::CentralPanel::default().show(ui, |ui| {
                if let Some(ordinal) =
                    (self.right_tab as usize).checked_sub(crate::plugins::CORE_PANEL_COUNT)
                {
                    let font = ui
                        .scope(|ui| {
                            theme::document_style(ui, self.document_font_size);
                            egui::TextStyle::Monospace.resolve(ui.style())
                        })
                        .inner;
                    let context = crate::plugins::PanelContext {
                        vault_root: self.vault.as_ref().map(|vault| vault.root.as_path()),
                        monospace_font: font,
                    };
                    self.plugins.show_panel(ordinal, ui, context);
                }
            });
        } else {
            self.ribbon(ui);
            self.sidebar(ui);
            self.details(ui);
            self.content(ui);
        }
        if let Some(query) = self.editor.search_request.take() {
            self.search = query;
            self.show_left = true;
            self.searching = true;
            self.show_bookmarks = false;
            self.search_focus = true;
            self.editor.focus = false;
        }
        if !ctx.input(|input| input.pointer.any_down())
            && (self.graph.take_changed() || local_graph_open != self.graph.local_open)
            && let Err(error) = self.write_session()
        {
            self.error = Some(format!("Graph settings weren’t saved: {error}"));
        }
        self.show_page_preview(&ctx);
        self.dialogs(&ctx);
        if let Some(error) = self.editor.error.take() {
            self.error = Some(error);
        }
        // Apply this frame's text events before saving. Ctrl+S can arrive in
        // the same frame as the final characters of a fast typing burst.
        if self.rename_job.is_none()
            && self.pending.is_none()
            && !self.open_picker.active()
            && !self.opening_unlisted()
            && !self.vault_manager.open
            && !self.workspace_manager.open
            && !self.recovery_manager.active()
            && !self.file_move.active()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, Key::S))
        {
            self.save(self.active);
        }
        if let Some(error) = self.error.take() {
            crate::notices::report(&ctx, error);
        }
        let fallback = self
            .voice_fallback
            .as_ref()
            .map(|fallback| (fallback.message(), fallback.setup().0));
        let notice_rect = egui::Rect::from_min_max(
            egui::pos2(
                status_text_right + theme::space::L,
                status.response.rect.top(),
            ),
            egui::pos2(
                status_controls_left - theme::space::S,
                status.response.rect.bottom(),
            ),
        );
        let notice_action = crate::notices::show(&ctx, notice_rect, fallback);
        if !notice_action.voice {
            self.voice_fallback = None;
        } else if let Some(fallback) = self.voice_fallback.clone() {
            if notice_action.hosted {
                self.use_hosted_voice(fallback);
            } else if notice_action.setup {
                ctx.open_url(egui::OpenUrl::new_tab(fallback.setup().1));
                self.voice_fallback = None;
            }
        }
        crate::ui_probe::frame_time(&ctx, frame_started);
        if frame_started.elapsed() > Duration::from_millis(300) {
            eprintln!(
                "slow: a whole frame took {} ms (active note {} bytes)",
                frame_started.elapsed().as_millis(),
                self.tabs
                    .get(self.active)
                    .map_or(0, |tab| tab.document.text.len())
            );
        }
        crate::ui_probe::flush(&ctx);
        if self.first_frame {
            eprintln!(
                "first_ui_frame_prepared_us={}",
                self.started.elapsed().as_micros()
            );
            crate::phase_log::mark("first_ui_frame");
            self.first_frame = false;
        }
    }
}

/// What is open in the window; any open surface disables the File actions.
#[derive(Default)]
struct FileActionState {
    dialog: bool,
    pending: bool,
    loading: bool,
    picker: bool,
    vault_manager: bool,
    workspace_manager: bool,
    recovery: bool,
    file_move: bool,
}

impl FileActionState {
    fn enabled(&self) -> bool {
        !self.dialog
            && !self.pending
            && !self.loading
            && !self.picker
            && !self.vault_manager
            && !self.workspace_manager
            && !self.recovery
            && !self.file_move
    }
}

impl NotesApp {
    /// Whether the File actions (Open file, Open folder) are available now:
    /// disabled while any dialog, picker, pending change or manager is open.
    fn file_actions_enabled(&self) -> bool {
        FileActionState {
            dialog: self.dialog.is_some(),
            pending: self.pending.is_some(),
            loading: self.opening_unlisted(),
            picker: self.open_picker.active(),
            vault_manager: self.vault_manager.open,
            workspace_manager: self.workspace_manager.open,
            recovery: self.recovery_manager.active(),
            file_move: self.file_move.active(),
        }
        .enabled()
    }

    fn toggle_floating_button(&mut self, ctx: &egui::Context) {
        let before = self.voice.clone();
        self.voice.floating_button_hidden = !self.voice.floating_button_hidden;
        if let Some(base) = rustidian::voice_account::state_base()
            && let Err(error) = self.voice.save(&base)
            && !voice_ui::reload_voice_settings_on_conflict(&mut self.voice, &error)
        {
            self.voice = before;
            return;
        }
        crate::read_aloud_service::sync_floating_config(&self.voice);
        self.status = if self.voice.floating_button_hidden {
            "Floating read aloud button hidden".into()
        } else {
            "Floating read aloud button shown".into()
        };
        ctx.request_repaint();
    }

    fn plugin_command_available(&self, command: &str) -> bool {
        if command == rustidian::commands::OPEN_AGENT {
            return self.plugins.is_loaded("agent");
        }
        if command == "Excalidraw: Create new drawing" {
            return self.plugins.is_loaded("drawing");
        }
        if command.starts_with("Read aloud:") {
            return self.plugins.is_loaded("read-aloud");
        }
        true
    }

    /// Open a plugin panel in the right sidebar beside the open note.
    fn open_panel(&mut self, id: &str) -> bool {
        let Some(panel_tab) = self.plugins.panel_tab(id) else {
            return false;
        };
        self.show_right = true;
        self.right_tab = panel_tab;
        if self.sidebar_widths[1] < 360.0 {
            self.sidebar_widths[1] = 380.0;
            self.restore_sidebars[1] = true;
        }
        self.plugins.focus_panel(id);
        self.editor.focus = false;
        self.page_preview.close();
        self.ctx.request_repaint();
        true
    }

    /// Whether the Agent panel currently owns the whole central area.
    fn agent_fullscreen(&mut self) -> bool {
        let agent_tab = self.plugins.panel_tab("agent");
        agent_tab.is_some() && self.plugins.fullscreen_panel_tab() == agent_tab
    }

    /// The Agent terminal lives in the right sidebar beside the open note.
    fn open_agent(&mut self) {
        if self.vault.is_none() {
            self.error = Some("Open a vault before using the agent.".into());
            return;
        }
        if !self.open_panel("agent") {
            self.error = Some("The Agent feature is not available.".into());
        }
    }

    fn plugin_menu_action(&mut self, response: &egui::Response, id: &str) {
        match plugin_menu(response, id) {
            Some(PluginAction::Disable) => self.set_plugin_enabled(id, false),
            Some(PluginAction::Remove) => self.set_plugin_installed(id, false),
            None => {}
        }
    }
}

enum PluginAction {
    Disable,
    Remove,
}

fn plugin_menu(response: &egui::Response, id: &str) -> Option<PluginAction> {
    let mut action = None;
    response.context_menu(|ui| {
        theme::menu_style(ui);
        action = plugin_items(ui, id);
    });
    action
}

fn plugin_items(ui: &mut egui::Ui, id: &str) -> Option<PluginAction> {
    let mut action = None;
    let item = theme::compact_text_button(ui, "Disable");
    crate::ui_probe::record(ui.ctx(), format!("plugin-disable:{id}"), item.rect);
    if item.clicked() {
        action = Some(PluginAction::Disable);
        ui.close();
    }
    let item = theme::compact_text_button(ui, "Uninstall");
    crate::ui_probe::record(ui.ctx(), format!("plugin-remove:{id}"), item.rect);
    if item.clicked() {
        action = Some(PluginAction::Remove);
        ui.close();
    }
    action
}

fn shortcut_key(key: &str) -> Option<Key> {
    Some(match key {
        "A" => Key::A,
        "B" => Key::B,
        "C" => Key::C,
        "D" => Key::D,
        "E" => Key::E,
        "F" => Key::F,
        "G" => Key::G,
        "H" => Key::H,
        "I" => Key::I,
        "J" => Key::J,
        "K" => Key::K,
        "L" => Key::L,
        "M" => Key::M,
        "N" => Key::N,
        "O" => Key::O,
        "P" => Key::P,
        "Q" => Key::Q,
        "R" => Key::R,
        "S" => Key::S,
        "T" => Key::T,
        "U" => Key::U,
        "V" => Key::V,
        "W" => Key::W,
        "X" => Key::X,
        "Y" => Key::Y,
        "Z" => Key::Z,
        "0" => Key::Num0,
        "1" => Key::Num1,
        "2" => Key::Num2,
        "3" => Key::Num3,
        "4" => Key::Num4,
        "5" => Key::Num5,
        "6" => Key::Num6,
        "7" => Key::Num7,
        "8" => Key::Num8,
        "9" => Key::Num9,
        "F1" => Key::F1,
        "F2" => Key::F2,
        "F3" => Key::F3,
        "F4" => Key::F4,
        "F5" => Key::F5,
        "F6" => Key::F6,
        "F7" => Key::F7,
        "F8" => Key::F8,
        "F9" => Key::F9,
        "F10" => Key::F10,
        "F11" => Key::F11,
        "F12" => Key::F12,
        _ => return None,
    })
}

fn consume_configured_shortcut(ctx: &egui::Context, spec: &str) -> bool {
    let Some((ctrl, shift, alt, super_key, key_name)) =
        rustidian::voice_account::parse_shortcut(spec)
    else {
        return false;
    };
    let Some(key) = shortcut_key(&key_name) else {
        return false;
    };
    if !ctrl && !alt && !super_key && ctx.egui_wants_keyboard_input() {
        return false;
    }
    let mut modifiers = egui::Modifiers::NONE;
    modifiers.ctrl = ctrl;
    modifiers.command = ctrl;
    modifiers.shift = shift;
    modifiers.alt = alt;
    modifiers.mac_cmd = super_key;
    ctx.input_mut(|input| input.consume_key(modifiers, key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
    use std::collections::BTreeMap;

    fn tab_widgets(ui: &mut egui::Ui, pinned: bool, action: &mut TabPointerAction) {
        let (_, rect) = ui.allocate_space(egui::vec2(120.0, 33.0));
        let response = ui.interact(
            rect,
            egui::Id::unique("tab-under-test"),
            egui::Sense::click_and_drag(),
        );
        let cross = egui::Rect::from_center_size(
            rect.right_center() - egui::vec2(16.0, 0.0),
            egui::vec2(24.0, 26.0),
        );
        let closing = ui.interact(
            cross,
            egui::Id::unique("close-tab-under-test"),
            egui::Sense::click(),
        );
        crate::ui_probe::record(ui.ctx(), "tab-full:Notes/Test.md", rect);
        crate::ui_probe::record(ui.ctx(), "close-tab:Notes/Test.md", cross);
        *action = tab_pointer_action(
            closing.clicked(),
            response.clicked_by(egui::PointerButton::Middle)
                || closing.clicked_by(egui::PointerButton::Middle),
            response.clicked(),
            pinned,
        );
    }

    fn frame(ctx: &egui::Context, pinned: bool, events: Vec<Event>, action: &mut TabPointerAction) {
        let output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 60.0))),
                events,
                ..Default::default()
            },
            |ui| tab_widgets(ui, pinned, action),
        );
        output.drop_without_applying_deltas();
    }

    fn probe_bounds(ctx: &egui::Context, pinned: bool) -> BTreeMap<String, [f32; 4]> {
        let mut action = TabPointerAction::None;
        frame(ctx, pinned, vec![], &mut action);
        crate::ui_probe::take(ctx)
    }

    fn rect(bounds: &BTreeMap<String, [f32; 4]>, name: &str) -> Rect {
        let b = bounds.get(name).unwrap_or_else(|| {
            panic!(
                "missing probe {name}; recorded {:?}",
                bounds.keys().collect::<Vec<_>>()
            )
        });
        Rect::from_min_max(Pos2::new(b[0], b[1]), Pos2::new(b[2], b[3]))
    }

    fn button(at: Pos2, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn click(
        ctx: &egui::Context,
        pinned: bool,
        at: Pos2,
        button: PointerButton,
    ) -> TabPointerAction {
        let mut action = TabPointerAction::None;
        frame(ctx, pinned, vec![Event::PointerMoved(at)], &mut action);
        frame(
            ctx,
            pinned,
            vec![self::button(at, button, true)],
            &mut action,
        );
        frame(
            ctx,
            pinned,
            vec![self::button(at, button, false)],
            &mut action,
        );
        action
    }

    #[test]
    fn middle_click_closes_unpinned_tab_without_activating_it() {
        let ctx = egui::Context::default();
        let bounds = probe_bounds(&ctx, false);
        let at = rect(&bounds, "tab-full:Notes/Test.md").center();
        let action = click(&ctx, false, at, PointerButton::Middle);
        assert_eq!(action, TabPointerAction::Close);
        assert_ne!(action, TabPointerAction::Activate);

        // Control: a primary click on the same tab still activates it.
        let ctx = egui::Context::default();
        let bounds = probe_bounds(&ctx, false);
        let at = rect(&bounds, "tab-full:Notes/Test.md").center();
        assert_eq!(
            click(&ctx, false, at, PointerButton::Primary),
            TabPointerAction::Activate
        );
    }

    #[test]
    fn middle_click_leaves_pinned_tab_unaffected() {
        let ctx = egui::Context::default();
        let bounds = probe_bounds(&ctx, true);
        let at = rect(&bounds, "tab-full:Notes/Test.md").center();
        assert_eq!(
            click(&ctx, true, at, PointerButton::Middle),
            TabPointerAction::None
        );

        // Control: the cross on a pinned tab still unpins with a primary click.
        let ctx = egui::Context::default();
        let bounds = probe_bounds(&ctx, true);
        let cross = rect(&bounds, "close-tab:Notes/Test.md").center();
        assert_eq!(
            click(&ctx, true, cross, PointerButton::Primary),
            TabPointerAction::Unpin
        );
    }

    #[test]
    fn middle_click_on_dirty_tab_routes_through_close_confirmation() {
        let ctx = egui::Context::default();
        let bounds = probe_bounds(&ctx, false);
        let at = rect(&bounds, "tab-full:Notes/Test.md").center();
        assert_eq!(
            click(&ctx, false, at, PointerButton::Middle),
            TabPointerAction::Close
        );

        let dirty = Tab::new(Document::new(PathBuf::from("Notes/Dirty.md")));
        assert!(dirty.document.dirty());
        assert!(matches!(
            close_tab_pending(&dirty, false),
            Some(Pending::CloseTab(id)) if id == dirty.id()
        ));
        let clean = Tab::new(Document::provisional(
            PathBuf::from("Notes/Clean.md"),
            "# Clean\n".to_owned(),
        ));
        assert!(!clean.document.dirty());
        assert!(close_tab_pending(&clean, false).is_none());
    }

    #[test]
    fn middle_click_close_keeps_the_active_tab() {
        let tabs = [
            Tab::new(Document::provisional(
                PathBuf::from("Notes/A.md"),
                "# A\n".to_owned(),
            )),
            Tab::new(Document::provisional(
                PathBuf::from("Notes/B.md"),
                "# B\n".to_owned(),
            )),
            Tab::new(Document::provisional(
                PathBuf::from("Notes/C.md"),
                "# C\n".to_owned(),
            )),
        ];
        let active = 1;
        let active_id = tabs[active].id();

        // Middle-click a tab to the right of the active one.
        let ctx = egui::Context::default();
        let bounds = probe_bounds(&ctx, false);
        let at = rect(&bounds, "tab-full:Notes/Test.md").center();
        assert_eq!(
            click(&ctx, false, at, PointerButton::Middle),
            TabPointerAction::Close
        );

        let index = 2;
        let remaining: Vec<&Tab> = tabs
            .iter()
            .enumerate()
            .filter(|(position, _)| *position != index)
            .map(|(_, tab)| tab)
            .collect();
        let next_active = close_tab_active(active, index, remaining.len());
        assert_eq!(remaining.len(), 2, "closing a tab removes one tab");
        assert_eq!(
            remaining[next_active].id(),
            active_id,
            "the active tab stays active"
        );
    }
}

#[cfg(test)]
mod file_action_tests {
    use super::*;

    #[test]
    fn file_actions_are_disabled_while_a_dialog_is_open() {
        assert!(FileActionState::default().enabled());
        assert!(
            !FileActionState {
                dialog: true,
                ..Default::default()
            }
            .enabled()
        );
        assert!(
            !FileActionState {
                pending: true,
                ..Default::default()
            }
            .enabled()
        );
        assert!(
            !FileActionState {
                loading: true,
                ..Default::default()
            }
            .enabled()
        );
        assert!(
            !FileActionState {
                picker: true,
                ..Default::default()
            }
            .enabled()
        );
        assert!(
            !FileActionState {
                vault_manager: true,
                ..Default::default()
            }
            .enabled()
        );
        assert!(
            !FileActionState {
                workspace_manager: true,
                ..Default::default()
            }
            .enabled()
        );
        assert!(
            !FileActionState {
                recovery: true,
                ..Default::default()
            }
            .enabled()
        );
        assert!(
            !FileActionState {
                file_move: true,
                ..Default::default()
            }
            .enabled()
        );
    }

    #[test]
    fn cancelling_a_switch_resumes_the_listed_vaults_open_mode() {
        let listed_root = PathBuf::from("/home");
        // A loose file beside the default vault opens its folder for one file.
        let mut open = VaultOpenMode {
            for_file: true,
            startup_document: Some(OpenDocument {
                path: PathBuf::from("info.md"),
                fragment: None,
            }),
            explicit: false,
        };
        let listed = ListedVault::capture(listed_root.clone(), &open);
        // Installing the listing consumed the startup document.
        open.startup_document = None;
        // A folder switch overwrites the pending mode before its listing lands.
        open = VaultOpenMode::from_request(&VaultRequest {
            root: PathBuf::from("/other"),
            document: None,
            explicit: true,
        });
        // Closing the chooser cancels the uncommitted switch: the listed vault's
        // own mode is restored, so the resumed index keeps for_file = true and
        // the default vault and sibling projects stay out of its results.
        let restored = listed.resume_mode();
        assert!(restored.for_file);
        assert!(restored.startup_document.is_none());
        assert!(!restored.explicit);
        assert_eq!(listed.root, listed_root);
        assert_ne!(restored, open);
    }

    #[test]
    fn a_failed_switch_resumes_the_listed_vaults_open_mode() {
        let listed = ListedVault::capture(
            PathBuf::from("/home"),
            &VaultOpenMode {
                for_file: true,
                startup_document: None,
                explicit: false,
            },
        );
        // A pending switch overwrote the open mode before its listing failed.
        let mut open = VaultOpenMode::from_request(&VaultRequest {
            root: PathBuf::from("/other"),
            document: None,
            explicit: true,
        });
        // The failure path clears the pending document and explicit flag, then
        // resumes the listed vault with its own mode.
        open.startup_document = None;
        open.explicit = false;
        let restored = listed.resume_mode();
        assert!(restored.for_file);
        assert!(restored.startup_document.is_none());
        assert!(!restored.explicit);
        assert_ne!(restored, open);
    }
}
