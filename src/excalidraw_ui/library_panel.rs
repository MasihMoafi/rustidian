//! Reusable native diagram fragments, using Excalidraw's portable library format.
use super::*;
use rustidian::excalidraw::library;

#[derive(Default)]
pub(super) struct State {
    pub open: bool,
    pub pending: Option<Value>,
    items: Vec<Value>,
    query: String,
    error: Option<String>,
    removed: Option<Value>,
    picker: rustidian::native_picker::Picker,
}

impl State {
    pub(super) fn picker_active(&self) -> bool {
        self.picker.active()
    }
}

fn storage() -> Result<PathBuf, String> {
    rustidian::vaults::location()
        .and_then(|path| {
            path.parent()
                .map(|p| p.join("drawing-library.excalidrawlib"))
        })
        .ok_or_else(|| "Cannot locate library storage.".to_owned())
}

fn matches_query(entry: &Value, query: &str) -> bool {
    let matches = |s: &str| s.to_lowercase().contains(query);
    query.is_empty()
        || entry["name"].as_str().is_some_and(matches)
        || entry["elements"].as_array().is_some_and(|elements| {
            elements.iter().any(|e| {
                ["originalText", "text", "name", "type"]
                    .iter()
                    .any(|key| e[*key].as_str().is_some_and(matches))
            })
        })
}

pub(super) fn open(state: &mut ExcalidrawViewState) {
    state.library.query.clear();
    state.library.open = true;
    match storage().and_then(|path| library::read(&path)) {
        Ok(items) => {
            state.library.items = items;
            state.library.error = None;
        }
        Err(error) => state.library.error = Some(error),
    }
}

fn change(state: &mut State, update: impl FnOnce(&mut Vec<Value>)) -> bool {
    match storage().and_then(|path| library::update(&path, update)) {
        Ok(items) => {
            state.items = items;
            state.error = None;
            true
        }
        Err(error) => {
            state.error = Some(error);
            false
        }
    }
}

pub(super) fn add(state: &mut ExcalidrawViewState, elements: &[Value], files: &Value) {
    let ids = duplication_ids(elements, &state.selected);
    let selected: Vec<_> = elements
        .iter()
        .filter(|e| visible(e) && selected(e, &ids))
        .cloned()
        .collect();
    if selected.is_empty() {
        return;
    }
    let files = clipboard_files(&selected, files);
    let entry = library::item(selected, files);
    change(&mut state.library, |items| {
        library::merge(items, vec![entry])
    });
    state.library.query.clear();
    state.library.open = true;
}

fn button(ui: &mut egui::Ui, text: &str, name: &str) -> bool {
    let response = ui.button(text);
    crate::ui_probe::record(
        ui.ctx(),
        format!("drawing-library:{name}"),
        response.rect.intersect(ui.clip_rect()),
    );
    response.clicked()
}

