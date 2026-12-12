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
