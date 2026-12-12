use crate::file_tree::FileAction;
use eframe::egui::{self, Key, Modifiers};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Clone, Default)]
struct Selection {
    root: PathBuf,
    clipboard: Option<Clipboard>,
    paths: BTreeSet<PathBuf>,
    anchor: Option<PathBuf>,
    active: Option<PathBuf>,
    order: Vec<PathBuf>,
    seen: Vec<PathBuf>,
    focus: Option<egui::Id>,
}

fn id() -> egui::Id {
    egui::Id::unique("explorer-selection")
}
fn update<T>(ctx: &egui::Context, change: impl FnOnce(&mut Selection) -> T) -> T {
    ctx.data_mut(|data| change(data.get_temp_mut_or_default(id())))
}

pub fn begin(ctx: &egui::Context, active: Option<&Path>) {
    let active = active.filter(|path| !path.as_os_str().is_empty());
    update(ctx, |state| {
        if state.active.as_deref() != active {
            state.paths.clear();
            state.paths.extend(active.map(Path::to_owned));
            state.anchor = active.map(Path::to_owned);
            state.active = active.map(Path::to_owned);
        }
        state.seen.clear();
    });
}

pub fn record(ctx: &egui::Context, paths: impl IntoIterator<Item = PathBuf>) -> usize {
    update(ctx, |state| {
        state.seen.extend(paths);
        state.seen.len()
    })
}

pub fn truncate(ctx: &egui::Context, count: usize) {
    update(ctx, |state| state.seen.truncate(count));
}

pub fn contains(ctx: &egui::Context, path: &Path) -> bool {
    update(ctx, |state| state.paths.contains(path))
}

pub fn prepare_drag(ctx: &egui::Context, path: &Path) -> Vec<PathBuf> {
    update(ctx, |state| {
        if !state.paths.contains(path) {
            state.paths.clear();
            state.paths.insert(path.to_owned());
            state.anchor = Some(path.to_owned());
        }
    });
    roots(ctx)
}

pub fn moved(ctx: &egui::Context, source: &Path, destination: &Path) {
    let relocate = |path: &Path| rustidian::paths::moved_path(path, source, destination, true);
    update(ctx, |state| {
        state.paths = std::mem::take(&mut state.paths)
            .into_iter()
            .map(|path| relocate(&path))
            .collect();
        state.anchor = state.anchor.as_deref().map(relocate);
        state.active = state.active.as_deref().map(relocate);
        state.order.clear();
        state.seen.clear();
    });
}

pub fn roots(ctx: &egui::Context) -> Vec<PathBuf> {
    update(ctx, |state| {
        state
            .paths
            .iter()
            .filter(|path| {
                !state
                    .paths
                    .iter()
                    .any(|parent| parent != *path && path.starts_with(parent))
            })
            .cloned()
            .collect()
    })
}

/// Return true when this click changes a selection without opening the note.
pub fn row(ui: &egui::Ui, response: &egui::Response, path: &Path) -> bool {
    let modifiers = ui.input(|input| input.modifiers);
    let clicked = response.clicked();
    let secondary = response.secondary_clicked();
    if clicked {
        response.request_focus();
    }
    let selected = update(ui.ctx(), |state| {
        if secondary {
            if !state.paths.contains(path) {
                state.paths.clear();
                state.paths.insert(path.to_owned());
                state.anchor = Some(path.to_owned());
            }
        } else if clicked {
            state.focus = Some(response.id);
            if modifiers.shift {
                let anchor = state.anchor.as_deref().unwrap_or(path);
                if let (Some(a), Some(b)) = (
                    state.order.iter().position(|p| p == anchor),
                    state.order.iter().position(|p| p == path),
                ) {
                    if !modifiers.command {
                        state.paths.clear();
                    }
                    state
                        .paths
                        .extend(state.order[a.min(b)..=a.max(b)].iter().cloned());
                } else {
                    state.paths.insert(path.to_owned());
                }
            } else if modifiers.command {
                if !state.paths.remove(path) {
                    state.paths.insert(path.to_owned());
                }
                state.anchor = Some(path.to_owned());
            } else {
                state.paths.clear();
                state.paths.insert(path.to_owned());
                state.anchor = Some(path.to_owned());
            }
        }
        state.paths.contains(path)
    });
    if selected {
        crate::ui_probe::record(
            ui.ctx(),
            format!("explorer-selected-path:{}", path.display()),
            response.rect,
        );
    }
    clicked && (modifiers.command || modifiers.shift)
}

