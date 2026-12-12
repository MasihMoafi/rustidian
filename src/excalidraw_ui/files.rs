//! Non-destructive file operations for the drawing plugin.
use super::*;
use rustidian::{excalidraw::embedded, native_picker};
use std::io::{Read, Write};

#[derive(Default)]
pub(super) struct State {
    picker: native_picker::Picker,
    pub open: bool,
    selection: bool,
    background: bool,
    embed: bool,
    scale: u8,
    error: Option<String>,
}

impl State {
    pub fn open_export(&mut self, selected: bool, drawing: &Drawing) {
        let options = &drawing.data["appState"];
        self.selection = selected;
        self.background = options["exportBackground"] != false;
        self.embed = options["exportEmbedScene"] == true;
        self.scale = options["exportScale"].as_u64().unwrap_or(1).clamp(1, 4) as u8;
        self.error = None;
        self.open = true;
    }
}

fn read_scene(path: &Path) -> Result<(Vec<Value>, Value), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err("Choose an ordinary drawing file.".into());
    }
    let mut buffer = Vec::new();
    const MAX: u64 = 64 * 1024 * 1024;
    file.take(MAX + 1)
        .read_to_end(&mut buffer)
        .map_err(|e| e.to_string())?;
    if buffer.len() as u64 > MAX {
        return Err("The drawing file exceeds 64 MB.".into());
    }
    let scene = embedded::read(&buffer)?;
    let elements: Vec<_> = scene["elements"]
        .as_array()
        .ok_or("This file has no scene.")?
        .iter()
        .filter(|e| visible(e))
        .cloned()
        .collect();
    if elements.is_empty() {
        return Err("This scene contains no visible objects.".into());
    }
    let mut ids = std::collections::HashSet::new();
    for element in &elements {
        let id = element["id"]
            .as_str()
            .ok_or("A drawing object has no identifier.")?;
        if id.is_empty() || !ids.insert(id) || !element["type"].is_string() {
            return Err("The drawing contains duplicate or invalid objects.".into());
        }
    }
    let files = clipboard_files(&elements, &scene["files"]);
    Ok((elements, files))
}

pub(super) fn poll(
    ui: &egui::Ui,
    elements: &mut Vec<Value>,
    drawing: &mut Drawing,
    state: &mut ExcalidrawViewState,
    at: Pos2,
) -> bool {
    if state.files.picker.active() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    let Some(result) = state.files.picker.poll() else {
        return false;
    };
    if state.view_mode {
        return false;
    }
    match result.and_then(|path| path.as_deref().map(read_scene).transpose()) {
        Ok(Some((copies, files))) => {
            interaction::choose_tool(state, Tool::Select);
            state.point_edit = None;
            state.selected_points.clear();
            insert_clipboard_elements(elements, drawing, state, copies, files, at)
        }
        Ok(None) => false,
        Err(error) => {
            crate::notices::once(
                ui.ctx(),
                "drawing-import",
                format!("Cannot insert drawing: {error}"),
            );
            false
        }
    }
}

pub(super) fn menu(
    ui: &mut egui::Ui,
    state: &mut ExcalidrawViewState,
    drawing: &Drawing,
    root: &Path,
) {
    if !state.view_mode && action(ui, "Insert drawing…", "insert") {
        if let Err(error) = state.files.picker.start(
            native_picker::Kind::File,
            Some(root),
            "Insert Excalidraw scene",
        ) {
            crate::notices::once(ui.ctx(), "drawing-import", error);
        }
        state.menu_open = false;
    }
    if action(ui, "Export drawing…", "open") {
        state.files.open_export(!state.selected.is_empty(), drawing);
        state.menu_open = false;
    }
}

fn action(ui: &mut egui::Ui, label: &str, id: &str) -> bool {
    let response = ui.button(label);
    crate::ui_probe::record(ui.ctx(), format!("drawing-files:{id}"), response.rect);
    response.clicked()
}

