//! Canvas-local search and commands never open a host search or move a tab.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Panel {
    Actions,
    Find,
    Properties,
}

#[derive(Default)]
pub(super) struct State {
    panel: Option<Panel>,
    query: String,
    focus: bool,
    index: usize,
    geometry: Option<(String, [String; 4])>,
}

impl State {
    pub fn close(&mut self) {
        *self = Self::default();
    }
    pub fn open(&mut self, panel: Panel) {
        let same = self.panel == Some(panel);
        self.close();
        if !same {
            self.panel = Some(panel);
            self.focus = true;
        }
    }
    pub fn active(&self) -> bool {
        self.panel.is_some()
    }
}

pub(super) fn menu(ui: &mut egui::Ui, state: &mut ExcalidrawViewState) {
    for (title, name, panel) in [
        ("Command palette", "actions", Panel::Actions),
        ("Find on canvas", "find", Panel::Find),
        ("Canvas & shape properties", "properties", Panel::Properties),
    ] {
        let button = ui.button(title);
        crate::ui_probe::record(ui.ctx(), format!("drawing-menu-{name}"), button.rect);
        if button.clicked() {
            state.menu_open = false;
            state.commands.open(panel);
        }
    }
}

pub(super) fn reveal(
    state: &mut ExcalidrawViewState,
    elements: &[Value],
    rect: Rect,
    index: usize,
) {
    let area = bounds(&elements[index]);
    let center = screen_pos(area.center(), rect, state);
    let margin = (rect.width() / 3.).min(280.);
    let safe = Rect::from_min_max(
        rect.min + egui::vec2(margin, 90.),
        rect.max - egui::vec2(margin, 60.),
    );
    if !safe.contains(center) {
        state.pan = rect.size() / 2. - area.center().to_vec2() * state.zoom;
    }
    state.point_edit = None;
    state.selected_points.clear();
    state.selected = group_member_selection(elements, index, None);
}

fn properties(
    ui: &mut egui::Ui,
    state: &mut ExcalidrawViewState,
    elements: &mut [Value],
    drawing: &Drawing,
) -> bool {
    let mut scene = Rect::NOTHING;
    let mut count = 0;
    for element in elements.iter().filter(|e| visible(e)) {
        scene = scene.union(bounds(element));
        count += 1;
    }
    ui.label(format!("{count} objects"));
    if count == 0 {
        return false;
    }
    ui.label(format!("{:.0} × {:.0} px", scene.width(), scene.height()));
    if let Some(text) = &state.last_text {
        ui.label(format!("Document size   {} bytes", text.len()));
    }
    let Some(e) = elements.iter().find(|e| selected(e, &state.selected)) else {
        return false;
    };
    if state.selected.len() != 1 {
        ui.label(format!("{} selected", state.selected.len()));
        return false;
    }
    ui.separator();
    ui.strong(e["type"].as_str().unwrap_or("Selection"));
    let area = unrotated_bounds(e);
    let identity = format!("{}:{area:?}", state.selected[0]);
    if state
        .commands
        .geometry
        .as_ref()
        .is_none_or(|(key, _)| key != &identity)
    {
        state.commands.geometry = Some((
            identity,
            [area.min.x, area.min.y, area.width(), area.height()].map(|v| format!("{v:.2}")),
        ));
    }
    let (_, fields) = state.commands.geometry.as_mut().unwrap();
    let mut apply = false;
    let editable =
        e["locked"] != true && !state.view_mode && (xelements::shape(e) || e["type"] == "image");
    egui::Grid::new("drawing-fields")
        .num_columns(2)
        .show(ui, |ui| {
            for (name, value) in ["X", "Y", "W", "H"].into_iter().zip(fields.iter_mut()) {
                ui.label(name);
                let field = ui.add_enabled(
                    editable,
                    egui::TextEdit::singleline(value).desired_width(120.),
                );
                crate::ui_probe::record(ui.ctx(), format!("drawing-property:{name}"), field.rect);
                apply |= field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.end_row();
            }
        });
    if !editable {
        return false;
    }
    let button = ui.button("Apply");
    crate::ui_probe::record(ui.ctx(), "drawing-property:apply", button.rect);
    let [x, y, w, h] = fields
        .each_ref()
        .map(|f| f.trim().parse::<f32>().unwrap_or(f32::NAN));
    if ![x, y, w, h]
        .iter()
        .all(|v| v.is_finite() && v.abs() <= 10_000_000.)
        || w <= 0.
        || h <= 0.
    {
        ui.colored_label(
            ui.visuals().error_fg_color,
            "Enter valid coordinates and positive dimensions.",
        );
        return false;
    }
    if !apply && !button.clicked() {
        return false;
    }
    let next = Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h));
    mutate_selection(ui.ctx(), elements, drawing, state, |items, ids| {
        if next == area {
            return false;
        }
        let Some(shape) = items.iter_mut().find(|e| selected(e, ids)) else {
            return false;
        };
        resize_element(shape, area, next);
        true
    })
}

