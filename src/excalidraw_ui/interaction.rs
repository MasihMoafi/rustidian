//! Shared canvas interactions for pointer tools and keyboard shortcuts.
use super::*;

pub(super) fn choose_tool(state: &mut ExcalidrawViewState, tool: Tool) {
    if state.tool != tool {
        state.linear_draft = None;
    }
    if tool == Tool::Bucket && state.fill == 0 && state.custom_fill.is_none() {
        state.fill = 2;
    }
    state.tool = tool;
    state.last_click = None;
    if tool != Tool::Select {
        state.selected.clear();
        state.point_edit = None;
        state.selected_points.clear();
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
    if !visible(element) || element["locked"] == true {
        return false;
    }
    if !xelements::shape(element) || state.tool == Tool::Eraser {
        return hit_in_frame(elements, element, p, state.zoom);
    }
    // A generous selection edge must not enlarge the eraser footprint.
    frame_clip(elements, element).is_none_or(|clip| clip.contains(p))
        && xbinding::contains_with_margin(element, model_point(p), 10.0 / state.zoom)
        && (selected(element, &state.selected)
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
    state.selected_points.clear();
    state.last_click = None;
    state.text.clear();
    state.text_click = None;
    state.text_id = None;
    state.text_container = None;
    if !state.tool_locked {
        state.tool = Tool::Select;
    }
    let Some(target) = target else {
        state.text_position = Some(
            at - egui::vec2(
                0.0,
                state.font_size * xfonts::line_height(state.font_family) as f32 * 0.5,
            ),
        );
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
        state.selected_points.clear();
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
            state.selected_points.clear();
        }
    } else if !command
        && (target["type"] == "text" || target["type"] == "arrow" || xelements::shape(target))
    {
        edit_text(elements, state, Some(target), point(target));
    }
}

fn editable_line<'a>(elements: &'a [Value], state: &ExcalidrawViewState) -> Option<&'a Value> {
    let id = state.point_edit.as_deref()?;
    elements.iter().find(|e| {
        selected(e, &state.selected)
            && e["id"] == id
            && e["locked"] != true
            && matches!(e["type"].as_str(), Some("line" | "arrow"))
            && xelements::arrow_type(e) != xelements::ArrowType::Elbow
    })
}

// Build a temporary line for Alt-hover. Document changes happen only on click.
pub(super) fn extend_line(
    elements: &[Value],
    state: &ExcalidrawViewState,
    at: Pos2,
    shift: bool,
) -> Option<Value> {
    let mut line = editable_line(elements, state)?.clone();
    let mut points = linear_absolute_points(&line);
    let last = transformed_point(&line, *points.last()?);
    let end = if shift {
        constraints::linear(last, at, None)
    } else {
        at
    };
    points.push(rotate_point(
        end,
        rotation_center(&line),
        -element_angle(&line),
    ));
    write_linear_points(&mut line, points);
    Some(line)
}

pub(super) fn duplicate_points(elements: &mut [Value], state: &mut ExcalidrawViewState) -> bool {
    let Some(line) = editable_line(elements, state) else {
        return false;
    };
    let points = linear_absolute_points(line);
    let mut next = Vec::new();
    let mut inserted = Vec::new();
    for (i, &point) in points.iter().enumerate() {
        next.push(point);
        if state.selected_points.contains(&i) {
            inserted.push(next.len());
            next.push(
                points
                    .get(i + 1)
                    .map_or(point + egui::vec2(30., 30.), |p| point.lerp(*p, 0.5)),
            );
        }
    }
    if inserted.is_empty() {
        return false;
    }
    let extends = inserted.last() == Some(&(next.len() - 1));
    let mut line = line.clone();
    write_linear_points(&mut line, next);
    replace_line(elements, state, line, inserted, extends);
    true
}

pub(super) fn replace_line(
    elements: &mut [Value],
    state: &mut ExcalidrawViewState,
    replacement: Value,
    indices: Vec<usize>,
    extends: bool,
) {
    let Some(line) = elements.iter_mut().find(|e| e["id"] == replacement["id"]) else {
        return;
    };
    *line = replacement;
    state.selected_points = indices;
    if extends
        && line["type"] == "arrow"
        && let Some(id) = &state.point_edit
    {
        if state.arrow_binding {
            xbinding::bind_arrow_endpoints(elements, id, 8.0 / state.zoom.max(0.1));
        } else {
            xbinding::detach_endpoint(elements, id, false);
        }
    }
}