#[derive(Clone)]
pub struct Clipboard {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

impl Clipboard {
    fn text(&self) -> String {
        self.paths
            .iter()
            .map(|p| p.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub fn vault(ctx: &egui::Context, root: &Path) {
    update(ctx, |state| {
        if state.root != root {
            *state = Selection {
                root: root.to_owned(),
                ..Selection::default()
            };
        }
    });
}

pub fn stage(ctx: &egui::Context, paths: Vec<PathBuf>, cut: bool) {
    let clipboard = Clipboard { paths, cut };
    ctx.copy_text(clipboard.text());
    update(ctx, |state| state.clipboard = Some(clipboard));
}

pub fn clipboard(ctx: &egui::Context) -> Option<Clipboard> {
    update(ctx, |state| state.clipboard.clone())
}

pub fn clear_cut(ctx: &egui::Context, sources: &[PathBuf]) {
    update(ctx, |state| {
        if state
            .clipboard
            .as_ref()
            .is_some_and(|c| c.cut && c.paths == sources)
        {
            state.clipboard = None;
        }
    });
}

pub fn clipboard_menu(ui: &mut egui::Ui, path: &Path, action: &mut Option<FileAction>) {
    if !path.as_os_str().is_empty() {
        for (name, shortcut, cut) in [("Copy", "Ctrl+C", false), ("Cut", "Ctrl+X", true)] {
            let item = ui.add(egui::Button::new(name).shortcut_text(shortcut));
            crate::ui_probe::record(ui.ctx(), format!("explorer-clipboard:{name}"), item.rect);
            if item.clicked() {
                *action = Some(FileAction::Clipboard {
                    paths: roots(ui.ctx()),
                    cut,
                });
                ui.close();
            }
        }
    }
    let available = update(ui.ctx(), |state| state.clipboard.is_some());
    let paste = ui.add_enabled(
        available,
        egui::Button::new("Paste").shortcut_text("Ctrl+V"),
    );
    crate::ui_probe::record(ui.ctx(), "explorer-clipboard:Paste", paste.rect);
    if paste.clicked() {
        *action = Some(FileAction::Paste(path.to_owned()));
        ui.close();
    }
    ui.separator();
}

fn clipboard_keys(ui: &egui::Ui) -> Option<FileAction> {
    let ctx = ui.ctx();
    let mut action = None;
    let paths = roots(ctx);
    let clip = clipboard(ctx);
    let mut replaced = false;
    ui.input_mut(|input| {
        input.events.retain(|event| {
            let key = match event {
                egui::Event::Copy => Key::C,
                egui::Event::Cut => Key::X,
                egui::Event::Paste(text) => {
                    replaced = clip.as_ref().is_some_and(|c| c.text() != *text);
                    Key::V
                }
                egui::Event::Key {
                    key: k @ (Key::C | Key::X | Key::V),
                    modifiers,
                    pressed: true,
                    repeat: false,
                    ..
                } if modifiers.matches_exact(Modifiers::COMMAND) => *k,
                _ => return true,
            };
            if key == Key::V {
                if clip.is_some() {
                    action = Some(FileAction::Paste(
                        paths.first().cloned().unwrap_or_default(),
                    ));
                }
            } else if !paths.is_empty() {
                action = Some(FileAction::Clipboard {
                    paths: paths.clone(),
                    cut: key == Key::X,
                });
            }
            false
        });
    });
    if replaced {
        update(ctx, |state| state.clipboard = None);
        return None;
    }
    action
}

pub fn menu(ui: &mut egui::Ui, action: &mut Option<crate::file_tree::FileAction>) -> bool {
    let count = update(ui.ctx(), |state| state.paths.len());
    if count < 2 {
        return false;
    }
    ui.label(format!("{count} selected"));
    let move_items = ui.button("Move selected items…");
    crate::ui_probe::record(ui.ctx(), "explorer-move-selected", move_items.rect);
    if move_items.clicked() {
        *action = Some(FileAction::MoveMany(roots(ui.ctx())));
        ui.close();
    }
    let trash = ui.button("Delete selected items…");
    crate::ui_probe::record(ui.ctx(), "explorer-trash-selected", trash.rect);
    if trash.clicked() {
        *action = Some(FileAction::TrashMany(roots(ui.ctx())));
        ui.close();
    }
    true
}

pub fn finish(ui: &egui::Ui) -> Option<crate::file_tree::FileAction> {
    let focus = update(ui.ctx(), |state| state.focus);
    // Opening a file hands focus to the shared sidebar navigation control.
    // Modified clicks and folders can keep focus on the individual row.
    let focused = ui.is_enabled()
        && ui.memory(|memory| {
            memory.has_focus(crate::file_tree::note_list_id())
                || focus.is_some_and(|id| memory.has_focus(id))
        });
    if focused
        && !egui::Popup::is_any_open(ui.ctx())
        && let Some(action) = clipboard_keys(ui)
    {
        return Some(action);
    }
    let all = focused && ui.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::A));
    let trash = focused && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Delete));
    let count = update(ui.ctx(), |state| {
        state.order = std::mem::take(&mut state.seen);
        if all {
            state.paths = state.order.iter().cloned().collect();
        }
        state.paths.len()
    });
    crate::ui_probe::record(
        ui.ctx(),
        format!("explorer-selected:{count}"),
        ui.min_rect(),
    );
    (trash && count > 0).then(|| crate::file_tree::FileAction::TrashMany(roots(ui.ctx())))
}

pub fn select(ctx: &egui::Context, path: &Path) {
    update(ctx, |state| {
        state.paths.clear();
        state.paths.insert(path.to_owned());
        state.anchor = Some(path.to_owned());
        state.focus = None;
        state.order.clear();
        state.seen.clear();
    });
}

pub fn reset(ctx: &egui::Context) {
    update(ctx, |state| *state = Selection::default());
}

pub fn select_root(ctx: &egui::Context, id: egui::Id) {
    update(ctx, |state| {
        state.paths.clear();
        state.anchor = None;
        state.focus = Some(id);
    });
    ctx.memory_mut(|m| m.request_focus(id));
}
