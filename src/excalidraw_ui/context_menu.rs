//! Canvas context actions share the editor's selection and history operations.
use super::*;

fn row_label<'a>(icons: bool, label: &'a str, artwork: Option<&'static str>) -> egui::Atoms<'a> {
    if !icons {
        return egui::Atoms::new(label);
    }
    let slot = egui::Atom::paint(Vec2::splat(space::ICON), move |ui, slot| {
        if let Some(artwork) = artwork {
            icons::paint(ui, artwork, slot.rect, slot.fallback_text_color);
        }
    });
    egui::Atoms::new((slot, label))
}

fn submenu(ui: &mut egui::Ui, icons: bool, label: &str, content: impl FnOnce(&mut egui::Ui)) {
    let mut menu = egui::menu::SubMenuButton::new(row_label(icons, label, None));
    menu.button = menu.button.gap(space::S);
    let (response, _) = menu.ui(ui, content);
    crate::ui_probe::record(ui.ctx(), format!("drawing-context:{label}"), response.rect);
}

fn menu_item(icons: bool, ui: &mut egui::Ui, label: &str, shortcut: &str, name: &str) -> bool {
    let artwork = match name {
        "copy" | "duplicate" => Some("duplicate"),
        "delete" => Some("delete"),
        "link" => Some("link"),
        "wrap-frame" => Some("frame"),
        "lock" => Some(if label == "Unlock" { "unlock" } else { "lock" }),
        "front" => Some("bring-to-front"),
        "forward" => Some("bring-forward"),
        "backward" => Some("send-backward"),
        "back" => Some("send-to-back"),
        _ => None,
    };
    let response = ui.add(
        egui::Button::new(row_label(icons, label, artwork))
            .shortcut_text(shortcut)
            .gap(space::S)
            .min_size(egui::vec2(240.0, space::ROW)),
    );
    crate::ui_probe::record(ui.ctx(), format!("drawing-context:{name}"), response.rect);
    if response.clicked() {
        ui.close();
        true
    } else {
        false
    }
}