#[derive(Clone, Copy)]
enum Action {
    Open(Panel),
    Pick(Tool),
    Diagram(diagrams::Kind),
    Export,
    Library,
    Minimap,
    Grid,
    Snap,
    Zen,
    LockTool,
    ZoomAll,
    Fit,
    Help,
    Grow,
    Shrink,
    Resize,
    Duplicate,
    Frame,
    AddLibrary,
    Polygon,
    Flip(bool),
    Align(xelements::Align),
    Distribute(xelements::Distribute),
}

// Use the same actions from the palette and the drawing shortcuts. A key
// can be released before the host delivers a frame, so read its modifiers
// from the event, just as we do for keyboard-created connectors.
fn layout_actions(
    state: &ExcalidrawViewState,
    elements: &[Value],
) -> impl Iterator<Item = (&'static str, Action, Option<Key>)> + use<> {
    use Action::{Align, Distribute};
    use xelements::{Align::*, Distribute::*};
    let count = state.selected.len();
    let allowed = count >= 2
        && !elements
            .iter()
            .any(|e| selected(e, &state.selected) && e["locked"] == true);
    [
        ("Align left", Align(Left), Some(Key::ArrowLeft)),
        ("Align right", Align(Right), Some(Key::ArrowRight)),
        ("Align top", Align(Top), Some(Key::ArrowUp)),
        ("Align bottom", Align(Bottom), Some(Key::ArrowDown)),
        ("Center horizontally", Align(Center), None),
        ("Center vertically", Align(Middle), None),
        (
            "Distribute horizontally",
            Distribute(Horizontally),
            Some(Key::H),
        ),
        (
            "Distribute vertically",
            Distribute(Vertically),
            Some(Key::V),
        ),
    ]
    .into_iter()
    .filter(move |(_, action, _)| allowed && (count >= 3 || matches!(action, Align(_))))
}

pub(super) fn layout_shortcut(
    ui: &egui::Ui,
    rect: Rect,
    state: &mut ExcalidrawViewState,
    elements: &mut Vec<Value>,
    drawing: &Drawing,
) -> bool {
    if state.commands.active()
        || state.point_edit.is_some()
        || state.selected.len() < 2
        || !ui.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        })
    {
        return false;
    }
    let selected = layout_actions(state, elements).find(|(_, action, key)| {
        let Some(key) = key else {
            return false;
        };
        let modifiers = match action {
            Action::Align(_) => egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            Action::Distribute(_) => egui::Modifiers::ALT,
            _ => return false,
        };
        ui.input_mut(|i| i.consume_key(modifiers, *key))
    });
    if let Some((_, action, _)) = selected {
        execute(ui, rect, state, elements, drawing, action)
    } else {
        false
    }
}

