pub mod assets;
pub mod autosave;
pub mod bookmarks;
pub mod callouts;
pub mod commands;
pub mod dataview;
pub mod editor;
pub mod elsewhere;
pub mod excalidraw;
pub mod explorer_order;
pub mod folding;
pub mod frecency;
pub mod graph;
pub mod graph_layout;
pub mod highlight;
pub mod home_note;
pub mod html_import;
pub mod html_layout;
pub mod inline_style;
pub mod math;
pub mod metadata;
pub mod native_picker;
pub mod navigation;
pub mod note_aids;
pub mod operations;
pub mod paged;
pub mod paths;
pub mod phase_log;
pub mod query;
pub mod recovery;
pub mod recovery_capture;
pub mod search;
pub mod shared_behavior;
#[cfg(feature = "sidebar-sdk")]
pub mod sidebar;
pub mod speech_text;
pub mod structure;
pub mod tab;
pub mod tables;
pub mod terminal;
pub mod url_scheme;
pub mod vault;
pub mod vaults;
pub mod voice_account;
pub mod watcher;
pub mod workspaces;

pub const APP_NAME: &str = "Rustidian";

// Share the desktop host's fonts, controls and native test probes with panels.
// These modules also compile in binaries that refer to this library by name.
#[cfg(feature = "sidebar-sdk")]
extern crate self as rustidian;
#[cfg(feature = "sidebar-sdk")]
mod font_assets;
#[cfg(feature = "sidebar-sdk")]
#[allow(dead_code)]
mod svg_loader;
#[cfg(feature = "sidebar-sdk")]
#[allow(dead_code, unused_imports)]
mod theme;
#[cfg(feature = "sidebar-sdk")]
#[allow(dead_code)]
mod ui_probe;
