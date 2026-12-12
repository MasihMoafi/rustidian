//! Changes to a container and its label form one history entry.
use super::*;

pub(super) fn sticky(
    elements: &mut Vec<Value>,
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
    at: Pos2,
) {
    remember(state, snapshot(elements, drawing));
    let mut note = new_element(
        "stickynote",
        at - Vec2::splat(125.),
        Color32::from_gray(30),
        2.,
    );
    note["created"] = note["updated"].clone();
    note["width"] = json!(250);
    note["height"] = json!(250);
    note["baseHeight"] = json!(250);
    note["roundness"] = json!({"type":2});
    note["backgroundColor"] = json!("#ffdf6b");
    state.selected = vec![note["id"].as_str().unwrap().to_owned()];
    elements.push(note);
    interaction::edit_text(elements, state, elements.last(), at);
}

pub(super) fn fit(ctx: &egui::Context, e: &mut Value) {
    let previous = unrotated_bounds(e);
    let source = e["originalText"]
        .as_str()
        .or_else(|| e["text"].as_str())
        .unwrap_or_default()
        .to_owned();
    let fixed = e["autoResize"] == false && previous.width() > 0.;
    let text = if fixed {
        wrap_text_for_width(ctx, e, &source, previous.width())
    } else {
        source
    };
    e["text"] = json!(text);
    update_text_metrics(ctx, e);
    if fixed {
        e["width"] = json!(previous.width());
    }
    let alignment = match e["textAlign"].as_str() {
        Some("center") => 0.5,
        Some("right") => 1.,
        _ => 0.,
    };
    let dx = previous.width() - number(e, "width");
    let offset = egui::vec2(dx * (alignment - 0.5), 0.);
    let center = previous.center() + egui::emath::Rot2::from_angle(element_angle(e)) * offset;
    e["x"] = json!(center.x - number(e, "width") / 2.);
    e["y"] = json!(center.y - number(e, "height") / 2.);
}

#[derive(Clone, Copy)]
pub(super) enum Edit {
    Grow,
    Shrink,
    Wrap,
}

pub(super) fn edit(
    ctx: &egui::Context,
    elements: &mut [Value],
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
    action: Edit,
) -> bool {
    let ids = duplication_ids(elements, &state.selected);
    let before = snapshot(elements, drawing);
    let mut changed = false;
    for label in elements
        .iter_mut()
        .filter(|e| selected(e, &ids) && e["type"] == "text" && e["locked"] != true && visible(e))
    {
        let attached = label["containerId"].is_string();
        match action {
            Edit::Wrap if attached => continue,
            Edit::Wrap => {
                let fixed = label["autoResize"] == false;
                label["autoResize"] = json!(fixed);
                if !fixed {
                    label["width"] = json!(number(label, "width").ceil() + 1.);
                }
            }
            Edit::Grow | Edit::Shrink => {
                let size = number(label, "fontSize");
                let next = if matches!(action, Edit::Grow) {
                    size * 1.1
                } else {
                    size / 1.1
                }
                .round()
                .clamp(4., 1000.);
                label["fontSize"] = json!(next);
                if !label["baseFontSize"].is_null() {
                    label["baseFontSize"] = json!(next);
                }
            }
        }
        if !attached {
            fit(ctx, label);
        }
        changed = true;
    }
    if changed {
        sync_container_texts(ctx, elements, &before.elements);
        xbinding::refresh_bound_arrows(elements, &ids);
        state.style_selection.clear();
        remember(state, before);
    }
    changed
}

pub(super) fn bind(
    ctx: &egui::Context,
    elements: &mut Vec<Value>,
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
    text: usize,
    target: Option<usize>,
) {
    let before = snapshot(elements, drawing);
    let label = &elements[text];
    let id = label["id"].as_str().unwrap().to_owned();
    let container = if let Some(index) = target {
        elements[index]["id"].clone()
    } else {
        let rect = unrotated_bounds(label).expand(5.);
        let mut shape = new_element("rectangle", rect.min, Color32::from_gray(30), 2.);
        shape["width"] = json!(rect.width());
        shape["height"] = json!(rect.height());
        for key in ["angle", "groupIds", "frameId"] {
            shape[key] = label[key].clone();
        }
        let container = shape["id"].clone();
        elements.insert(text, shape);
        container
    };
    let label = &mut elements[text + usize::from(target.is_none())];
    label["containerId"] = container.clone();
    label["autoResize"] = json!(true);
    label["textAlign"] = json!("center");
    label["verticalAlign"] = json!("middle");
    let container = container.as_str().unwrap();
    add_bound_text(elements, container, &id);
    state.selected = vec![container.to_owned()];
    sync_container_texts(ctx, elements, &before.elements);
    remember(state, before);
}

pub(super) fn change_shape(
    ctx: &egui::Context,
    elements: &mut [Value],
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
    kind: &str,
) -> bool {
    let before = snapshot(elements, drawing);
    for e in elements.iter_mut().filter(|e| {
        selected(e, &state.selected)
            && xelements::shape(e)
            && e["type"] != "stickynote"
            && e["locked"] != true
    }) {
        e["type"] = json!(kind);
        if kind == "ellipse" {
            e["roundness"] = Value::Null;
        }
    }
    if before.elements == elements {
        return false;
    }
    xbinding::refresh_bound_arrows(elements, &state.selected);
    sync_container_texts(ctx, elements, &before.elements);
    state.style_selection.clear();
    remember(state, before);
    true
}
