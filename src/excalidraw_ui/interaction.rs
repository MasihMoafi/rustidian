//! Shared canvas interactions for pointer tools and keyboard shortcuts.
use super::*;

pub(super) fn choose_tool(state: &mut ExcalidrawViewState, tool: Tool) {
    if state.tool != tool {
        state.linear_draft = None;
    }
    state.tool = tool;
    state.last_click = None;
    if tool != Tool::Select {
        state.selected.clear();
        state.point_edit = None;
        state.selected_point = None;
        state.editing_group = None;
        state.crop_edit = None;
    }
}

pub(super) fn toggle_lock(state: &mut ExcalidrawViewState) {
    state.tool_locked = !state.tool_locked;
    if !state.tool_locked {
        choose_tool(state, Tool::Select);
    }
}

pub(super) fn tool_key(state: &mut ExcalidrawViewState, tool: Tool) {
    if state.tool == Tool::Arrow && tool == Tool::Arrow {
        use xelements::ArrowType::*;
        let next = match state.arrow_type {
            Sharp => Curved,
            Curved => Elbow,
            Elbow => Sharp,
        };
        set_state_arrow_type(state, next);
    }
    choose_tool(state, tool);
}

fn has_label(element: &Value) -> bool {
    element["boundElements"]
        .as_array()
        .is_some_and(|links| links.iter().any(|link| link["type"] == "text"))
}

// A hollow shape lets clicks through to the drawing underneath. Once
// selected, its interior can be dragged. Labels also make a shape draggable.
pub(super) fn selectable_at(
    elements: &[Value],
    element: &Value,
    state: &ExcalidrawViewState,
    p: Pos2,
) -> bool {
    visible(element)
        && hit_in_frame(elements, element, p, state.zoom)
        && (!xelements::shape(element)
            || selected(element, &state.selected)
            || fill_color(element).is_some_and(|color| color.a() > 0)
            || has_label(element)
            || !xbinding::contains_with_margin(element, model_point(p), -10.0 / state.zoom))
}

pub(super) fn text_target<'a>(
    elements: &'a [Value],
    state: &ExcalidrawViewState,
    p: Pos2,
    free: bool,
) -> Option<&'a Value> {
    let mut nearest = None;
    let mut area = f32::INFINITY;
    for element in elements.iter().rev().filter(|e| visible(e)) {
        if element["type"] == "frame" || !hit_in_frame(elements, element, p, state.zoom) {
            continue;
        }
        if element["type"] == "text" {
            return Some(element);
        }
        let arrow = element["type"] == "arrow";
        if !free && (xelements::shape(element) || arrow) && !has_label(element) {
            let b = label_bounds(element);
            let size = if arrow { 0.0 } else { b.area() };
            if p.distance(b.center()) < 30.0 && size < area {
                nearest = Some(element);
                area = size;
            }
        }
        if arrow || element["type"] == "image" || fill_color(element).is_some_and(|c| c.a() > 0) {
            break;
        }
    }
    nearest
}

pub(super) fn edit_text(
    elements: &[Value],
    state: &mut ExcalidrawViewState,
    target: Option<&Value>,
    at: Pos2,
) {
    state.point_edit = None;
    state.selected_point = None;
    state.last_click = None;
    state.text.clear();
    state.text_id = None;
    state.text_container = None;
    if !state.tool_locked {
        state.tool = Tool::Select;
    }
    let Some(target) = target else {
        state.text_position = Some(at - egui::vec2(0.0, state.font_size * 0.625));
        return;
    };
    let label = if target["type"] == "text" {
        Some(target)
    } else {
        elements
            .iter()
            .find(|e| visible(e) && e["type"] == "text" && e["containerId"] == target["id"])
    };
    if let Some(label) = label {
        state.text = label["originalText"]
            .as_str()
            .or_else(|| label["text"].as_str())
            .unwrap_or_default()
            .to_owned();
        state.text_id = label["id"].as_str().map(str::to_owned);
        state.text_position = Some(point(label));
    } else {
        state.text_position = Some(label_bounds(target).center());
        state.text_container = target["id"].as_str().map(str::to_owned);
    }
}

pub(super) fn enter(elements: &[Value], state: &mut ExcalidrawViewState, command: bool) {
    if state.crop_edit.take().is_some() || state.point_edit.take().is_some() {
        state.selected_point = None;
        return;
    }
    let [id] = state.selected.as_slice() else {
        return;
    };
    let Some(target) = elements
        .iter()
        .find(|e| visible(e) && e["id"] == id.as_str() && e["locked"] != true)
    else {
        return;
    };
    if target["type"] == "line" || (command && target["type"] == "arrow") {
        if xelements::arrow_type(target) != xelements::ArrowType::Elbow {
            state.point_edit = Some(id.clone());
            state.selected_point = None;
        }
    } else if !command
        && (target["type"] == "text" || target["type"] == "arrow" || xelements::shape(target))
    {
        edit_text(elements, state, Some(target), point(target));
    }
}
