//! Frame context actions, matching Excalidraw actionFrame's selection rules.
use super::*;

fn is_frame(element: &Value) -> bool {
    matches!(element["type"].as_str(), Some("frame" | "magicframe"))
}

pub(super) fn unwrap_target(elements: &[Value], ids: &[String]) -> Option<String> {
    let selection: Vec<_> = elements
        .iter()
        .filter(|element| {
            visible(element)
                && selected(element, ids)
                && !(element["type"] == "text" && element["containerId"].is_string())
        })
        .collect();
    let frames: Vec<_> = selection
        .iter()
        .filter(|element| is_frame(element))
        .collect();
    if frames.len() > 1 {
        return None;
    }
    let frame_id = frames
        .first()
        .and_then(|element| element["id"].as_str())
        .or_else(|| {
            selection
                .first()
                .and_then(|element| element["frameId"].as_str())
        })?;
    if !elements
        .iter()
        .any(|element| visible(element) && is_frame(element) && element["id"] == frame_id)
        || selection
            .iter()
            .any(|element| element["id"] != frame_id && element["frameId"] != frame_id)
    {
        return None;
    }
    if !frames.is_empty()
        || elements
            .iter()
            .filter(|element| {
                visible(element)
                    && element["frameId"] == frame_id
                    && !(element["type"] == "text" && element["containerId"].is_string())
            })
            .all(|element| selected(element, ids))
    {
        Some(frame_id.to_owned())
    } else {
        None
    }
}

pub(super) fn available(elements: &[Value], ids: &[String]) -> bool {
    !ids.is_empty()
        && (unwrap_target(elements, ids).is_some()
            || !elements
                .iter()
                .any(|element| selected(element, ids) && is_frame(element)))
}

pub(super) fn apply(
    elements: &mut Vec<Value>,
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
) -> bool {
    if !available(elements, &state.selected) {
        return false;
    }
    let before = snapshot(elements, drawing);
    if let Some(frame) = unwrap_target(elements, &state.selected) {
        elements.retain(|element| element["id"] != frame);
        state.selected.clear();
        for element in elements
            .iter_mut()
            .filter(|element| element["frameId"] == frame)
        {
            element["frameId"] = Value::Null;
            if bulk_selectable(element)
                && let Some(id) = element["id"].as_str()
            {
                state.selected.push(id.to_owned());
            }
        }
        xbinding::drop_bindings_to(elements, &[frame]);
    } else {
        let mut children = deletion_ids(elements, &state.selected);
        let Some(selection_bounds) = elements
            .iter()
            .filter(|element| selected(element, &children))
            .map(bounds)
            .reduce(Rect::union)
        else {
            return false;
        };
        let padded = selection_bounds.expand(16.0);
        // Include enclosed overlapping objects, with complete groups only.
        for element in elements
            .iter()
            .filter(|element| visible(element) && !is_frame(element))
        {
            let Some(id) = element["id"].as_str() else {
                continue;
            };
            if children.iter().any(|child| child == id) {
                continue;
            }
            let group = ids_with_group_members(elements, &[id.to_owned()]);
            let members: Vec<_> = elements
                .iter()
                .filter(|element| selected(element, &group))
                .collect();
            if members
                .iter()
                .all(|element| !is_frame(element) && padded.contains_rect(bounds(element)))
                && members
                    .iter()
                    .any(|element| bounds(element).intersects(selection_bounds))
            {
                for id in group {
                    if !children.contains(&id) {
                        children.push(id);
                    }
                }
            }
        }
        children = deletion_ids(elements, &children);
        let image_frame = elements.iter().any(|element| {
            selected(element, &state.selected)
                && element["type"] == "image"
                && bounds(element).contains_rect(selection_bounds)
        });
        let area = if image_frame {
            selection_bounds
        } else {
            elements
                .iter()
                .filter(|element| selected(element, &children))
                .map(bounds)
                .reduce(Rect::union)
                .unwrap()
                .expand(16.0)
        };
        let mut frame = new_element("frame", area.min, Color32::from_rgb(30, 30, 30), 1.0);
        frame["width"] = json!(area.width());
        frame["height"] = json!(area.height());
        let id = frame["id"].as_str().unwrap().to_owned();
        let at = elements
            .iter()
            .position(|element| selected(element, &children))
            .unwrap();
        for element in elements
            .iter_mut()
            .filter(|element| selected(element, &children))
        {
            element["frameId"] = json!(id);
            if let Some(group) = &state.editing_group
                && selected(element, &state.selected)
                && let Some(groups) = element["groupIds"].as_array_mut()
                && let Some(index) = groups.iter().position(|id| id == group)
            {
                groups.truncate(index);
            }
        }
        elements.insert(at, frame);
        state.selected = vec![id];
    }
    state.editing_group = None;
    state.point_edit = None;
    state.selected_points.clear();
    state.frame_membership_explicit = true;
    remember(state, before);
    true
}

