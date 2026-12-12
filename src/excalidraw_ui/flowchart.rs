//! Keyboard creation keeps all preview geometry out of the saved drawing.
use super::*;

pub(super) struct Preview {
    parent: String,
    direction: Vec2,
    pub elements: Vec<Value>,
}

const GAP: f32 = 100.0;
const PADDING: f32 = 6.0;

fn node(elements: &[Value], state: &ExcalidrawViewState) -> Option<usize> {
    let [id] = state.selected.as_slice() else {
        return None;
    };
    elements.iter().position(|e| {
        visible(e)
            && e["id"] == id.as_str()
            && xelements::shape(e)
            && e["locked"] != true
            && number(e, "width") > 0.
            && number(e, "height") > 0.
    })
}

// Slide the whole row perpendicular to the arrow to leave room for connected nodes.
fn row_offset(elements: &[Value], parent: &Value, row: Rect, horizontal: bool) -> f32 {
    let neighbours: std::collections::HashSet<_> = elements
        .iter()
        .filter(|e| visible(e) && e["type"] == "arrow")
        .filter_map(|e| {
            let from = &e["startBinding"]["elementId"];
            let to = &e["endBinding"]["elementId"];
            if from == &parent["id"] {
                to.as_str()
            } else if to == &parent["id"] {
                from.as_str()
            } else {
                None
            }
        })
        .collect();
    let mut blocked: Vec<_> = elements
        .iter()
        .filter(|e| visible(e) && e["id"].as_str().is_some_and(|id| neighbours.contains(id)))
        .filter_map(|e| {
            let b = bounds(e).expand(GAP);
            if horizontal {
                (b.right() > row.left() && b.left() < row.right())
                    .then_some((b.top() - row.bottom(), b.bottom() - row.top()))
            } else {
                (b.bottom() > row.top() && b.top() < row.bottom())
                    .then_some((b.left() - row.right(), b.right() - row.left()))
            }
        })
        .collect();
    blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut positive = 0.;
    let mut negative = 0.;
    for &(lo, hi) in &blocked {
        if lo < positive && positive < hi {
            positive = hi;
        }
    }
    for &(lo, hi) in blocked.iter().rev() {
        if lo < negative && negative < hi {
            negative = lo;
        }
    }
    if positive <= -negative {
        positive
    } else {
        negative
    }
}

fn binding(node: &Value, end: Pos2) -> Value {
    let ratio = (end - point(node)) / unrotated_bounds(node).size();
    json!({"elementId":node["id"], "mode":"orbit", "fixedPoint":[ratio.x,ratio.y], "gap":PADDING})
}

fn preview(
    elements: &[Value],
    parent: &Value,
    direction: Vec2,
    count: usize,
    tip: &str,
) -> Preview {
    let shape = unrotated_bounds(parent);
    let cross = egui::vec2(direction.y.abs(), direction.x.abs());
    let step = shape.size() + Vec2::splat(GAP);
    let span = cross * step * (count - 1) as f32;
    let mut row = Rect::from_center_size(shape.center() + direction * step, shape.size() + span);
    row = row.translate(cross * row_offset(elements, parent, row, direction.x != 0.));
    let style = xelements::copy_style(parent);
    let stroke = color(parent, Color32::BLACK);
    let width = number(parent, "strokeWidth").max(1.);
    let anchor = direction * (shape.size() * 0.5 + Vec2::splat(PADDING));
    let start = shape.center() + anchor;
    let mut pending = Vec::new();
    for i in 0..count {
        let origin = row.min + cross * step * i as f32;
        let mut child = new_element(parent["type"].as_str().unwrap(), origin, stroke, width);
        xelements::apply_style(&mut child, &style);
        child["width"] = parent["width"].clone();
        child["height"] = parent["height"].clone();
        let end = origin + shape.size() * 0.5 - anchor;
        let mut arrow = new_element("arrow", start, stroke, width);
        for key in ["strokeStyle", "opacity", "roughness"] {
            if let Some(value) = parent.get(key) {
                arrow[key] = value.clone();
            }
        }
        xelements::set_arrow_type(&mut arrow, xelements::ArrowType::Elbow);
        arrow["endArrowhead"] = if tip == "none" {
            Value::Null
        } else {
            json!(tip)
        };
        let mut points = vec![start];
        if (end - start).dot(cross).abs() > 0.001 {
            let leg = direction * ((GAP - 2. * PADDING) * 0.5);
            points.extend([start + leg, end - leg]);
        }
        points.push(end);
        write_linear_points(&mut arrow, points);
        arrow["startBinding"] = binding(parent, start);
        arrow["endBinding"] = binding(&child, end);
        child["boundElements"] = json!([{"id":arrow["id"],"type":"arrow"}]);
        pending.extend([child, arrow]);
    }
    Preview {
        parent: parent["id"].as_str().unwrap().to_owned(),
        direction,
        elements: pending,
    }
}

pub(super) fn keyboard(
    ui: &egui::Ui,
    elements: &mut Vec<Value>,
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
) -> bool {
    let Some(index) = node(elements, state) else {
        state.flow = None;
        return false;
    };
    let parent = &elements[index];
    if state
        .flow
        .as_ref()
        .is_some_and(|flow| parent["id"] != flow.parent)
    {
        state.flow = None;
    }
    let held = ui.input_mut(|input| {
        input.events.retain(|event| {
            let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            if *key == Key::Escape && state.flow.take().is_some() {
                return false;
            }
            if !modifiers.command || modifiers.shift || modifiers.alt {
                return true;
            }
            let direction = match key {
                Key::ArrowUp => -Vec2::Y,
                Key::ArrowDown => Vec2::Y,
                Key::ArrowRight => Vec2::X,
                Key::ArrowLeft => -Vec2::X,
                _ => return true,
            };
            let count = state
                .flow
                .as_ref()
                .filter(|flow| flow.direction == direction)
                .map_or(1, |flow| 1 + flow.elements.len() / 2);
            state.flow = Some(preview(
                elements,
                parent,
                direction,
                count,
                &state.end_arrowhead,
            ));
            false
        });
        input.modifiers.command
    });
    if held {
        return false;
    }
    let Some(flow) = state.flow.take() else {
        return false;
    };
    remember(state, snapshot(elements, drawing));
    let links = &mut elements[index]["boundElements"];
    if !links.is_array() {
        *links = json!([]);
    }
    links.as_array_mut().unwrap().extend(
        flow.elements
            .iter()
            .skip(1)
            .step_by(2)
            .map(|arrow| json!({"id":arrow["id"],"type":"arrow"})),
    );
    state.selected = vec![flow.elements[0]["id"].as_str().unwrap().to_owned()];
    state.last_click = None;
    elements.extend(flow.elements);
    true
}