pub(super) fn show(
    ui: &mut egui::Ui,
    elements: &mut Vec<Value>,
    drawing: &mut Drawing,
    state: &mut ExcalidrawViewState,
) -> bool {
    chrome::compact(ui);
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.spacing_mut().interact_size.y = space::ROW;
    ui.set_min_width(240.0);
    ui.spacing_mut().button_padding.x = space::S;
    let mut changed = false;
    let selection = state.context_selection && !state.selected.is_empty();
    let locked = selection && !xelements::should_lock(elements, &state.selected);
    let icons = selection
        && !state.view_mode
        && (icons::available(ui, &["duplicate", if locked { "unlock" } else { "lock" }])
            || (!locked
                && (icons::available(ui, &["delete"])
                    || (state.selected.len() == 1 && icons::available(ui, &["link"]))
                    || (frame_actions::available(elements, &state.selected)
                        && icons::available(ui, &["frame"])))));
    let item = |ui: &mut egui::Ui, label: &str, shortcut: &str, name: &str| {
        menu_item(icons, ui, label, shortcut, name)
    };
    if selection && !state.view_mode {
        let cut = !locked && item(ui, "Cut", "Ctrl+X", "cut");
        let copy = item(ui, "Copy", "Ctrl+C", "copy");
        if cut || copy {
            changed |= copy_selection(ui.ctx(), elements, drawing, state, cut);
        }
    }
    if !state.view_mode && item(ui, "Paste", "Ctrl+V", "paste") {
        state.paste_position = Some(state.context_position);
        ui.ctx()
            .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
    }
    if elements.iter().any(visible) {
        if selection
            && !locked
            && !state.view_mode
            && frame_actions::available(elements, &state.selected)
        {
            let label = if frame_actions::unwrap_target(elements, &state.selected).is_some() {
                "Remove frame"
            } else {
                "Wrap selection in frame"
            };
            if item(ui, label, "", "wrap-frame") {
                changed |= frame_actions::apply(elements, drawing, state);
            }
        }
        for (label, shortcut, name, format) in [
            (
                "Copy to clipboard as PNG",
                "Shift+Alt+C",
                "copy-png",
                clipboard_export::Format::Png,
            ),
            (
                "Copy to clipboard as SVG",
                "",
                "copy-svg",
                clipboard_export::Format::Svg,
            ),
            (
                "Copy to clipboard as text",
                "",
                "copy-text",
                clipboard_export::Format::Text,
            ),
        ] {
            if item(ui, label, shortcut, name) {
                clipboard_export::copy(
                    ui,
                    elements,
                    drawing,
                    state,
                    if selection { &state.selected } else { &[] },
                    format,
                );
            }
        }
    }
    if selection && !state.view_mode {
        if !locked {
            ui.separator();
            if item(ui, "Copy styles", "Ctrl+Alt+C", "copy-styles") {
                state.copied_style = elements
                    .iter()
                    .find(|e| selected(e, &state.selected))
                    .map(xelements::copy_style);
            }
            if ui
                .add_enabled_ui(state.copied_style.is_some(), |ui| {
                    item(ui, "Paste styles", "Ctrl+Alt+V", "paste-styles")
                })
                .inner
                && let Some(style) = state.copied_style.clone()
            {
                changed |= mutate_selection(ui.ctx(), elements, drawing, state, |elements, ids| {
                    let mut applied = false;
                    for element in elements.iter_mut().filter(|e| selected(e, ids)) {
                        applied |= xelements::apply_style(element, &style);
                    }
                    applied
                });
            }
            if let [id] = state.selected.as_slice()
                && let Some(frame) = elements.iter().find(|e| {
                    e["id"] == id.as_str()
                        && matches!(e["type"].as_str(), Some("frame" | "magicframe"))
                })
            {
                let frame_id = id.clone();
                if item(ui, "Rename frame", "", "rename-frame") {
                    state.frame_title = Some((
                        id.clone(),
                        frame["name"].as_str().unwrap_or("Frame").to_owned(),
                        true,
                    ));
                }
                if elements
                    .iter()
                    .any(|e| visible(e) && e["frameId"] == frame_id)
                {
                    if item(ui, "Select all in frame", "", "select-children") {
                        frame_actions::children(elements, drawing, state, &frame_id, false);
                    }
                    if item(ui, "Remove all from frame", "", "remove-children") {
                        changed |=
                            frame_actions::children(elements, drawing, state, &frame_id, true);
                    }
                }
            }
            let standalone = elements.iter().position(|e| {
                selected(e, &state.selected) && e["type"] == "text" && e["containerId"].is_null()
            });
            if let Some(text) = standalone {
                if state.selected.len() == 1 {
                    let toggle = if elements[text]["autoResize"] == false {
                        "Enable text auto-resizing"
                    } else {
                        "Disable text auto-resizing"
                    };
                    if item(ui, toggle, "Alt+W", "auto-resize") {
                        changed |=
                            labels::edit(ui.ctx(), elements, drawing, state, labels::Edit::Wrap);
                    }
                    if item(ui, "Wrap text in a container", "", "wrap-text") {
                        labels::bind(ui.ctx(), elements, drawing, state, text, None);
                        changed = true;
                    }
                } else if state.selected.len() == 2
                    && let Some(shape) = elements.iter().position(|e| {
                        selected(e, &state.selected)
                            && (xelements::shape(e) || e["type"] == "arrow")
                            && !elements
                                .iter()
                                .any(|label| visible(label) && label["containerId"] == e["id"])
                    })
                    && item(ui, "Bind text", "", "bind-text")
                {
                    labels::bind(ui.ctx(), elements, drawing, state, text, Some(shape));
                    changed = true;
                }
            } else if elements.iter().any(|e| {
                selected(e, &state.selected) && xelements::shape(e) && e["type"] != "stickynote"
            }) {
                submenu(ui, icons, "Change shape", |ui| {
                    for (title, kind) in [
                        ("Rectangle", "rectangle"),
                        ("Diamond", "diamond"),
                        ("Ellipse", "ellipse"),
                    ] {
                        if menu_item(false, ui, title, "", kind) {
                            changed |=
                                labels::change_shape(ui.ctx(), elements, drawing, state, kind);
                        }
                    }
                });
            }
            if state.selected.len() == 1
                && let Some(source) = elements
                    .iter()
                    .find(|e| selected(e, &state.selected))
                    .and_then(diagrams::Source::edit_image)
                && item(ui, "Edit Mermaid source…", "", "mermaid")
            {
                state.diagram = Some(source);
            }
            if let Some(action) = ink::polygon_action(elements, &state.selected)
                && item(ui, action, "", "polygon")
            {
                changed |= ink::toggle_polygon(elements, drawing, state);
            }
            if item(ui, "Add to library", "", "add-to-library") {
                library_panel::add(state, elements, &drawing.data["files"]);
            }
            let bound_labels: Vec<String> = elements
                .iter()
                .filter(|element| {
                    visible(element)
                        && element["type"] == "text"
                        && element["containerId"]
                            .as_str()
                            .is_some_and(|id| state.selected.iter().any(|selected| selected == id))
                })
                .filter_map(|element| element["id"].as_str().map(str::to_owned))
                .collect();
            if !bound_labels.is_empty() && item(ui, "Unbind text", "", "unbind-text") {
                let before = snapshot(elements, drawing);
                for label in elements
                    .iter_mut()
                    .filter(|element| selected(element, &bound_labels))
                {
                    label["containerId"] = Value::Null;
                    label["autoResize"] = json!(false);
                    label["baseFontSize"] = Value::Null;
                    label["labelPosition"] = Value::Null;
                }
                for id in &bound_labels {
                    remove_bound_text(elements, id);
                }
                state.selected.extend(bound_labels);
                remember(state, before);
                changed = true;
            }
            if state.selected.len() > 1 && item(ui, "Group selection", "Ctrl+G", "group") {
                changed |= group_selection(elements, drawing, state);
            }
            if elements.iter().any(|e| {
                selected(e, &state.selected)
                    && e["groupIds"]
                        .as_array()
                        .is_some_and(|groups| !groups.is_empty())
            }) && item(ui, "Ungroup selection", "Ctrl+Shift+G", "ungroup")
            {
                changed |= ungroup_selection(elements, drawing, state);
            }
            for flip in FLIPS {
                if item(ui, flip.label, flip.shortcut, flip.name) {
                    changed |= flip_selection(ui.ctx(), elements, drawing, state, flip.horizontal);
                }
            }
            submenu(ui, icons, "Arrange", |ui| {
                let artwork = icons::available(
                    ui,
                    &[
                        "bring-to-front",
                        "bring-forward",
                        "send-backward",
                        "send-to-back",
                    ],
                );
                for (label, shortcut, action) in [
                    ("Bring to front", "Ctrl+Shift+]", "front"),
                    ("Bring forward", "Ctrl+]", "forward"),
                    ("Send backward", "Ctrl+[", "backward"),
                    ("Send to back", "Ctrl+Shift+[", "back"),
                ] {
                    if menu_item(artwork, ui, label, shortcut, action) {
                        let before = snapshot(elements, drawing);
                        if reorder_selected(elements, &state.selected, action) {
                            remember(state, before);
                            changed = true;
                        }
                    }
                }
            });
            if state.selected.len() == 1
                && item(ui, "Add link", "Ctrl+K", "link")
                && let Some(element) = elements.iter().find(|e| selected(e, &state.selected))
            {
                state.link_edit = element["id"].as_str().map(str::to_owned);
                state.link_text = element["link"].as_str().unwrap_or_default().to_owned();
            }
            if let [id] = state.selected.as_slice()
                && item(ui, "Copy link to object", "", "copy-object-link")
            {
                ui.ctx().copy_text(format!("?element={id}"));
            }
            if item(ui, "Duplicate", "Ctrl+D", "duplicate") {
                changed |= duplicate_selection(elements, drawing, state);
            }
        }
        if item(
            ui,
            if locked { "Unlock" } else { "Lock" },
            "Ctrl+Shift+L",
            "lock",
        ) {
            changed |= mutate_selection(ui.ctx(), elements, drawing, state, |elements, ids| {
                xelements::set_locked(elements, ids, !locked)
            });
        }
        if !locked && item(ui, "Delete", "Delete", "delete") {
            let before = snapshot(elements, drawing);
            let ids = deletion_ids(elements, &state.selected);
            elements.retain(|element| !selected(element, &ids));
            xbinding::drop_bindings_to(elements, &ids);
            remember(state, before);
            state.selected.clear();
            state.point_edit = None;
            state.selected_points.clear();
            changed = true;
        }
    } else {
        ui.separator();
        if !state.view_mode && item(ui, "Select all", "Ctrl+A", "select-all") {
            state.selected = elements
                .iter()
                .filter(|e| bulk_selectable(e))
                .filter_map(|e| e["id"].as_str().map(str::to_owned))
                .collect();
        }
        if !state.view_mode
            && elements.iter().any(|e| visible(e) && e["locked"] == true)
            && item(ui, "Unlock all", "", "unlock-all")
        {
            remember(state, snapshot(elements, drawing));
            for e in elements
                .iter_mut()
                .filter(|e| visible(e) && e["locked"] == true)
            {
                e["locked"] = json!(false);
            }
            changed = true;
        }
        if item(ui, "Toggle grid", "Ctrl+'", "grid") {
            set_grid_mode(state, !state.grid);
        }
        if !state.view_mode && item(ui, "Snap to objects", "Alt+S", "snap") {
            set_object_snap_mode(state, !state.snap_objects);
        }
        if !state.view_mode {
            for (label, name, checked) in [
                ("Arrow binding", "binding", &mut state.arrow_binding),
                ("Snap to midpoints", "midpoints", &mut state.snap_midpoints),
            ] {
                if item(ui, label, if *checked { "✓" } else { "" }, name) {
                    *checked = !*checked;
                }
            }
        }
        if item(ui, "Zen mode", "Alt+Z", "zen") {
            state.zen_mode = !state.zen_mode;
        }
        if item(
            ui,
            "Minimap",
            if state.minimap { "✓" } else { "" },
            "minimap",
        ) {
            state.minimap = !state.minimap;
        }
        if item(ui, "Canvas & shape properties", "Alt+/", "properties") {
            state.commands.open(commands::Panel::Properties);
        }
        if item(ui, "View mode", "Alt+R", "view") {
            state.view_mode = !state.view_mode;
            state.point_edit = None;
            state.selected_points.clear();
        }
    }
    changed
}