pub(super) fn show(
    ui: &egui::Ui,
    elements: &[Value],
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
    document: &Document,
    root: &Path,
) {
    if !state.files.open {
        return;
    }
    let mut open = true;
    let mut format = None;
    let modal =
        egui::Modal::new(ui.scope_id().with("drawing-export-dialog")).show(ui.ctx(), |ui| {
            ui.heading("Export drawing");
            ui.set_width(296.);
            let settings = &mut state.files;
            if !state.selected.is_empty() {
                let select = ui.checkbox(&mut settings.selection, "Only selected objects");
                crate::ui_probe::record(ui.ctx(), "drawing-files:selected", select.rect);
            }
            let background = ui.checkbox(&mut settings.background, "Background");
            crate::ui_probe::record(ui.ctx(), "drawing-files:background", background.rect);
            let embed = ui.checkbox(&mut settings.embed, "Embed scene");
            crate::ui_probe::record(ui.ctx(), "drawing-files:embed", embed.rect);
            if settings.embed {
                ui.label("Anyone with the image can recover the exported objects.");
            }
            ui.horizontal(|ui| {
                ui.label("PNG scale");
                for size in [1, 2, 3, 4] {
                    let pick = ui.selectable_value(&mut settings.scale, size, format!("{size}×"));
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("drawing-files:scale-{size}"),
                        pick.rect,
                    );
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                for (title, ext) in [("PNG", "png"), ("SVG", "svg"), ("Excalidraw", "excalidraw")] {
                    if action(ui, title, ext) {
                        format = Some(ext);
                    }
                }
            });
            if action(ui, "Cancel", "cancel") {
                open = false;
            }
            if let Some(error) = &settings.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
        });
    if let Some(ext) = format {
        match export(elements, drawing, state, document, root, ext) {
            Ok(path) => {
                crate::notices::once(
                    ui.ctx(),
                    "drawing-export",
                    format!("Exported {}", path.display()),
                );
                open = false;
            }
            Err(error) => state.files.error = Some(error),
        }
    }
    state.files.open = open && !modal.should_close();
}

fn export(
    elements: &[Value],
    drawing: &Drawing,
    state: &ExcalidrawViewState,
    document: &Document,
    root: &Path,
    ext: &str,
) -> Result<PathBuf, String> {
    let settings = &state.files;
    let subset = settings.selection && !state.selected.is_empty();
    let ids = duplication_ids(elements, &state.selected);
    let mut items: Vec<_> = elements
        .iter()
        .filter(|e| visible(e) && (!subset || selected(e, &ids)))
        .cloned()
        .collect();
    if items.is_empty() {
        return Err("Draw or select an object first.".into());
    }
    let mut scene = if subset {
        // Never leak hidden objects, unrelated file data, or custom scene
        // metadata through a selection-only export.
        let omitted: Vec<_> = elements
            .iter()
            .filter(|e| !selected(e, &ids))
            .filter_map(|e| e["id"].as_str().map(str::to_owned))
            .collect();
        xbinding::drop_bindings_to(&mut items, &omitted);
        json!({"appState":{"viewBackgroundColor":color_hex(canvas_background(state))}})
    } else {
        drawing.data.clone()
    };
    scene["type"] = json!("excalidraw");
    scene["version"] = json!(2);
    if subset || ext != "excalidraw" {
        scene["files"] = clipboard_files(&items, &drawing.data["files"]);
    }
    scene["elements"] = Value::Array(items);
    let items = scene["elements"].as_array().unwrap();
    let files = &scene["files"];
    let background = if settings.background {
        color_hex(canvas_background(state))
    } else {
        "transparent".to_owned()
    };
    let data = match ext {
        "png" => {
            let image = xexport::png(items, files, &background, settings.scale as f32)?;
            if settings.embed {
                embedded::png(image, &scene)?
            } else {
                image
            }
        }
        "svg" => {
            let image = xexport::svg(items, files, &background);
            if settings.embed {
                embedded::svg(image, &scene)?
            } else {
                image
            }
            .into_bytes()
        }
        _ => serde_json::to_vec_pretty(&scene).map_err(|e| e.to_string())?,
    };
    let path = unique_export_path(root, document, ext);
    let parent = path.parent().ok_or("Missing destination folder.")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    tmp.write_all(&data).map_err(|e| e.to_string())?;
    tmp.persist_noclobber(&path)
        .map_err(|e| e.error.to_string())?;
    Ok(path)
}