pub(super) fn show(
    ui: &mut egui::Ui,
    rect: Rect,
    state: &mut ExcalidrawViewState,
    elements: &[Value],
    drawing: &Drawing,
    document: &Document,
    root: &Path,
) {
    if let Some(result) = state.library.picker.poll() {
        match result {
            Ok(Some(path)) => match library::import(&path) {
                Ok(items) => {
                    change(&mut state.library, |current| library::merge(current, items));
                }
                Err(error) => state.library.error = Some(error),
            },
            Ok(None) => {}
            Err(error) => state.library.error = Some(error),
        }
    }
    if !state.library.open {
        return;
    }
    egui::Area::new(ui.scope_id().with("drawing-library"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::RIGHT_TOP)
        .fixed_pos(rect.right_top() + egui::vec2(-12.0, 62.0))
        .show(ui.ctx(), |ui| {
            chrome::compact(ui);
            // Areas remember their previous content size. A short/empty library
            // must not permanently constrain the list when it grows or reopens.
            ui.set_max_height((rect.bottom() - ui.max_rect().top() - 64.0).max(120.0));
            egui::Frame::popup(ui.style()).inner_margin(12).show(ui, |ui| {
                ui.set_width(260.0);
                ui.horizontal(|ui| {
                    ui.strong("Library");
                    if button(ui, "Close", "close") { state.library.open = false; }
                });
                ui.horizontal(|ui| {
                    if button(ui, "Import…", "import")
                        && let Err(error) = state.library.picker.start(rustidian::native_picker::Kind::File, Some(root), "Import Excalidraw library") {
                        state.library.error = Some(error);
                    }
                    if button(ui, "Export", "export") {
                        let result = (|| {
                            use std::io::Write;
                            let path = unique_export_path(root, document, "excalidrawlib","");
                            let bytes = library::serialize(&state.library.items)?;
                            let mut file = std::fs::OpenOptions::new().create_new(true).write(true).open(&path).map_err(|e| e.to_string())?;
                            file.write_all(&bytes).map_err(|e| e.to_string())?;
                            Ok::<_, String>(path)
                        })();
                        match result {
                            Ok(path) => crate::notices::once(ui.ctx(), "drawing-library-export", format!("Exported {}", path.display())),
                            Err(error) => state.library.error = Some(error),
                        }
                    }
                });
                if state.library.picker.active() && button(ui, "Cancel import", "cancel-import") { state.library.picker.cancel(); }
                if !state.selected.is_empty() && button(ui, "Add selection", "add") { add(state, elements, &drawing.data["files"]); }
                if let Some(removed) = state.library.removed.clone()
                    && button(ui, "Undo removal", "undo-remove")
                    && change(&mut state.library, |items| library::merge(items, vec![removed])) {
                    state.library.removed = None;
                }
                if let Some(error) = &state.library.error {
                    let message=ui.colored_label(ui.visuals().error_fg_color, error);
                    crate::ui_probe::record(ui.ctx(),"drawing-library:error",message.rect);
                }
                if state.library.items.is_empty() { ui.label("Select objects on the canvas and add them here, or import an Excalidraw library."); }
                let search = ui.add(egui::TextEdit::singleline(&mut state.library.query)
                    .hint_text("Search library").desired_width(f32::INFINITY));
                crate::ui_probe::record(ui.ctx(), "drawing-library:search", search.rect);
                let query = state.library.query.trim().to_lowercase();
                let mut found = false;
                let mut insert = None;
                let mut remove = None;
                egui::ScrollArea::vertical().max_height((rect.height()-240.0).max(120.0)).show(ui, |ui| {
                    for (index, entry) in state.library.items.iter().enumerate() {
                        if !matches_query(entry, &query) { continue; }
                        found = true;
                        ui.push_id(index, |ui| {
                            let (tile, response) = ui.allocate_exact_size(egui::vec2(248.0, 112.0), Sense::click());
                            ui.painter().rect_filled(tile, 6.0, if response.hovered() { chrome::hover_fill(ui.visuals().dark_mode) } else { Color32::WHITE });
                            if let Some(parts) = entry["elements"].as_array()
                                && let Some(bounds) = parts.iter().map(bounds).reduce(|a,b| a.union(b)) {
                                let zoom = ((tile.width()-24.0)/bounds.width().max(1.0)).min((tile.height()-24.0)/bounds.height().max(1.0)).min(1.0);
                                let pan = tile.size()/2.0 - bounds.center().to_vec2()*zoom;
                                let preview = ExcalidrawViewState { zoom, pan, ..Default::default() };
                                ui.scope(|ui| {
                                    ui.set_clip_rect(tile);
                                    for element in parts { paint(ui, tile, &preview, element, &entry["files"]); }
                                });
                            }
                            crate::ui_probe::record(ui.ctx(), format!("drawing-library:item:{index}"), tile.intersect(ui.clip_rect()));
                            if response.clicked() { insert = Some(entry.clone()); }
                            ui.horizontal(|ui| {
                                ui.label(entry["name"].as_str().map(str::to_owned).unwrap_or_else(|| format!("Item {}", index+1)));
                                if button(ui, "Remove", &format!("remove:{index}")) { remove = Some(entry.clone()); }
                            });
                        });
                    }
                });
                if !found && !query.is_empty() { ui.label("No matching items"); }
                if let Some(entry) = insert {
                    state.library.pending = Some(entry);
                    state.library.open = false;
                    state.selected.clear(); state.point_edit = None; state.crop_edit = None;
                    state.tool = Tool::Select;
                }
                if let Some(entry) = remove {
                    let id = entry["id"].clone();
                    if change(&mut state.library, |items| items.retain(|item| item["id"] != id)) { state.library.removed = Some(entry); }
                }
                crate::ui_probe::record(ui.ctx(), "drawing-library-panel", ui.min_rect());
            });
        });
}