pub(super) fn title_at(elements: &[Value], at: Pos2, zoom: f32) -> Option<usize> {
    elements.iter().rposition(|e| {
        if !is_frame(e) || !visible(e) || e["locked"] == true {
            return false;
        }
        let offset = (at - point(e)) * zoom;
        let width = (e["name"].as_str().unwrap_or("Frame").chars().count() as f32 * 8.).max(46.);
        (0.0..=width).contains(&offset.x) && (-43.0..=-18.0).contains(&offset.y)
    })
}

pub(super) fn title_editor(
    ui: &egui::Ui,
    rect: Rect,
    elements: &mut [Value],
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
) -> bool {
    let Some((id, mut title, focus)) = state.frame_title.take() else {
        return false;
    };
    let Some(index) = elements
        .iter()
        .position(|e| e["id"] == id && visible(e) && is_frame(e) && e["locked"] != true)
    else {
        return false;
    };
    if state.view_mode || ui.input(|i| i.key_pressed(Key::Escape)) {
        return false;
    }
    let at = screen_pos(point(&elements[index]), rect, state) - egui::vec2(0., 43.);
    let field = egui::Area::new(ui.scope_id().with("drawing-frame-title"))
        .order(egui::Order::Foreground)
        .fixed_pos(at)
        .show(ui.ctx(), |ui| {
            let mut field = egui::TextEdit::singleline(&mut title)
                .desired_width(200.)
                .show(ui);
            if focus {
                field.response.request_focus();
                field
                    .state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(title.chars().count()),
                    )));
                field.state.store(ui.ctx(), field.response.id);
            }
            field.response
        })
        .inner;
    crate::ui_probe::record(ui.ctx(), "drawing-frame-title", field.rect);
    if focus || !(field.lost_focus() || ui.input(|i| i.key_pressed(Key::Enter))) {
        state.frame_title = Some((id, title, false));
        return false;
    }
    let value = if title.trim().is_empty() {
        Value::Null
    } else {
        json!(title)
    };
    if elements[index]["name"] == value {
        return false;
    }
    remember(state, snapshot(elements, drawing));
    elements[index]["name"] = value;
    true
}

pub(super) fn children(
    elements: &mut [Value],
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
    frame: &str,
    detach: bool,
) -> bool {
    let before = snapshot(elements, drawing);
    let mut ids = Vec::new();
    for e in elements
        .iter_mut()
        .filter(|e| visible(e) && e["frameId"] == frame && e["locked"] != true)
    {
        if detach {
            e["frameId"] = Value::Null;
        }
        if bulk_selectable(e)
            && let Some(id) = e["id"].as_str()
        {
            ids.push(id.to_owned());
        }
    }
    state.selected = ids;
    if !detach || before.elements == elements {
        return false;
    }
    state.frame_membership_explicit = true;
    remember(state, before);
    true
}