fn actions(state: &ExcalidrawViewState, elements: &[Value]) -> Vec<(&'static str, Action)> {
    use Action::*;
    let mut list = vec![
        ("Find on canvas", Open(Panel::Find)),
        ("Canvas & shape properties", Open(Panel::Properties)),
        ("Export drawing", Export),
        ("Zoom to fit all elements", ZoomAll),
        ("Minimap", Minimap),
        ("Toggle grid", Grid),
        ("Zen mode", Zen),
        ("Shortcuts and help", Help),
    ];
    if !state.view_mode {
        list.extend([
            ("Mermaid diagram", Diagram(diagrams::Kind::Mermaid)),
            ("Spreadsheet chart", Diagram(diagrams::Kind::Bar)),
            ("Library", Library),
            ("Selection", Pick(Tool::Select)),
            ("Hand", Pick(Tool::Hand)),
            ("Rectangle", Pick(Tool::Rect)),
            ("Diamond", Pick(Tool::Diamond)),
            ("Ellipse", Pick(Tool::Ellipse)),
            ("Arrow", Pick(Tool::Arrow)),
            ("Line", Pick(Tool::Line)),
            ("Draw", Pick(Tool::Freedraw)),
            ("Text", Pick(Tool::Text)),
            ("Sticky note", Pick(Tool::Sticky)),
            ("Lasso selection", Pick(Tool::Lasso)),
            ("Bucket fill", Pick(Tool::Bucket)),
            ("Draw to shape", Pick(Tool::Recognize)),
            ("Eraser", Pick(Tool::Eraser)),
            ("Frame tool", Pick(Tool::Frame)),
            ("Laser pointer", Pick(Tool::Laser)),
            ("Keep selected tool active", LockTool),
            ("Snap to objects", Snap),
        ]);
        if element_flip_action_available(state, elements) {
            list.extend(FLIPS.map(|flip| (flip.label, Flip(flip.horizontal))));
        }
        list.extend(layout_actions(state, elements).map(|(title, action, _)| (title, action)));
        if let Some(action) = ink::polygon_action(elements, &state.selected) {
            list.push((action, Polygon));
        }
        if !state.selected.is_empty() {
            list.extend([
                ("Zoom to selection", Fit),
                ("Increase font size", Grow),
                ("Decrease font size", Shrink),
                ("Toggle text auto-resizing", Resize),
                ("Duplicate", Duplicate),
                ("Wrap or unwrap selection in frame", Frame),
                ("Add to library", AddLibrary),
            ]);
        }
    }
    list
}

fn execute(
    ui: &egui::Ui,
    rect: Rect,
    state: &mut ExcalidrawViewState,
    elements: &mut Vec<Value>,
    drawing: &Drawing,
    action: Action,
) -> bool {
    use Action::*;
    state.commands.close();
    match action {
        Open(panel) => state.commands.open(panel),
        Pick(tool) => interaction::choose_tool(state, tool),
        Diagram(kind) => {
            state.diagram = Some(diagrams::Source::new(
                kind,
                String::new(),
                canvas_pos(rect.center(), rect, state),
            ))
        }
        Export => state.files.open_export(!state.selected.is_empty(), drawing),
        Library => library_panel::open(state),
        Minimap => state.minimap = !state.minimap,
        Grid => set_grid_mode(state, !state.grid),
        Snap => set_object_snap_mode(state, !state.snap_objects),
        Zen => state.zen_mode = !state.zen_mode,
        Help => state.help_open = true,
        LockTool => interaction::toggle_lock(state),
        Fit | ZoomAll => {
            let selected_items;
            let target = if matches!(action, Fit) {
                selected_items = elements
                    .iter()
                    .filter(|e| selected(e, &state.selected))
                    .cloned()
                    .collect::<Vec<_>>();
                &selected_items
            } else {
                &*elements
            };
            if let Some((zoom, pan)) = zoom_to_fit(target, rect.size()) {
                state.zoom = zoom;
                state.pan = pan;
            }
        }
        Grow | Shrink | Resize => {
            return labels::edit(
                ui.ctx(),
                elements,
                drawing,
                state,
                match action {
                    Grow => labels::Edit::Grow,
                    Shrink => labels::Edit::Shrink,
                    _ => labels::Edit::Wrap,
                },
            );
        }
        Flip(horizontal) => return flip_selection(ui.ctx(), elements, drawing, state, horizontal),
        Align(direction) => {
            return mutate_selection(ui.ctx(), elements, drawing, state, |items, ids| {
                xelements::align_elements(items, ids, direction)
            });
        }
        Distribute(axis) => {
            return mutate_selection(ui.ctx(), elements, drawing, state, |items, ids| {
                xelements::distribute_elements(items, ids, axis)
            });
        }
        Polygon => return ink::toggle_polygon(elements, drawing, state),
        Duplicate => return duplicate_selection(elements, drawing, state),
        Frame => return frame_actions::apply(elements, drawing, state),
        AddLibrary => library_panel::add(state, elements, &drawing.data["files"]),
    }
    false
}

pub(super) fn show(
    ui: &egui::Ui,
    rect: Rect,
    state: &mut ExcalidrawViewState,
    elements: &mut Vec<Value>,
    drawing: &Drawing,
) -> bool {
    let Some(panel) = state.commands.panel else {
        return false;
    };
    let mut changed = false;
    let mut close = false;
    let palette = panel == Panel::Actions;
    let anchor = if palette {
        egui::Align2::CENTER_TOP
    } else {
        egui::Align2::RIGHT_TOP
    };
    let pos = if palette {
        rect.center_top() + egui::vec2(0., 74.)
    } else {
        rect.right_top() + egui::vec2(-12., 66.)
    };
    let area = egui::Area::new(ui.scope_id().with("drawing-panel"))
        .order(egui::Order::Foreground)
        .pivot(anchor)
        .fixed_pos(pos)
        .show(ui.ctx(), |ui| {
            chrome::compact(ui);
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(if palette { 380. } else { 238. });
                ui.horizontal(|ui| {
                    ui.strong(match panel {
                        Panel::Find => "Find on canvas",
                        Panel::Actions => "Command palette",
                        Panel::Properties => "Properties",
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = ui.button("Close").clicked()
                    });
                });
                if panel == Panel::Properties {
                    changed = properties(ui, state, elements, drawing);
                    return;
                }
                let go = ui.input_mut(|i| {
                    if i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) {
                        1
                    } else if i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) {
                        -1
                    } else {
                        0
                    }
                });
                let enter = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
                let field = ui.add(
                    egui::TextEdit::singleline(&mut state.commands.query)
                        .desired_width(f32::INFINITY)
                        .hint_text(if palette {
                            "Search commands"
                        } else {
                            "Search drawing text"
                        }),
                );
                crate::ui_probe::record(ui.ctx(), "drawing-query", field.rect);
                if std::mem::take(&mut state.commands.focus) || enter {
                    field.request_focus();
                }
                let query = state.commands.query.trim().to_lowercase();
                if !palette && query.is_empty() {
                    return;
                }
                let mut rows = Vec::new();
                if palette {
                    for (title, action) in actions(state, elements) {
                        if title.to_lowercase().contains(&query) {
                            rows.push((title.to_owned(), Some(action), 0));
                        }
                    }
                } else {
                    for (index, e) in elements.iter().enumerate().filter(|(_, e)| visible(e)) {
                        if let Some(text) = e["originalText"]
                            .as_str()
                            .or_else(|| e["text"].as_str())
                            .or_else(|| e["name"].as_str())
                            && text.to_lowercase().contains(&query)
                        {
                            rows.push((text.chars().take(80).collect(), None, index));
                        }
                    }
                }
                let n = rows.len();
                if n == 0 {
                    ui.label("No matches");
                    return;
                }
                let mut step = go;
                if field.changed() {
                    state.commands.index = 0;
                }
                if !palette {
                    if enter {
                        step = if ui.input(|i| i.modifiers.shift) {
                            -1
                        } else {
                            1
                        };
                    }
                    ui.horizontal(|ui| {
                        if ui.button("Previous").clicked() {
                            step = -1;
                        }
                        if ui.button("Next").clicked() {
                            step = 1;
                        }
                        ui.label(format!("{} matches", n));
                    });
                }
                let current =
                    (state.commands.index as isize + step).rem_euclid(n as isize) as usize;
                state.commands.index = current;
                let mut picked = None;
                egui::ScrollArea::vertical()
                    .max_height((rect.height() - 220.).clamp(100., 390.))
                    .show(ui, |ui| {
                        for (i, (title, _, _)) in rows.iter().enumerate() {
                            let button = ui.selectable_label(i == current, title);
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("drawing-result:{i}"),
                                button.rect,
                            );
                            if button.clicked() {
                                picked = Some(i);
                            }
                            if current == i && (step != 0 || field.changed()) {
                                button.scroll_to_me(None);
                            }
                        }
                    });
                if picked.is_some() || enter || step != 0 || (!palette && field.changed()) {
                    let index = picked.unwrap_or(current);
                    state.commands.index = index;
                    let (_, action, target) = rows[index];
                    if let Some(action) = action {
                        if picked.is_some() || enter {
                            changed = execute(ui, rect, state, elements, drawing, action);
                        }
                    } else {
                        reveal(state, elements, rect, target);
                    }
                }
            });
        });
    crate::ui_probe::record(ui.ctx(), "drawing-panel", area.response.rect);
    if close {
        state.commands.close();
    }
    changed
}
