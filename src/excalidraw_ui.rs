//! An editable vector canvas for Excalidraw documents.
use crate::theme::{self, space};
use eframe::egui::{self, Color32, Key, Pos2, Rect, Sense, Stroke, Vec2};
use rustidian::{excalidraw::Drawing, vault::Document};
use serde_json::{Value, json};
use std::time::Instant;

#[derive(Clone, Copy, Default, PartialEq)]
enum Tool {
    #[default]
    Select,
    Hand,
    Rect,
    Diamond,
    Ellipse,
    Arrow,
    Line,
    Freedraw,
    Text,
    Eraser,
}

struct RotateDrag {
    center: Pos2,
    start_angle: f32,
}

struct Drag {
    start: Pos2,
    move_origin: Pos2,
    original: Vec<Value>,
    baseline: Vec<Value>,
    copied: bool,
    index: Option<usize>,
    points: Vec<Pos2>,
    pan: bool,
    resize: Option<usize>,
    rotate: Option<RotateDrag>,
    selection_bounds: Option<Rect>,
}

struct LinearDraft {
    arrow: bool,
    points: Vec<Pos2>,
    color: Color32,
}

#[derive(Clone)]
struct Snapshot {
    elements: Vec<Value>,
    files: Value,
}

pub struct ExcalidrawViewState {
    tool: Tool,
    tool_locked: bool,
    color: usize,
    fill: usize,
    width: f32,
    stroke_style: usize,
    curve: bool,
    pan: Vec2,
    zoom: f32,
    selected: Vec<String>,
    drag: Option<Drag>,
    linear_draft: Option<LinearDraft>,
    text: String,
    text_position: Option<Pos2>,
    text_id: Option<String>,
    text_container: Option<String>,
    last_click: Option<(String, Instant)>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_text: Option<String>,
    pub show_markdown: bool,
    view_initialized: bool,
}

impl Default for ExcalidrawViewState {
    fn default() -> Self {
        Self {
            tool: Tool::Select,
            tool_locked: false,
            color: 0,
            fill: 0,
            width: 2.0,
            stroke_style: 0,
            curve: true,
            pan: Vec2::ZERO,
            zoom: 1.0,
            selected: Vec::new(),
            drag: None,
            linear_draft: None,
            text: String::new(),
            text_position: None,
            text_id: None,
            text_container: None,
            last_click: None,
            undo: Vec::new(),
            redo: Vec::new(),
            last_text: None,
            show_markdown: false,
            view_initialized: false,
        }
    }
}

fn number(element: &Value, key: &str) -> f32 {
    element[key].as_f64().unwrap_or(0.0) as f32
}
fn point(element: &Value) -> Pos2 {
    egui::pos2(number(element, "x"), number(element, "y"))
}
fn visible(element: &Value) -> bool {
    !element["isDeleted"].as_bool().unwrap_or(false)
}
fn element_angle(element: &Value) -> f32 {
    number(element, "angle")
}

fn rotation_center(element: &Value) -> Pos2 {
    point(element)
        + egui::vec2(
            number(element, "width") / 2.0,
            number(element, "height") / 2.0,
        )
}

fn rotate_delta(delta: Vec2, angle: f32) -> Vec2 {
    if angle.abs() < f32::EPSILON {
        return delta;
    }
    let (sin, cos) = angle.sin_cos();
    egui::vec2(delta.x * cos - delta.y * sin, delta.x * sin + delta.y * cos)
}

fn rotate_point(p: Pos2, center: Pos2, angle: f32) -> Pos2 {
    center + rotate_delta(p - center, angle)
}

fn axis_locked(delta: Vec2, locked: bool) -> Vec2 {
    if !locked {
        return delta;
    }
    if delta.x.abs() >= delta.y.abs() {
        egui::vec2(delta.x, 0.0)
    } else {
        egui::vec2(0.0, delta.y)
    }
}

fn curved_points(points: &[Pos2]) -> Vec<Pos2> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut curved = Vec::with_capacity(points.len() * 8);
    curved.push(points[0]);
    for index in 0..points.len() - 1 {
        let p0 = if index == 0 {
            points[0]
        } else {
            points[index - 1]
        };
        let p1 = points[index];
        let p2 = points[index + 1];
        let p3 = if index + 2 < points.len() {
            points[index + 2]
        } else {
            p2
        };
        for step in 1..=8 {
            let t = step as f32 / 8.0;
            let t2 = t * t;
            let t3 = t2 * t;
            curved.push(egui::pos2(
                0.5 * ((2.0 * p1.x)
                    + (-p0.x + p2.x) * t
                    + (2.0 * p0.x - 5.0 * p1.x + 4.0 * p2.x - p3.x) * t2
                    + (-p0.x + 3.0 * p1.x - 3.0 * p2.x + p3.x) * t3),
                0.5 * ((2.0 * p1.y)
                    + (-p0.y + p2.y) * t
                    + (2.0 * p0.y - 5.0 * p1.y + 4.0 * p2.y - p3.y) * t2
                    + (-p0.y + 3.0 * p1.y - 3.0 * p2.y + p3.y) * t3),
            ));
        }
    }
    curved
}

fn linear_render_points(points: &[Pos2], element: &Value) -> Vec<Pos2> {
    if matches!(element["type"].as_str(), Some("line" | "arrow")) && !element["roundness"].is_null()
    {
        curved_points(points)
    } else {
        points.to_vec()
    }
}

fn set_linear_curve(element: &mut Value, curved: bool) {
    element["roundness"] = if curved {
        json!({"type": 2})
    } else {
        Value::Null
    };
}

fn transformed_point(element: &Value, p: Pos2) -> Pos2 {
    rotate_point(p, rotation_center(element), element_angle(element))
}

fn unrotated_bounds(element: &Value) -> Rect {
    let p = point(element);
    if let Some(points) = element["points"].as_array().filter(|p| !p.is_empty()) {
        let mut r = Rect::NOTHING;
        for value in points {
            if let (Some(x), Some(y)) = (value[0].as_f64(), value[1].as_f64()) {
                r.extend_with(p + egui::vec2(x as f32, y as f32));
            }
        }
        if r.is_finite() {
            return r;
        }
    }
    Rect::from_two_pos(
        p,
        p + egui::vec2(number(element, "width"), number(element, "height")),
    )
}

fn bounds(element: &Value) -> Rect {
    let r = unrotated_bounds(element);
    let angle = element_angle(element);
    if angle.abs() < f32::EPSILON {
        return r;
    }
    let center = rotation_center(element);
    let mut rotated = Rect::NOTHING;
    for p in [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ] {
        rotated.extend_with(rotate_point(p, center, angle));
    }
    rotated
}

fn selected(element: &Value, ids: &[String]) -> bool {
    visible(element)
        && element["id"]
            .as_str()
            .is_some_and(|id| ids.iter().any(|s| s == id))
}

fn selection_bounds(elements: &[Value], ids: &[String]) -> Option<Rect> {
    elements
        .iter()
        .filter(|e| selected(e, ids))
        .map(bounds)
        .reduce(|a, b| a.union(b))
}

fn marquee_select(elements: &[Value], area: Rect) -> Vec<String> {
    elements
        .iter()
        .filter(|e| visible(e) && area.intersects(bounds(e)))
        .filter_map(|e| e["id"].as_str().map(str::to_owned))
        .collect()
}

fn hit(element: &Value, p: Pos2, zoom: f32) -> bool {
    if element["locked"].as_bool().unwrap_or(false) {
        return false;
    }
    if matches!(
        element["type"].as_str(),
        Some("line" | "arrow" | "freedraw")
    ) {
        let origin = point(element);
        let points: Vec<Pos2> = element["points"]
            .as_array()
            .map(|points| {
                points
                    .iter()
                    .filter_map(|v| {
                        Some(transformed_point(
                            element,
                            origin + egui::vec2(v[0].as_f64()? as f32, v[1].as_f64()? as f32),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_else(|| {
                vec![
                    transformed_point(element, origin),
                    transformed_point(
                        element,
                        origin + egui::vec2(number(element, "width"), number(element, "height")),
                    ),
                ]
            });
        let points = linear_render_points(&points, element);
        return points.windows(2).any(|pair| {
            let d = pair[1] - pair[0];
            let t = if d.length_sq() > 0.0 {
                ((p - pair[0]).dot(d) / d.length_sq()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            p.distance(pair[0] + d * t) <= 8.0 / zoom
        });
    }
    let local = rotate_point(p, rotation_center(element), -element_angle(element));
    unrotated_bounds(element).expand(4.0 / zoom).contains(local)
}

fn resize_element(element: &mut Value, from: Rect, to: Rect) {
    let scale = egui::vec2(
        if from.width().abs() > 0.001 {
            to.width() / from.width()
        } else {
            1.0
        },
        if from.height().abs() > 0.001 {
            to.height() / from.height()
        } else {
            1.0
        },
    );
    let p = point(element);
    let next = to.min + (p - from.min) * scale;
    element["x"] = json!(next.x);
    element["y"] = json!(next.y);
    element["width"] = json!(number(element, "width") * scale.x);
    element["height"] = json!(number(element, "height") * scale.y);
    if let Some(points) = element["points"].as_array_mut() {
        for p in points {
            if let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64()) {
                *p = json!([x as f32 * scale.x, y as f32 * scale.y]);
            }
        }
    }
}

fn zoom_to_fit_region(
    elements: &[Value],
    size: Vec2,
    top_margin: f32,
    bottom_margin: f32,
) -> Option<(f32, Vec2)> {
    let bounds = elements
        .iter()
        .filter(|e| visible(e))
        .map(bounds)
        .reduce(|a, b| a.union(b))?;
    let available = (size - egui::vec2(80.0, top_margin + bottom_margin)).max(egui::vec2(1.0, 1.0));
    let zoom = (available.x / bounds.width().max(1.0))
        .min(available.y / bounds.height().max(1.0))
        .clamp(0.1, 10.0);
    let region_center = egui::vec2(size.x / 2.0, top_margin + available.y / 2.0);
    Some((zoom, region_center - bounds.center().to_vec2() * zoom))
}

fn zoom_to_fit(elements: &[Value], size: Vec2) -> Option<(f32, Vec2)> {
    zoom_to_fit_region(elements, size, 40.0, 40.0)
}

fn opening_view(elements: &[Value], size: Vec2) -> (f32, Vec2) {
    let Some((fit_zoom, fit_pan)) = zoom_to_fit_region(elements, size, 110.0, 70.0) else {
        return (1.0, size / 2.0);
    };
    if fit_zoom <= 1.0 {
        return (fit_zoom, fit_pan);
    }
    let bounds = elements
        .iter()
        .filter(|e| visible(e))
        .map(bounds)
        .reduce(|a, b| a.union(b));
    let available = (size.y - 180.0).max(1.0);
    let region_center = egui::vec2(size.x / 2.0, 110.0 + available / 2.0);
    bounds.map_or((1.0, size / 2.0), |bounds| {
        (1.0, region_center - bounds.center().to_vec2())
    })
}

fn handles(r: Rect) -> [Pos2; 8] {
    [
        r.left_top(),
        egui::pos2(r.center().x, r.top()),
        r.right_top(),
        egui::pos2(r.right(), r.center().y),
        r.right_bottom(),
        egui::pos2(r.center().x, r.bottom()),
        r.left_bottom(),
        egui::pos2(r.left(), r.center().y),
    ]
}

fn rotation_handle(r: Rect, zoom: f32) -> Pos2 {
    egui::pos2(r.center().x, r.top() - 24.0 / zoom)
}

fn pointer_angle(center: Pos2, p: Pos2) -> f32 {
    let delta = p - center;
    delta.y.atan2(delta.x)
}

fn normalized_angle(mut angle: f32) -> f32 {
    while angle > std::f32::consts::PI {
        angle -= std::f32::consts::TAU;
    }
    while angle < -std::f32::consts::PI {
        angle += std::f32::consts::TAU;
    }
    angle
}
fn hex_color(raw: &str) -> Option<Color32> {
    let raw = raw.trim().trim_start_matches('#');
    let n = u32::from_str_radix(raw, 16).ok()?;
    match raw.len() {
        6 => Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)),
        8 => Some(Color32::from_rgba_unmultiplied(
            (n >> 24) as u8,
            (n >> 16) as u8,
            (n >> 8) as u8,
            n as u8,
        )),
        _ => None,
    }
}
fn color(element: &Value, fallback: Color32) -> Color32 {
    let Some(raw) = element["strokeColor"].as_str() else {
        return fallback;
    };
    let neutral = matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "#000" | "#000000" | "#1e1e1e" | "#212529" | "#fff" | "#ffffff"
    );
    if neutral {
        fallback
    } else {
        hex_color(raw).unwrap_or(fallback)
    }
}
fn fill_color(element: &Value) -> Option<Color32> {
    element["backgroundColor"]
        .as_str()
        .filter(|value| !value.trim().eq_ignore_ascii_case("transparent"))
        .and_then(hex_color)
}

fn color_hex(color: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

fn stroke_style_name(index: usize) -> &'static str {
    ["solid", "dashed", "dotted"][index.clamp(0, 2)]
}

fn style_new_element(
    element: &mut Value,
    width: f32,
    stroke_style: usize,
    stroke: Color32,
    fill: Option<Color32>,
) {
    element["strokeColor"] = json!(color_hex(stroke));
    element["strokeWidth"] = json!(width);
    element["strokeStyle"] = json!(stroke_style_name(stroke_style));
    if matches!(
        element["type"].as_str(),
        Some("rectangle" | "diamond" | "ellipse")
    ) {
        element["backgroundColor"] =
            json!(fill.map(color_hex).unwrap_or_else(|| "transparent".into()));
    }
}

fn ids_with_group_members(elements: &[Value], ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = ids.to_vec();
    loop {
        let mut groups: Vec<String> = Vec::new();
        for element in elements.iter().filter(|e| selected(e, &out)) {
            if let Some(values) = element["groupIds"].as_array() {
                for id in values.iter().filter_map(Value::as_str) {
                    if !groups.iter().any(|group| group.as_str() == id) {
                        groups.push(id.to_owned());
                    }
                }
            }
        }
        let before = out.len();
        for element in elements.iter().filter(|e| visible(e)) {
            let shares = element["groupIds"].as_array().is_some_and(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .any(|id| groups.iter().any(|group| group.as_str() == id))
            });
            if shares
                && let Some(id) = element["id"].as_str()
                && !out.iter().any(|existing| existing == id)
            {
                out.push(id.to_owned());
            }
        }
        if out.len() == before {
            return out;
        }
    }
}

fn group_member_selection(elements: &[Value], index: usize) -> Vec<String> {
    elements[index]["id"]
        .as_str()
        .map(|id| ids_with_group_members(elements, &[id.to_owned()]))
        .unwrap_or_default()
}

fn clipboard_files(elements: &[Value], files: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for element in elements {
        if let Some(id) = element["fileId"].as_str()
            && let Some(file) = files.get(id)
        {
            out.insert(id.to_owned(), file.clone());
        }
    }
    Value::Object(out)
}

fn clipboard_payload(elements: &[Value], files: &Value, ids: &[String]) -> Option<String> {
    let selected: Vec<Value> = elements
        .iter()
        .filter(|e| selected(e, ids))
        .cloned()
        .collect();
    if selected.is_empty() {
        return None;
    }
    let embedded_files = clipboard_files(&selected, files);
    Some(
        json!({
            "type": "excalidraw/clipboard",
            "elements": selected,
            "files": embedded_files,
        })
        .to_string(),
    )
}

fn parse_clipboard(text: &str) -> Option<(Vec<Value>, Value)> {
    let value: Value = serde_json::from_str(text.trim()).ok()?;
    let elements = value["elements"].as_array()?;
    let elements: Vec<Value> = elements.iter().filter(|e| visible(e)).cloned().collect();
    if elements.is_empty() {
        return None;
    }
    Some((elements, value["files"].clone()))
}

fn update_text_metrics(element: &mut Value) {
    let font_size = element["fontSize"].as_f64().unwrap_or(20.0) as f32;
    let line_height = element["lineHeight"].as_f64().unwrap_or(1.25) as f32;
    let text = element["text"].as_str().unwrap_or("");
    let lines: Vec<&str> = text.lines().collect();
    let width = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0) as f32
        * font_size
        * 0.62;
    let height = lines.len().max(1) as f32 * font_size * line_height;
    element["width"] = json!(width.max(4.0));
    element["height"] = json!(height.max(font_size * line_height));
}

fn wrap_text_for_width(text: &str, font_size: f32, width: f32) -> String {
    let max_chars = (width / (font_size * 0.62)).floor().max(4.0) as usize;
    let mut lines = Vec::new();
    for source_line in text.split('\n') {
        if source_line.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in source_line.split_whitespace() {
            let next_len =
                current.chars().count() + usize::from(!current.is_empty()) + word.chars().count();
            if !current.is_empty() && next_len > max_chars {
                lines.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
        lines.push(current);
    }
    lines.join("\n")
}

fn sync_container_texts(elements: &mut [Value]) -> bool {
    let containers: Vec<(String, String, Rect, f32)> = elements
        .iter()
        .filter(|element| visible(element))
        .filter(|element| {
            matches!(
                element["type"].as_str(),
                Some("rectangle" | "diamond" | "ellipse" | "arrow")
            )
        })
        .filter_map(|element| {
            Some((
                element["id"].as_str()?.to_owned(),
                element["type"].as_str()?.to_owned(),
                unrotated_bounds(element),
                element_angle(element),
            ))
        })
        .collect();
    let mut changed = false;
    for element in elements.iter_mut() {
        if element["type"].as_str() != Some("text") {
            continue;
        }
        let Some(container_id) = element["containerId"].as_str() else {
            continue;
        };
        let Some((_, container_type, container_bounds, container_angle)) = containers
            .iter()
            .find(|(id, _, _, _)| id == container_id)
            .cloned()
        else {
            continue;
        };
        let font_size = element["fontSize"].as_f64().unwrap_or(20.0) as f32;
        let factor = match container_type.as_str() {
            "diamond" => 0.56,
            "ellipse" => 0.72,
            _ => 0.84,
        };
        let wrap_width = (container_bounds.width() * factor).max(24.0);
        let original = element["originalText"]
            .as_str()
            .unwrap_or_else(|| element["text"].as_str().unwrap_or(""))
            .to_owned();
        let wrapped = wrap_text_for_width(&original, font_size, wrap_width);
        if element["text"].as_str() != Some(wrapped.as_str()) {
            element["text"] = json!(wrapped);
            changed = true;
        }
        let before_width = number(element, "width");
        let before_height = number(element, "height");
        update_text_metrics(element);
        if (number(element, "width") - before_width).abs() > 0.01
            || (number(element, "height") - before_height).abs() > 0.01
        {
            changed = true;
        }
        let center = container_bounds.center();
        let x = center.x - number(element, "width") / 2.0;
        let y = center.y - number(element, "height") / 2.0;
        if (number(element, "x") - x).abs() > 0.01 {
            element["x"] = json!(x);
            changed = true;
        }
        if (number(element, "y") - y).abs() > 0.01 {
            element["y"] = json!(y);
            changed = true;
        }
        if (element_angle(element) - container_angle).abs() > 0.001 {
            element["angle"] = json!(container_angle);
            changed = true;
        }
        if element["textAlign"].as_str() != Some("center") {
            element["textAlign"] = json!("center");
            changed = true;
        }
        if element["verticalAlign"].as_str() != Some("middle") {
            element["verticalAlign"] = json!("middle");
            changed = true;
        }
    }
    changed
}

fn add_bound_text(elements: &mut [Value], container_id: &str, text_id: &str) {
    let Some(container) = elements
        .iter_mut()
        .find(|element| element["id"].as_str() == Some(container_id))
    else {
        return;
    };
    if !container["boundElements"].is_array() {
        container["boundElements"] = json!([]);
    }
    if let Some(bound) = container["boundElements"].as_array_mut()
        && !bound
            .iter()
            .any(|item| item["id"].as_str() == Some(text_id) && item["type"] == "text")
    {
        bound.push(json!({"id": text_id, "type": "text"}));
    }
}

fn remove_bound_text(elements: &mut [Value], text_id: &str) {
    for element in elements.iter_mut() {
        if let Some(bound) = element["boundElements"].as_array_mut() {
            bound.retain(|item| item["id"].as_str() != Some(text_id));
        }
    }
}

fn deletion_ids(elements: &[Value], ids: &[String]) -> Vec<String> {
    let mut removal = ids.to_vec();
    for element in elements {
        if element["type"].as_str() == Some("text")
            && element["containerId"]
                .as_str()
                .is_some_and(|container| ids.iter().any(|id| id == container))
            && let Some(id) = element["id"].as_str()
            && !removal.iter().any(|existing| existing == id)
        {
            removal.push(id.to_owned());
        }
    }
    removal
}

fn duplication_ids(elements: &[Value], ids: &[String]) -> Vec<String> {
    let mut copied = deletion_ids(elements, ids);
    for element in elements {
        if element["type"].as_str() == Some("text")
            && element["id"]
                .as_str()
                .is_some_and(|id| ids.iter().any(|selected| selected == id))
            && let Some(container) = element["containerId"].as_str()
            && !copied.iter().any(|existing| existing == container)
        {
            copied.push(container.to_owned());
        }
    }
    copied
}

fn duplicate_dragged_selection(
    elements: &mut Vec<Value>,
    drag: &mut Drag,
    selected_ids: &mut Vec<String>,
    at: Pos2,
    shift_locked: bool,
) {
    let copy_ids = duplication_ids(elements, selected_ids);
    let mut copies: Vec<Value> = drag
        .baseline
        .iter()
        .filter(|element| selected(element, &copy_ids))
        .cloned()
        .collect();
    if copies.is_empty() {
        return;
    }
    *selected_ids = remap_copied_elements(&mut copies);
    let movement = axis_locked(at - drag.move_origin, shift_locked);
    for element in &mut copies {
        element["x"] = json!(number(element, "x") + movement.x);
        element["y"] = json!(number(element, "y") + movement.y);
    }
    let mut baseline = drag.baseline.clone();
    baseline.extend(copies);
    *elements = baseline.clone();
    drag.baseline = baseline;
    drag.move_origin = at;
    drag.copied = true;
}

fn linear_absolute_points(element: &Value) -> Vec<Pos2> {
    let origin = point(element);
    element["points"]
        .as_array()
        .map(|points| {
            points
                .iter()
                .filter_map(|p| {
                    Some(origin + egui::vec2(p[0].as_f64()? as f32, p[1].as_f64()? as f32))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn write_linear_points(element: &mut Value, mut points: Vec<Pos2>) {
    if points.is_empty() {
        return;
    }
    let first = points[0];
    let mut bounds = Rect::NOTHING;
    for point in &points {
        bounds.extend_with(*point);
    }
    element["x"] = json!(first.x);
    element["y"] = json!(first.y);
    element["width"] = json!(bounds.width());
    element["height"] = json!(bounds.height());
    for point in &mut points {
        *point -= first.to_vec2();
    }
    element["points"] = json!(
        points
            .iter()
            .map(|point| vec![point.x, point.y])
            .collect::<Vec<_>>()
    );
}

fn finish_linear_draft(
    elements: &mut Vec<Value>,
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
    stroke_width: f32,
) -> bool {
    let Some(draft) = state.linear_draft.take() else {
        return false;
    };
    if draft.points.len() < 2 {
        return false;
    }
    let before = elements.clone();
    let kind = if draft.arrow { "arrow" } else { "line" };
    let start = draft.points[0];
    let mut element = new_element(kind, start, draft.color, stroke_width);
    set_linear_curve(&mut element, state.curve);
    write_linear_points(&mut element, draft.points);
    let id = element["id"].as_str().unwrap_or_default().to_owned();
    elements.push(element);
    if draft.arrow {
        bind_arrow_endpoints(elements, &id, state.zoom);
    }
    state.selected = vec![id];
    remember(state, snapshot(&before, drawing));
    if !state.tool_locked {
        state.tool = Tool::Select;
    }
    true
}

fn bindable_at(elements: &[Value], p: Pos2, exclude: &str, zoom: f32) -> Option<String> {
    elements.iter().rev().find_map(|element| {
        let id = element["id"].as_str()?;
        (id != exclude
            && visible(element)
            && matches!(
                element["type"].as_str(),
                Some("rectangle" | "diamond" | "ellipse" | "text" | "image" | "frame")
            )
            && (element["type"].as_str() != Some("text") || element["containerId"].is_null())
            && hit(element, p, zoom))
        .then(|| id.to_owned())
    })
}

fn bind_arrow_endpoints(elements: &mut [Value], arrow_id: &str, zoom: f32) -> bool {
    let Some(arrow) = elements
        .iter()
        .find(|element| element["id"].as_str() == Some(arrow_id))
    else {
        return false;
    };
    let points = linear_absolute_points(arrow);
    let (Some(start), Some(end)) = (points.first(), points.last()) else {
        return false;
    };
    let start_target = bindable_at(elements, *start, arrow_id, zoom);
    let end_target = bindable_at(elements, *end, arrow_id, zoom);
    let mut changed = false;
    if let Some(arrow) = elements
        .iter_mut()
        .find(|element| element["id"].as_str() == Some(arrow_id))
    {
        let start_binding = start_target
            .as_ref()
            .map(|element_id| json!({"elementId": element_id, "focus": 0, "gap": 4}))
            .unwrap_or(Value::Null);
        let end_binding = end_target
            .as_ref()
            .map(|element_id| json!({"elementId": element_id, "focus": 0, "gap": 4}))
            .unwrap_or(Value::Null);
        if arrow["startBinding"] != start_binding {
            arrow["startBinding"] = start_binding;
            changed = true;
        }
        if arrow["endBinding"] != end_binding {
            arrow["endBinding"] = end_binding;
            changed = true;
        }
    }
    for target in start_target.into_iter().chain(end_target) {
        if let Some(container) = elements
            .iter_mut()
            .find(|element| element["id"].as_str() == Some(target.as_str()))
        {
            if !container["boundElements"].is_array() {
                container["boundElements"] = json!([]);
            }
            if let Some(bound) = container["boundElements"].as_array_mut()
                && !bound
                    .iter()
                    .any(|item| item["id"].as_str() == Some(arrow_id) && item["type"] == "arrow")
            {
                bound.push(json!({"id": arrow_id, "type": "arrow"}));
                changed = true;
            }
        }
    }
    changed
}

fn translate_bound_arrows(
    elements: &mut [Value],
    moved_ids: &[String],
    delta: Vec2,
    skip_ids: &[String],
) -> bool {
    if delta.length_sq() <= f32::EPSILON {
        return false;
    }
    let mut changed = false;
    for element in elements.iter_mut() {
        if element["type"].as_str() != Some("arrow")
            || element["id"]
                .as_str()
                .is_some_and(|id| skip_ids.iter().any(|skip| skip == id))
        {
            continue;
        }
        let start_bound = element["startBinding"]["elementId"]
            .as_str()
            .is_some_and(|id| moved_ids.iter().any(|moved| moved == id));
        let end_bound = element["endBinding"]["elementId"]
            .as_str()
            .is_some_and(|id| moved_ids.iter().any(|moved| moved == id));
        if !start_bound && !end_bound {
            continue;
        }
        let mut points = linear_absolute_points(element);
        if points.len() < 2 {
            continue;
        }
        if start_bound && end_bound {
            for point in &mut points {
                *point += delta;
            }
        } else if start_bound {
            points[0] += delta;
        } else {
            let last = points.len() - 1;
            points[last] += delta;
        }
        write_linear_points(element, points);
        changed = true;
    }
    changed
}

fn drop_bindings_to(elements: &mut [Value], removed_ids: &[String]) {
    for element in elements.iter_mut() {
        if element["type"].as_str() != Some("arrow") {
            continue;
        }
        if element["startBinding"]["elementId"]
            .as_str()
            .is_some_and(|id| removed_ids.iter().any(|removed| removed == id))
        {
            element["startBinding"] = Value::Null;
        }
        if element["endBinding"]["elementId"]
            .as_str()
            .is_some_and(|id| removed_ids.iter().any(|removed| removed == id))
        {
            element["endBinding"] = Value::Null;
        }
    }
}

fn remap_copied_elements(copies: &mut [Value]) -> Vec<String> {
    let mut ids = std::collections::HashMap::new();
    let mut groups = std::collections::HashMap::new();
    for element in copies.iter_mut() {
        if let Some(old) = element["id"].as_str() {
            ids.entry(old.to_owned())
                .or_insert_with(|| format!("{:016x}", fastrand::u64(..)));
        }
        if let Some(values) = element["groupIds"].as_array() {
            for old in values.iter().filter_map(Value::as_str) {
                groups
                    .entry(old.to_owned())
                    .or_insert_with(|| format!("group-{:016x}", fastrand::u64(..)));
            }
        }
    }
    let mut selected_ids = Vec::new();
    for element in copies.iter_mut() {
        if let Some(old) = element["id"].as_str().map(str::to_owned)
            && let Some(id) = ids.get(&old).cloned()
        {
            element["id"] = json!(id.clone());
            selected_ids.push(id);
        }
        if let Some(values) = element["groupIds"].as_array().cloned() {
            let values: Vec<String> = values
                .iter()
                .filter_map(Value::as_str)
                .filter_map(|old| groups.get(old).cloned())
                .collect();
            element["groupIds"] = json!(values);
        }
        if let Some(old) = element["containerId"].as_str().map(str::to_owned) {
            element["containerId"] = ids.get(&old).map(|id| json!(id)).unwrap_or(Value::Null);
        }
        if let Some(bound) = element["boundElements"].as_array().cloned() {
            let bound: Vec<Value> = bound
                .into_iter()
                .filter_map(|mut item| {
                    let old = item["id"].as_str()?;
                    item["id"] = json!(ids.get(old)?);
                    Some(item)
                })
                .collect();
            element["boundElements"] = json!(bound);
        }
        for key in ["startBinding", "endBinding"] {
            if element[key].is_object() {
                let mut binding = element[key].clone();
                if let Some(id) = binding["elementId"].as_str().and_then(|old| ids.get(old)) {
                    binding["elementId"] = json!(id);
                    element[key] = binding;
                } else {
                    element[key] = Value::Null;
                }
            }
        }
        element["seed"] = json!(fastrand::u32(..));
        element["versionNonce"] = json!(fastrand::u32(..));
    }
    selected_ids
}

fn reorder_selected(elements: &mut Vec<Value>, ids: &[String], action: &str) -> bool {
    if ids.is_empty() || elements.len() < 2 {
        return false;
    }
    let before = elements.clone();
    match action {
        "front" | "back" => {
            let mut selected_elements = Vec::new();
            let mut rest = Vec::new();
            for element in elements.drain(..) {
                if selected(&element, ids) {
                    selected_elements.push(element);
                } else {
                    rest.push(element);
                }
            }
            if action == "front" {
                elements.extend(rest.into_iter().chain(selected_elements));
            } else {
                elements.extend(selected_elements.into_iter().chain(rest));
            }
        }
        "forward" => {
            for index in (0..elements.len().saturating_sub(1)).rev() {
                if selected(&elements[index], ids) && !selected(&elements[index + 1], ids) {
                    elements.swap(index, index + 1);
                }
            }
        }
        "backward" => {
            for index in 1..elements.len() {
                if selected(&elements[index], ids) && !selected(&elements[index - 1], ids) {
                    elements.swap(index, index - 1);
                }
            }
        }
        _ => {}
    }
    *elements != before
}

fn insert_clipboard_elements(
    elements: &mut Vec<Value>,
    drawing: &mut Drawing,
    state: &mut ExcalidrawViewState,
    mut copies: Vec<Value>,
    files: Value,
    center: Pos2,
) -> bool {
    if copies.is_empty() {
        return false;
    }
    let before = snapshot(elements, drawing);
    let source = copies.iter().map(bounds).reduce(|a, b| a.union(b));
    let offset = source.map(|r| center - r.center()).unwrap_or(Vec2::ZERO);
    let selected_ids = remap_copied_elements(&mut copies);
    for element in &mut copies {
        element["x"] = json!(number(element, "x") + offset.x);
        element["y"] = json!(number(element, "y") + offset.y);
    }
    if let Some(files) = files.as_object() {
        if !drawing.data["files"].is_object() {
            drawing.data["files"] = json!({});
        }
        if let Some(target) = drawing.data["files"].as_object_mut() {
            for (id, file) in files {
                target.insert(id.clone(), file.clone());
            }
        }
    }
    elements.extend(copies);
    state.selected = selected_ids;
    remember(state, before);
    true
}

fn insert_pasted_text(
    elements: &mut Vec<Value>,
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
    text: &str,
    center: Pos2,
    stroke: Color32,
) -> bool {
    let text = text.trim_end_matches(['\r', '\n']);
    if text.is_empty() {
        return false;
    }
    let before = snapshot(elements, drawing);
    let mut element = new_element("text", center, stroke, state.width);
    element["text"] = json!(text);
    element["originalText"] = json!(text);
    element["fontSize"] = json!(20);
    element["fontFamily"] = json!(1);
    update_text_metrics(&mut element);
    element["x"] = json!(center.x - number(&element, "width") / 2.0);
    element["y"] = json!(center.y - number(&element, "height") / 2.0);
    let id = element["id"].as_str().unwrap_or_default().to_owned();
    elements.push(element);
    state.selected = vec![id];
    remember(state, before);
    true
}
fn canvas_pos(p: Pos2, rect: Rect, state: &ExcalidrawViewState) -> Pos2 {
    Pos2::ZERO + (p - rect.min - state.pan) / state.zoom
}
fn screen_pos(p: Pos2, rect: Rect, state: &ExcalidrawViewState) -> Pos2 {
    rect.min + state.pan + p.to_vec2() * state.zoom
}
fn save(document: &mut Document, drawing: &mut Drawing, elements: &[Value]) -> bool {
    drawing.data["elements"] = Value::Array(elements.to_vec());
    match drawing.serialize() {
        Ok(text) if text != document.text => {
            document.text = text;
            true
        }
        _ => false,
    }
}
fn snapshot(elements: &[Value], drawing: &Drawing) -> Snapshot {
    Snapshot {
        elements: elements.to_vec(),
        files: drawing.data["files"].clone(),
    }
}
fn remember(state: &mut ExcalidrawViewState, before: Snapshot) {
    state.undo.push(before);
    state.redo.clear();
}
fn finish_text(
    elements: &mut Vec<Value>,
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
    color: Color32,
) -> bool {
    let Some(p) = state.text_position.take() else {
        state.text_id = None;
        state.text_container = None;
        return false;
    };
    let text_id = state.text_id.take();
    let text_container = state.text_container.take();
    let existing = text_id
        .as_deref()
        .and_then(|id| elements.iter().position(|e| e["id"].as_str() == Some(id)));
    if state.text.is_empty() {
        if let Some(index) = existing {
            let before = snapshot(elements, drawing);
            let id = elements[index]["id"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            elements.remove(index);
            remove_bound_text(elements, &id);
            state.selected.clear();
            remember(state, before);
            state.text.clear();
            return true;
        }
        state.text.clear();
        return false;
    }
    let before = snapshot(elements, drawing);
    let mut e = existing
        .map(|index| elements[index].clone())
        .unwrap_or_else(|| new_element("text", p, color, state.width));
    e["text"] = json!(state.text);
    e["originalText"] = json!(state.text);
    if existing.is_none() {
        e["fontSize"] = json!(20);
        e["fontFamily"] = json!(1);
        if let Some(container_id) = text_container {
            e["containerId"] = json!(container_id);
        }
    }
    update_text_metrics(&mut e);
    let id = e["id"].as_str().unwrap_or_default().to_owned();
    if let Some(index) = existing {
        elements[index] = e;
    } else {
        let container_id = e["containerId"].as_str().map(str::to_owned);
        elements.push(e);
        if let Some(container_id) = container_id {
            add_bound_text(elements, &container_id, &id);
        }
    }
    sync_container_texts(elements);
    state.selected = vec![id];
    remember(state, before);
    state.text.clear();
    if !state.tool_locked {
        state.tool = Tool::Select;
    }
    true
}
fn insert_pasted_image(
    elements: &mut Vec<Value>,
    drawing: &mut Drawing,
    state: &mut ExcalidrawViewState,
    image: &egui::ColorImage,
    center: Pos2,
) -> Result<(), String> {
    use base64::Engine;
    use image::ImageEncoder;

    let before = snapshot(elements, drawing);
    let rgba: Vec<u8> = image
        .pixels
        .iter()
        .flat_map(|pixel| pixel.to_srgba_unmultiplied())
        .collect();
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new_with_quality(
        &mut png,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Adaptive,
    )
    .write_image(
        &rgba,
        image.size[0].try_into().map_err(|_| "Image is too wide.")?,
        image.size[1].try_into().map_err(|_| "Image is too tall.")?,
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|error| format!("Cannot encode pasted image: {error}"))?;
    let now = chrono::Utc::now().timestamp_millis();
    let file_id = format!("pasted-{:016x}", fastrand::u64(..));
    if !drawing.data["files"].is_object() {
        drawing.data["files"] = json!({});
    }
    let data_url = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    );
    drawing.data["files"]
        .as_object_mut()
        .ok_or("Drawing files are not an object")?
        .insert(
            file_id.clone(),
            json!({
                "id": file_id.clone(),
                "mimeType": "image/png",
                "dataURL": data_url,
                "created": now,
                "lastRetrieved": now,
            }),
        );
    let mut e = new_element("image", center, Color32::WHITE, state.width);
    let width = image.size[0] as f32;
    let height = image.size[1] as f32;
    let scale = (320.0 / width.max(1.0))
        .min(240.0 / height.max(1.0))
        .min(1.0);
    let width = width * scale;
    let height = height * scale;
    e["x"] = json!(center.x - width / 2.0);
    e["y"] = json!(center.y - height / 2.0);
    e["width"] = json!(width);
    e["height"] = json!(height);
    e["fileId"] = json!(file_id);
    e["status"] = json!("saved");
    e["scale"] = json!([1, 1]);
    let id = e["id"].as_str().unwrap_or_default().to_owned();
    elements.push(e);
    state.selected = vec![id];
    remember(state, before);
    Ok(())
}
fn new_element(kind: &str, p: Pos2, color: Color32, width: f32) -> Value {
    let mut element = json!({"id": format!("{:016x}", fastrand::u64(..)), "type": kind, "x": p.x, "y": p.y,
        "width": 0, "height": 0, "angle": 0, "strokeColor": format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b()),
        "backgroundColor": "transparent", "fillStyle": "solid", "strokeWidth": width, "strokeStyle": "solid",
        "roughness": 1, "opacity": 100, "seed": fastrand::u32(..), "version": 1, "versionNonce": fastrand::u32(..),
        "isDeleted": false, "groupIds": [], "frameId": null, "boundElements": null, "updated": chrono::Utc::now().timestamp_millis(), "link": null, "locked": false });
    match kind {
        "text" => {
            element["fontSize"] = json!(20);
            element["fontFamily"] = json!(1);
            element["text"] = json!("");
            element["textAlign"] = json!("left");
            element["verticalAlign"] = json!("top");
            element["containerId"] = Value::Null;
            element["originalText"] = json!("");
            element["autoResize"] = json!(true);
            element["lineHeight"] = json!(1.25);
        }
        "image" => {
            element["fileId"] = Value::Null;
            element["status"] = json!("pending");
            element["scale"] = json!([1, 1]);
            element["crop"] = Value::Null;
        }
        "line" | "arrow" => {
            element["points"] = json!([]);
            element["lastCommittedPoint"] = Value::Null;
            element["startBinding"] = Value::Null;
            element["endBinding"] = Value::Null;
            element["startArrowhead"] = Value::Null;
            element["endArrowhead"] = Value::Null;
            if kind == "arrow" {
                element["endArrowhead"] = json!("arrow");
                element["elbowed"] = json!(false);
            }
        }
        "freedraw" => {
            element["points"] = json!([]);
            element["pressures"] = json!([]);
            element["simulatePressure"] = json!(true);
            element["lastCommittedPoint"] = Value::Null;
        }
        "rectangle" | "diamond" => {
            element["roundness"] = json!({"type": 3});
        }
        "frame" | "magicframe" => {
            element["name"] = Value::Null;
        }
        _ => {}
    }
    element
}

fn opacity_factor(element: &Value) -> f32 {
    (element["opacity"].as_f64().unwrap_or(100.0) as f32 / 100.0).clamp(0.0, 1.0)
}

fn faded(color: Color32, element: &Value) -> Color32 {
    color.gamma_multiply(opacity_factor(element))
}

fn element_stroke(element: &Value, zoom: f32, fallback: Color32) -> Stroke {
    Stroke::new(
        number(element, "strokeWidth").max(1.0) * zoom,
        faded(color(element, fallback), element),
    )
}

fn screen_element_point(element: &Value, p: Pos2, rect: Rect, state: &ExcalidrawViewState) -> Pos2 {
    screen_pos(transformed_point(element, p), rect, state)
}

fn dash_polyline(painter: &egui::Painter, points: &[Pos2], stroke: Stroke, dash: f32, gap: f32) {
    for pair in points.windows(2) {
        let delta = pair[1] - pair[0];
        let length = delta.length();
        if length <= f32::EPSILON {
            continue;
        }
        let direction = delta / length;
        let mut at = 0.0;
        while at < length {
            let end = (at + dash).min(length);
            painter.line_segment(
                [pair[0] + direction * at, pair[0] + direction * end],
                stroke,
            );
            at = end + gap;
        }
    }
}

fn element_seed(element: &Value) -> u64 {
    element["seed"]
        .as_u64()
        .or_else(|| element["seed"].as_i64().map(|seed| seed as u64))
        .unwrap_or(0x5eed_u64)
}

fn pass_seed(seed: u64, pass: u64) -> u64 {
    seed ^ pass.wrapping_mul(0xa076_1d64_78bd_642f)
}

fn noise_unit(seed: u64, index: u64) -> f32 {
    let mut x = seed ^ index.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^= x >> 31;
    ((x as f64 / u64::MAX as f64) as f32) * 2.0 - 1.0
}

fn rough_amplitude(zoom: f32) -> f32 {
    (1.05 * zoom).clamp(0.45, 2.1)
}

fn smooth_noise(seed: u64, sample: usize, salt: u64) -> f32 {
    let at = sample as f32;
    let first = noise_unit(seed, salt) * std::f32::consts::TAU;
    let second = noise_unit(seed, salt + 101) * std::f32::consts::TAU;
    0.68 * (at * 0.61 + first).sin() + 0.32 * (at * 0.23 + second).sin()
}

fn smooth_noise_vec(seed: u64, sample: usize) -> Vec2 {
    egui::vec2(
        smooth_noise(seed, sample, 3),
        smooth_noise(seed, sample, 17),
    )
}

fn rough_open_path(points: &[Pos2], seed: u64, pass: u64, zoom: f32) -> Vec<Pos2> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let seed = pass_seed(seed, pass);
    let amplitude = rough_amplitude(zoom);
    let mut out = Vec::new();
    let mut sample = 0;
    for (segment, pair) in points.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        let pieces = (((b - a).length() / 18.0).ceil() as usize).clamp(1, 6);
        for step in 0..=pieces {
            if segment > 0 && step == 0 {
                continue;
            }
            let t = step as f32 / pieces as f32;
            let mut p = a + (b - a) * t;
            let first = segment == 0 && step == 0;
            let last = segment == points.len() - 2 && step == pieces;
            if !first && !last {
                p += smooth_noise_vec(seed, sample) * amplitude;
            }
            out.push(p);
            sample += 1;
        }
    }
    out
}

fn rough_closed_path(points: &[Pos2], seed: u64, pass: u64, zoom: f32) -> Vec<Pos2> {
    if points.len() < 3 {
        return rough_open_path(points, seed, pass, zoom);
    }
    let seed = pass_seed(seed, pass);
    let amplitude = rough_amplitude(zoom);
    let mut out = Vec::new();
    let mut sample = 0;
    for segment in 0..points.len() {
        let a = points[segment];
        let b = points[(segment + 1) % points.len()];
        let pieces = (((b - a).length() / 18.0).ceil() as usize).clamp(1, 6);
        for step in 0..pieces {
            let t = step as f32 / pieces as f32;
            let p = a + (b - a) * t + smooth_noise_vec(seed, sample) * amplitude;
            out.push(p);
            sample += 1;
        }
    }
    if let Some(first) = out.first().copied() {
        out.push(first);
    }
    out
}

fn second_pass(stroke: Stroke) -> Stroke {
    Stroke::new(
        (stroke.width * 0.72).max(1.0),
        stroke.color.gamma_multiply(0.55),
    )
}

fn paint_styled_path(painter: &egui::Painter, points: Vec<Pos2>, stroke: Stroke, element: &Value) {
    if points.len() < 2 {
        return;
    }
    match element["strokeStyle"].as_str().unwrap_or("solid") {
        "dashed" => {
            let unit = stroke.width.max(1.0);
            dash_polyline(painter, &points, stroke, unit * 5.0, unit * 3.0);
        }
        "dotted" => {
            let unit = stroke.width.max(1.0);
            dash_polyline(painter, &points, stroke, unit * 0.8, unit * 3.0);
        }
        _ => {
            painter.line(points, stroke);
        }
    }
}

fn paint_polyline(
    painter: &egui::Painter,
    points: Vec<Pos2>,
    stroke: Stroke,
    element: &Value,
    zoom: f32,
) {
    if points.len() < 2 {
        return;
    }
    let solid = element["strokeStyle"].as_str().unwrap_or("solid") == "solid";
    let hand_drawn = element["type"].as_str() != Some("freedraw");
    if solid && hand_drawn {
        let seed = element_seed(element);
        painter.line(rough_open_path(&points, seed, 0, zoom), stroke);
        painter.line(rough_open_path(&points, seed, 1, zoom), second_pass(stroke));
    } else if hand_drawn {
        paint_styled_path(
            painter,
            rough_open_path(&points, element_seed(element), 0, zoom),
            stroke,
            element,
        );
    } else {
        paint_styled_path(painter, points, stroke, element);
    }
}

fn paint_rough_outline(
    painter: &egui::Painter,
    points: &[Pos2],
    stroke: Stroke,
    element: &Value,
    zoom: f32,
) {
    if points.len() < 3 {
        return;
    }
    let seed = element_seed(element);
    if element["strokeStyle"].as_str().unwrap_or("solid") == "solid" {
        painter.line(rough_closed_path(points, seed, 0, zoom), stroke);
        painter.line(
            rough_closed_path(points, seed, 1, zoom),
            second_pass(stroke),
        );
    } else {
        paint_styled_path(
            painter,
            rough_closed_path(points, seed, 0, zoom),
            stroke,
            element,
        );
    }
}

fn paint_arrowhead(
    painter: &egui::Painter,
    tip: Pos2,
    before: Pos2,
    kind: Option<&str>,
    stroke: Stroke,
) {
    let Some(kind) = kind else { return };
    if matches!(kind, "none" | "null") {
        return;
    }
    let direction = tip - before;
    if direction.length_sq() <= f32::EPSILON {
        return;
    }
    let direction = direction.normalized();
    let side = egui::vec2(-direction.y, direction.x);
    let size = (10.0 + stroke.width * 2.0).max(12.0);
    let left = tip - direction * size + side * size * 0.48;
    let right = tip - direction * size - side * size * 0.48;
    match kind {
        "triangle" => {
            painter.add(egui::Shape::convex_polygon(
                vec![tip, left, right],
                stroke.color,
                Stroke::NONE,
            ));
        }
        "circle" => {
            painter.circle_filled(tip - direction * size * 0.5, size * 0.32, stroke.color);
        }
        "diamond" => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    tip,
                    tip - direction * size * 0.55 + side * size * 0.34,
                    tip - direction * size * 1.1,
                    tip - direction * size * 0.55 - side * size * 0.34,
                ],
                stroke.color,
                Stroke::NONE,
            ));
        }
        "line" => {
            painter.line_segment([tip + side * size * 0.42, tip - side * size * 0.42], stroke);
        }
        _ => {
            painter.line(vec![left, tip, right], stroke);
        }
    }
}

fn text_font(element: &Value, zoom: f32) -> egui::FontId {
    let size = element["fontSize"].as_f64().unwrap_or(20.0) as f32 * zoom;
    let family = element["fontFamily"].as_i64();
    let family_name = element["fontFamily"]
        .as_str()
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let monospace = family == Some(3)
        || family_name.contains("cascadia")
        || family_name.contains("mono")
        || family_name.contains("code");
    let plain = family == Some(2)
        || family_name.contains("nunito")
        || family_name.contains("helvetica")
        || family_name.contains("normal");
    if monospace {
        egui::FontId::monospace(size)
    } else if plain {
        egui::FontId::proportional(size)
    } else {
        egui::FontId::new(size, egui::FontFamily::Name("excalidraw-hand".into()))
    }
}

fn rounded_rectangle_points(origin: Pos2, size: Vec2, radius: f32) -> Vec<Pos2> {
    let min_x = origin.x.min(origin.x + size.x);
    let min_y = origin.y.min(origin.y + size.y);
    let max_x = origin.x.max(origin.x + size.x);
    let max_y = origin.y.max(origin.y + size.y);
    let width = max_x - min_x;
    let height = max_y - min_y;
    if radius <= 0.0 || width <= 0.0 || height <= 0.0 {
        return vec![
            egui::pos2(min_x, min_y),
            egui::pos2(max_x, min_y),
            egui::pos2(max_x, max_y),
            egui::pos2(min_x, max_y),
        ];
    }
    let radius = radius.min(width / 2.0).min(height / 2.0);
    let corners = [
        (egui::pos2(max_x - radius, min_y + radius), -90.0),
        (egui::pos2(max_x - radius, max_y - radius), 0.0),
        (egui::pos2(min_x + radius, max_y - radius), 90.0),
        (egui::pos2(min_x + radius, min_y + radius), 180.0),
    ];
    let mut points = Vec::new();
    for (center, start_degrees) in corners {
        for step in 0..=5 {
            let angle = (start_degrees + step as f32 * 90.0 / 5.0).to_radians();
            points.push(center + egui::vec2(angle.cos() * radius, angle.sin() * radius));
        }
    }
    points
}

fn paint_hatch_fill(painter: &egui::Painter, r: Rect, color: Color32, cross: bool) {
    let clipped = painter.with_clip_rect(r);
    let stroke = Stroke::new(1.0, color);
    let spacing = 9.0;
    let height = r.height().max(1.0);
    let mut x = r.left() - height;
    while x < r.right() {
        clipped.line_segment(
            [egui::pos2(x, r.bottom()), egui::pos2(x + height, r.top())],
            stroke,
        );
        if cross {
            clipped.line_segment(
                [egui::pos2(x, r.top()), egui::pos2(x + height, r.bottom())],
                stroke,
            );
        }
        x += spacing;
    }
}

fn paint_frame(painter: &egui::Painter, points: &[Pos2], name: &str, stroke: Stroke) {
    if points.len() < 4 {
        return;
    }
    painter.add(egui::Shape::convex_polygon(
        points[..4].to_vec(),
        Color32::from_rgba_unmultiplied(128, 128, 128, 18),
        stroke,
    ));
    painter.text(
        points[0] + egui::vec2(0.0, -22.0),
        egui::Align2::LEFT_BOTTOM,
        name,
        egui::FontId::proportional(13.0),
        stroke.color,
    );
}

fn paint(ui: &egui::Ui, rect: Rect, state: &ExcalidrawViewState, element: &Value, files: &Value) {
    if !visible(element) {
        return;
    }
    let painter = ui.painter();
    let origin = point(element);
    let size = egui::vec2(number(element, "width"), number(element, "height"));
    let a = screen_pos(origin, rect, state);
    let b = screen_pos(origin + size, rect, state);
    let r = Rect::from_two_pos(a, b);
    let stroke = element_stroke(element, state.zoom, ui.visuals().text_color());
    let angle = element_angle(element);
    let corners: Vec<Pos2> = [
        origin,
        origin + egui::vec2(size.x, 0.0),
        origin + size,
        origin + egui::vec2(0.0, size.y),
    ]
    .into_iter()
    .map(|p| screen_element_point(element, p, rect, state))
    .collect();
    let fill = fill_color(element).map(|color| faded(color, element));
    match element["type"].as_str().unwrap_or("") {
        "rectangle" => {
            let rounding = if element["roundness"].is_null() {
                0.0
            } else {
                (size.x.abs().min(size.y.abs()) * 0.16).min(18.0)
            };
            let outline_local = rounded_rectangle_points(origin, size, rounding);
            let outline: Vec<Pos2> = outline_local
                .into_iter()
                .map(|p| screen_element_point(element, p, rect, state))
                .collect();
            let fill_style = element["fillStyle"].as_str().unwrap_or("solid");
            if let Some(fill) = fill {
                if matches!(fill_style, "hachure" | "cross-hatch") && angle.abs() < f32::EPSILON {
                    paint_hatch_fill(painter, r, fill, fill_style == "cross-hatch");
                } else {
                    painter.add(egui::Shape::convex_polygon(
                        outline.clone(),
                        fill,
                        Stroke::NONE,
                    ));
                }
            }
            paint_rough_outline(painter, &outline, stroke, element, state.zoom);
        }
        "diamond" => {
            let local = [
                origin + egui::vec2(size.x / 2.0, 0.0),
                origin + egui::vec2(size.x, size.y / 2.0),
                origin + egui::vec2(size.x / 2.0, size.y),
                origin + egui::vec2(0.0, size.y / 2.0),
            ];
            let points: Vec<Pos2> = local
                .into_iter()
                .map(|p| screen_element_point(element, p, rect, state))
                .collect();
            painter.add(egui::Shape::convex_polygon(
                points.clone(),
                fill.unwrap_or(Color32::TRANSPARENT),
                Stroke::NONE,
            ));
            paint_rough_outline(painter, &points, stroke, element, state.zoom);
        }
        "ellipse" => {
            let points: Vec<Pos2> = (0..48)
                .map(|i| {
                    let t = i as f32 * std::f32::consts::TAU / 48.0;
                    screen_element_point(
                        element,
                        origin
                            + egui::vec2(
                                size.x / 2.0 + t.cos() * size.x / 2.0,
                                size.y / 2.0 + t.sin() * size.y / 2.0,
                            ),
                        rect,
                        state,
                    )
                })
                .collect();
            painter.add(egui::Shape::convex_polygon(
                points.clone(),
                fill.unwrap_or(Color32::TRANSPARENT),
                Stroke::NONE,
            ));
            paint_rough_outline(painter, &points, stroke, element, state.zoom);
        }
        "image" => {
            if let Some(data_url) = element["fileId"]
                .as_str()
                .and_then(|id| files.get(id))
                .and_then(|file| file["dataURL"].as_str())
                .and_then(rustidian::assets::data_image_uri)
            {
                let mut uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                if let Some(crop) = element["crop"].as_object() {
                    let natural_width =
                        crop["naturalWidth"].as_f64().unwrap_or(1.0).max(1.0) as f32;
                    let natural_height =
                        crop["naturalHeight"].as_f64().unwrap_or(1.0).max(1.0) as f32;
                    let x = crop["x"].as_f64().unwrap_or(0.0) as f32;
                    let y = crop["y"].as_f64().unwrap_or(0.0) as f32;
                    let width = crop["width"].as_f64().unwrap_or(natural_width as f64) as f32;
                    let height = crop["height"].as_f64().unwrap_or(natural_height as f64) as f32;
                    uv = Rect::from_min_max(
                        egui::pos2(
                            (x / natural_width).clamp(0.0, 1.0),
                            (y / natural_height).clamp(0.0, 1.0),
                        ),
                        egui::pos2(
                            ((x + width) / natural_width).clamp(0.0, 1.0),
                            ((y + height) / natural_height).clamp(0.0, 1.0),
                        ),
                    );
                }
                if element["scale"][0].as_f64().unwrap_or(1.0) < 0.0 {
                    std::mem::swap(&mut uv.min.x, &mut uv.max.x);
                }
                if element["scale"][1].as_f64().unwrap_or(1.0) < 0.0 {
                    std::mem::swap(&mut uv.min.y, &mut uv.max.y);
                }
                egui::Image::new(data_url)
                    .uv(uv)
                    .tint(Color32::WHITE.gamma_multiply(opacity_factor(element)))
                    .rotate(angle, Vec2::splat(0.5))
                    .paint_at(ui, r);
            } else {
                painter.rect_stroke(r, 0, stroke, egui::StrokeKind::Middle);
                painter.text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    "Missing image",
                    egui::FontId::proportional(12.0),
                    stroke.color,
                );
            }
        }
        "line" | "arrow" | "freedraw" => {
            let points: Vec<Pos2> = element["points"]
                .as_array()
                .map(|points| {
                    points
                        .iter()
                        .filter_map(|p| {
                            Some(screen_element_point(
                                element,
                                origin + egui::vec2(p[0].as_f64()? as f32, p[1].as_f64()? as f32),
                                rect,
                                state,
                            ))
                        })
                        .collect()
                })
                .unwrap_or_else(|| {
                    vec![
                        screen_element_point(element, origin, rect, state),
                        screen_element_point(element, origin + size, rect, state),
                    ]
                });
            let points = linear_render_points(&points, element);
            if points.len() >= 2 {
                paint_polyline(painter, points.clone(), stroke, element, state.zoom);
                if element["type"] == "arrow" {
                    let end_kind = element["endArrowhead"].as_str().or(Some("arrow"));
                    paint_arrowhead(
                        painter,
                        points[points.len() - 1],
                        points[points.len() - 2],
                        end_kind,
                        stroke,
                    );
                    paint_arrowhead(
                        painter,
                        points[0],
                        points[1],
                        element["startArrowhead"].as_str(),
                        stroke,
                    );
                }
            }
        }
        "text" => {
            let font = text_font(element, state.zoom);
            let text_color = stroke.color;
            let text = element["text"].as_str().unwrap_or("").to_owned();
            let bound = !element["containerId"].is_null();
            let galley = painter.layout_no_wrap(text, font, text_color);
            let element_size = egui::vec2(
                number(element, "width") * state.zoom,
                number(element, "height") * state.zoom,
            );
            let galley_size = galley.size();
            let horizontal =
                element["textAlign"]
                    .as_str()
                    .unwrap_or(if bound { "center" } else { "left" });
            let vertical =
                element["verticalAlign"]
                    .as_str()
                    .unwrap_or(if bound { "middle" } else { "top" });
            let x = match horizontal {
                "center" => 0.0,
                "right" => (element_size.x - galley_size.x) / 2.0,
                _ => -(element_size.x - galley_size.x) / 2.0,
            };
            let y = match vertical {
                "middle" => 0.0,
                "bottom" => (element_size.y - galley_size.y) / 2.0,
                _ => -(element_size.y - galley_size.y) / 2.0,
            };
            let center = screen_pos(rotation_center(element), rect, state)
                + rotate_delta(egui::vec2(x, y), angle);
            let pos = center - galley_size / 2.0;
            painter.add(
                epaint::TextShape::new(pos, galley, text_color)
                    .with_angle_and_anchor(angle, egui::Align2::CENTER_CENTER)
                    .with_opacity_factor(opacity_factor(element)),
            );
        }
        "frame" | "magicframe" => {
            let name = element["name"].as_str().unwrap_or("Frame");
            paint_frame(painter, &corners, name, stroke);
        }
        "embeddable" => {
            painter.add(egui::Shape::convex_polygon(
                corners.clone(),
                Color32::from_rgba_unmultiplied(128, 128, 128, 20),
                stroke,
            ));
            painter.text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                element["link"].as_str().unwrap_or("Embedded content"),
                egui::FontId::proportional(13.0),
                stroke.color,
            );
        }
        _ => {}
    }
}

fn tool_button(ui: &mut egui::Ui, tool: Tool, active: bool, hint: &str, tip: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(space::CONTROL), Sense::click());
    let painter = ui.painter();
    if active || response.hovered() {
        painter.rect_filled(
            rect,
            theme::radius::ROW,
            if active {
                ui.visuals().widgets.active.weak_bg_fill
            } else {
                ui.visuals().widgets.hovered.bg_fill
            },
        );
    }
    let color = if active {
        theme::interactive(ui)
    } else {
        ui.visuals().text_color()
    };
    let stroke = Stroke::new(1.5, color);
    let p = |x: f32, y: f32| rect.center() + egui::vec2(x - 15.0, y - 15.0) * (space::ICON / 20.0);
    match tool {
        Tool::Select => {
            painter.add(egui::Shape::closed_line(
                vec![
                    p(8., 5.),
                    p(8., 22.),
                    p(12., 18.),
                    p(15., 24.),
                    p(18., 22.),
                    p(15., 16.),
                    p(21., 16.),
                ],
                stroke,
            ));
        }
        Tool::Hand => {
            painter.add(egui::Shape::line(
                vec![
                    p(8., 17.),
                    p(7., 13.),
                    p(9., 12.),
                    p(11., 16.),
                    p(11., 7.),
                    p(13., 6.),
                    p(14., 13.),
                    p(14., 5.),
                    p(16., 5.),
                    p(17., 13.),
                    p(17., 7.),
                    p(19., 7.),
                    p(20., 14.),
                    p(20., 10.),
                    p(22., 10.),
                    p(22., 18.),
                    p(20., 23.),
                    p(12., 23.),
                    p(8., 17.),
                ],
                stroke,
            ));
        }
        Tool::Rect => {
            painter.rect_stroke(
                Rect::from_min_max(p(6., 7.), p(23., 22.)),
                2,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
        Tool::Diamond => {
            painter.add(egui::Shape::closed_line(
                vec![p(15., 5.), p(24., 15.), p(15., 24.), p(6., 15.)],
                stroke,
            ));
        }
        Tool::Ellipse => {
            painter.circle_stroke(p(15., 15.), 8.5 * space::ICON / 20.0, stroke);
        }
        Tool::Arrow => {
            painter.line_segment([p(7., 22.), p(22., 7.)], stroke);
            painter.line_segment([p(15., 7.), p(22., 7.)], stroke);
            painter.line_segment([p(22., 7.), p(22., 14.)], stroke);
        }
        Tool::Line => {
            painter.line_segment([p(7., 22.), p(22., 7.)], stroke);
        }
        Tool::Freedraw => {
            painter.add(egui::Shape::closed_line(
                vec![p(7., 22.), p(9., 17.), p(20., 6.), p(23., 9.), p(12., 20.)],
                stroke,
            ));
            painter.line_segment([p(9., 17.), p(12., 20.)], stroke);
        }
        Tool::Text => {
            painter.line_segment([p(7., 23.), p(14., 6.)], stroke);
            painter.line_segment([p(14., 6.), p(21., 23.)], stroke);
            painter.line_segment([p(10., 17.), p(18., 17.)], stroke);
        }
        Tool::Eraser => {
            painter.add(egui::Shape::closed_line(
                vec![
                    p(6., 17.),
                    p(16., 6.),
                    p(23., 12.),
                    p(13., 23.),
                    p(10., 23.),
                ],
                stroke,
            ));
            painter.line_segment([p(10., 13.), p(17., 19.)], stroke);
            painter.line_segment([p(13., 23.), p(23., 23.)], stroke);
        }
    }
    if !hint.is_empty() {
        painter.text(
            rect.right_bottom() - egui::vec2(space::XS - space::HAIRLINE, space::XS / 2.0),
            egui::Align2::RIGHT_BOTTOM,
            hint,
            egui::FontId::proportional(8.),
            ui.visuals().weak_text_color(),
        );
    }
    let name = match tool {
        Tool::Select => "select",
        Tool::Hand => "hand",
        Tool::Rect => "rectangle",
        Tool::Diamond => "diamond",
        Tool::Ellipse => "ellipse",
        Tool::Arrow => "arrow",
        Tool::Line => "line",
        Tool::Freedraw => "draw",
        Tool::Text => "text",
        Tool::Eraser => "eraser",
    };
    crate::ui_probe::record(ui.ctx(), format!("drawing-tool:{name}"), rect);
    response.on_hover_text(tip).clicked()
}

fn zoom_around_point(pan: Vec2, old_zoom: f32, new_zoom: f32, anchor: Vec2) -> Vec2 {
    anchor - (anchor - pan) * (new_zoom / old_zoom)
}

fn separator(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(
        egui::vec2(space::HAIRLINE, space::ICON + space::XS / 2.0),
        Sense::hover(),
    );
    ui.painter().line_segment(
        [r.center_top(), r.center_bottom()],
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
}

fn zoom_button(ui: &mut egui::Ui, plus: bool) -> egui::Response {
    let (r, response) = ui.allocate_exact_size(Vec2::splat(space::CONTROL_SM), Sense::click());
    theme::control_feedback(ui, &response);
    let stroke = Stroke::new(1.5, ui.visuals().text_color());
    let half = space::ICON / 2.0;
    ui.painter().line_segment(
        [
            r.center() - egui::vec2(half, 0.0),
            r.center() + egui::vec2(half, 0.0),
        ],
        stroke,
    );
    if plus {
        ui.painter().line_segment(
            [
                r.center() - egui::vec2(0.0, half),
                r.center() + egui::vec2(0.0, half),
            ],
            stroke,
        );
    }
    response.on_hover_text(if plus { "Zoom in" } else { "Zoom out" })
}

fn zoom_percentage(ui: &mut egui::Ui, zoom: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(space::CONTROL_SM + space::XL, space::CONTROL_SM),
        Sense::click(),
    );
    theme::control_feedback(ui, &response);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        format!("{:.0}%", zoom * 100.0),
        egui::TextStyle::Button.resolve(ui.style()),
        ui.visuals().text_color(),
    );
    response.on_hover_text("Reset zoom")
}

fn lock_button(ui: &mut egui::Ui, active: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(space::CONTROL), Sense::click());
    let painter = ui.painter();
    if active || response.hovered() {
        painter.rect_filled(
            rect,
            theme::radius::ROW,
            ui.visuals().widgets.hovered.bg_fill,
        );
    }
    let p = |x: f32, y: f32| rect.center() + egui::vec2(x - 15.0, y - 15.0) * (space::ICON / 20.0);
    let stroke = Stroke::new(1.5, ui.visuals().text_color());
    painter.rect_stroke(
        Rect::from_min_max(p(8., 14.), p(22., 24.)),
        2,
        stroke,
        egui::StrokeKind::Middle,
    );
    painter.add(egui::Shape::line(
        vec![
            p(11., 14.),
            p(11., 9.),
            p(13., 6.),
            p(17., 6.),
            p(19., 9.),
            p(19., if active { 14. } else { 10. }),
        ],
        stroke,
    ));
    response.on_hover_text("Keep tool active").clicked()
}

fn history_button(ui: &mut egui::Ui, redo: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(Vec2::splat(space::CONTROL_SM), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(r, theme::radius::ROW, ui.visuals().widgets.hovered.bg_fill);
    }
    let p = |x: f32, y: f32| r.min + egui::vec2(if redo { 28.0 - x } else { x }, y);
    let stroke = Stroke::new(1.5, ui.visuals().text_color());
    ui.painter().add(egui::Shape::line(
        vec![p(7., 11.), p(11., 7.), p(7., 11.), p(11., 15.)],
        stroke,
    ));
    ui.painter().add(egui::Shape::line(
        vec![
            p(7., 11.),
            p(17., 11.),
            p(20., 13.),
            p(21., 16.),
            p(20., 19.),
            p(17., 21.),
            p(12., 21.),
        ],
        stroke,
    ));
    crate::ui_probe::record(
        ui.ctx(),
        if redo { "drawing-redo" } else { "drawing-undo" },
        r,
    );
    response
        .on_hover_text(if redo { "Redo" } else { "Undo" })
        .clicked()
}

/// Returns true when the document's serialized drawing changed.
pub fn show(ui: &mut egui::Ui, document: &mut Document, state: &mut ExcalidrawViewState) -> bool {
    if state
        .last_text
        .as_deref()
        .is_some_and(|text| text != document.text)
    {
        state.undo.clear();
        state.redo.clear();
        state.drag = None;
        state.selected.clear();
        state.text_position = None;
        state.text_id = None;
    }
    state.last_text = Some(document.text.clone());
    let mut drawing = match Drawing::parse(&document.text) {
        Ok(drawing) => drawing,
        Err(error) => {
            ui.horizontal(|ui| {
                ui.label(format!("Cannot open drawing: {error}"));
                if ui.button("Markdown").clicked() {
                    state.show_markdown = true;
                }
            });
            return false;
        }
    };
    let Some(mut elements) = drawing.data["elements"].as_array().cloned() else {
        ui.label("Drawing has no elements array. Open Markdown to inspect it.");
        if ui.button("Markdown").clicked() {
            state.show_markdown = true;
        }
        return false;
    };
    let colors = [
        ui.visuals().text_color(),
        Color32::from_rgb(224, 49, 49),
        Color32::from_rgb(47, 158, 68),
        Color32::from_rgb(25, 113, 194),
        Color32::from_rgb(240, 140, 0),
        Color32::from_rgb(190, 75, 170),
    ];
    let fills = [
        Color32::from_rgb(248, 249, 250),
        Color32::from_rgb(255, 201, 201),
        Color32::from_rgb(178, 242, 187),
        Color32::from_rgb(165, 216, 255),
        Color32::from_rgb(255, 236, 153),
        Color32::from_rgb(238, 190, 250),
    ];
    let mut changed = false;
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    crate::ui_probe::record(ui.ctx(), "drawing-canvas", rect);
    if !state.view_initialized {
        state.view_initialized = true;
        let (zoom, pan) = opening_view(&elements, rect.size());
        state.zoom = zoom;
        state.pan = pan;
    }
    let mut pasted_image = None;
    let mut pasted_text = None;
    if !ui.ctx().text_edit_focused() {
        ui.input_mut(|input| {
            for event in &mut input.events {
                match event {
                    egui::Event::PasteImage(image) => {
                        pasted_image = Some(image.clone());
                        *event = egui::Event::Paste(String::new());
                    }
                    egui::Event::Paste(text) if !text.trim().is_empty() => {
                        pasted_text = Some(text.clone());
                    }
                    _ => {}
                }
            }
        });
    }
    let paste_center = canvas_pos(rect.center(), rect, state);
    if let Some(image) = pasted_image {
        match insert_pasted_image(&mut elements, &mut drawing, state, &image, paste_center) {
            Ok(()) => changed = true,
            Err(error) => crate::notices::once(ui.ctx(), "drawing-paste-image", error),
        }
    }
    if let Some(text) = pasted_text {
        let inserted = parse_clipboard(&text).is_some_and(|(copies, files)| {
            insert_clipboard_elements(
                &mut elements,
                &mut drawing,
                state,
                copies,
                files,
                paste_center,
            )
        }) || insert_pasted_text(
            &mut elements,
            &drawing,
            state,
            &text,
            paste_center,
            colors[state.color],
        );
        changed |= inserted;
    }
    egui::Area::new(ui.scope_id().with("drawing-tools"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::CENTER_TOP)
        .fixed_pos(rect.center_top() + egui::vec2(0.0, space::M))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(space::margin(space::XS, space::XS))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = space::XS / 2.0;
                    ui.horizontal_centered(|ui| {
                        if lock_button(ui, state.tool_locked) {
                            state.tool_locked = !state.tool_locked;
                        }
                        separator(ui);
                        for (tool, hint, tip) in [
                            (Tool::Hand, "", "Hand — H"),
                            (Tool::Select, "1", "Select — V or 1"),
                            (Tool::Rect, "2", "Rectangle — R or 2"),
                            (Tool::Diamond, "3", "Diamond — D or 3"),
                            (Tool::Ellipse, "4", "Ellipse — O or 4"),
                            (Tool::Arrow, "5", "Arrow — A or 5"),
                            (Tool::Line, "6", "Line — L or 6"),
                            (Tool::Freedraw, "7", "Draw — P or 7"),
                            (Tool::Text, "8", "Text — T or 8"),
                            (Tool::Eraser, "0", "Eraser — E or 0"),
                        ] {
                            if tool_button(ui, tool, state.tool == tool, hint, tip) {
                                state.tool = tool;
                            }
                        }
                    });
                });
        });
    let style_before = (
        state.color,
        state.fill,
        state.width,
        state.stroke_style,
        state.curve,
    );
    egui::Area::new(ui.scope_id().with("drawing-style"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::CENTER_TOP)
        .fixed_pos(
            rect.center_top()
                + egui::vec2(
                    0.0,
                    space::M + space::CONTROL + space::XS * 3.0 + space::XS / 2.0,
                ),
        )
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(space::margin(space::XS, space::XS))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = space::XS / 2.0;
                    ui.horizontal_centered(|ui| {
                        ui.set_min_height(space::CONTROL);
                        for (i, color) in colors.iter().enumerate() {
                            let (r, response) = ui.allocate_exact_size(
                                Vec2::splat(space::CONTROL_SM),
                                Sense::click(),
                            );
                            theme::control_feedback(ui, &response);
                            if state.color == i {
                                ui.painter().circle_stroke(
                                    r.center(),
                                    space::ICON / 2.0 + space::XS / 2.0,
                                    Stroke::new(space::HAIRLINE, theme::interactive(ui)),
                                );
                            }
                            ui.painter()
                                .circle_filled(r.center(), space::ICON_SM / 2.0, *color);
                            if response.on_hover_text("Stroke color").clicked() {
                                state.color = i;
                            }
                        }
                        separator(ui);
                        for i in 0..=colors.len() {
                            let (r, response) = ui.allocate_exact_size(
                                Vec2::splat(space::CONTROL_SM),
                                Sense::click(),
                            );
                            theme::control_feedback(ui, &response);
                            if state.fill == i {
                                ui.painter().circle_stroke(
                                    r.center(),
                                    space::ICON / 2.0 + space::XS / 2.0,
                                    Stroke::new(space::HAIRLINE, theme::interactive(ui)),
                                );
                            }
                            if i == 0 {
                                ui.painter().circle_filled(
                                    r.center(),
                                    space::ICON_SM / 2.0,
                                    ui.visuals().window_fill,
                                );
                                ui.painter().line_segment(
                                    [
                                        r.center()
                                            - egui::vec2(
                                                space::ICON_SM / 2.0,
                                                space::ICON_SM / 2.0,
                                            ),
                                        r.center()
                                            + egui::vec2(
                                                space::ICON_SM / 2.0,
                                                space::ICON_SM / 2.0,
                                            ),
                                    ],
                                    Stroke::new(1.5, Color32::from_rgb(224, 49, 49)),
                                );
                            } else {
                                ui.painter().circle_filled(
                                    r.center(),
                                    space::ICON_SM / 2.0,
                                    fills[i - 1],
                                );
                            }
                            crate::ui_probe::record(ui.ctx(), format!("drawing-fill:{i}"), r);
                            if response
                                .on_hover_text(if i == 0 {
                                    "Transparent fill"
                                } else {
                                    "Fill color"
                                })
                                .clicked()
                            {
                                state.fill = i;
                            }
                        }
                        separator(ui);
                        for (i, style) in ["solid", "dashed", "dotted"].iter().enumerate() {
                            let (r, response) = ui.allocate_exact_size(
                                Vec2::splat(space::CONTROL_SM),
                                Sense::click(),
                            );
                            theme::control_feedback(ui, &response);
                            if state.stroke_style == i {
                                ui.painter().rect_filled(
                                    r,
                                    theme::radius::ROW,
                                    ui.visuals().widgets.active.weak_bg_fill,
                                );
                            }
                            let y = r.center().y;
                            let stroke = Stroke::new(1.6, ui.visuals().text_color());
                            match *style {
                                "dashed" => {
                                    for x in [-7.0, 0.0, 7.0] {
                                        ui.painter().line_segment(
                                            [
                                                r.center() + egui::vec2(x - 2.0, 0.0),
                                                egui::pos2(r.center().x + x + 2.0, y),
                                            ],
                                            stroke,
                                        );
                                    }
                                }
                                "dotted" => {
                                    for x in [-6.0, 0.0, 6.0] {
                                        ui.painter().circle_filled(
                                            r.center() + egui::vec2(x, 0.0),
                                            1.5,
                                            ui.visuals().text_color(),
                                        );
                                    }
                                }
                                _ => {
                                    ui.painter().line_segment(
                                        [
                                            r.center() - egui::vec2(space::ICON / 2.0, 0.0),
                                            r.center() + egui::vec2(space::ICON / 2.0, 0.0),
                                        ],
                                        stroke,
                                    );
                                }
                            }
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("drawing-stroke-style:{style}"),
                                r,
                            );
                            if response.on_hover_text("Stroke style").clicked() {
                                state.stroke_style = i;
                            }
                        }
                        separator(ui);
                        for (width, thickness) in [(1.0, 1.2), (2.0, 2.2), (4.0, 3.4)] {
                            let (r, response) = ui.allocate_exact_size(
                                Vec2::splat(space::CONTROL_SM),
                                Sense::click(),
                            );
                            if state.width == width {
                                ui.painter().rect_filled(
                                    r,
                                    theme::radius::ROW,
                                    ui.visuals().widgets.active.weak_bg_fill,
                                );
                            }
                            theme::control_feedback(ui, &response);
                            ui.painter().line_segment(
                                [
                                    r.center() - egui::vec2(space::ICON / 2.0, 0.0),
                                    r.center() + egui::vec2(space::ICON / 2.0, 0.0),
                                ],
                                Stroke::new(thickness, ui.visuals().text_color()),
                            );
                            if response.on_hover_text("Stroke width").clicked() {
                                state.width = width;
                            }
                        }
                        separator(ui);
                        let response = ui.selectable_label(state.curve, "Curve");
                        crate::ui_probe::record(
                            ui.ctx(),
                            "drawing-line-shape:curve",
                            response.rect,
                        );
                        if response.on_hover_text("Curve lines and arrows").clicked() {
                            state.curve = !state.curve;
                        }
                    });
                });
        });
    if style_before
        != (
            state.color,
            state.fill,
            state.width,
            state.stroke_style,
            state.curve,
        )
        && !state.selected.is_empty()
    {
        let before = elements.clone();
        let fill = (state.fill > 0).then(|| fills[state.fill - 1]);
        for element in elements.iter_mut().filter(|e| selected(e, &state.selected)) {
            style_new_element(
                element,
                state.width,
                state.stroke_style,
                colors[state.color],
                fill,
            );
            if matches!(element["type"].as_str(), Some("line" | "arrow")) {
                set_linear_curve(element, state.curve);
            }
        }
        remember(state, snapshot(&before, &drawing));
        changed = true;
    }
    egui::Area::new(ui.scope_id().with("drawing-markdown"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::RIGHT_TOP)
        .fixed_pos(rect.right_top() + egui::vec2(-space::M, space::M))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(space::margin(space::XS, 0.0))
                .show(ui, |ui| {
                    let button = ui.add_sized(
                        [space::CONTROL * 3.0, space::CONTROL],
                        egui::Button::new("Markdown").frame_when_inactive(false),
                    );
                    crate::ui_probe::record(ui.ctx(), "drawing-markdown", button.rect);
                    if button.clicked() {
                        state.show_markdown = true;
                    }
                });
        });
    let painter = ui.painter_at(rect);
    let step = 24.0 * state.zoom;
    if step >= 6.0 {
        let mut x = rect.left() + state.pan.x.rem_euclid(step);
        while x < rect.right() {
            let mut y = rect.top() + state.pan.y.rem_euclid(step);
            while y < rect.bottom() {
                painter.circle_filled(
                    egui::pos2(x, y),
                    1.0,
                    ui.visuals().weak_text_color().gamma_multiply(0.35),
                );
                y += step;
            }
            x += step;
        }
    }
    if response.hovered() {
        let (scroll, pinch, ctrl, shift) = ui.input(|i| {
            (
                i.smooth_scroll_delta(),
                i.zoom_delta(),
                i.modifiers.ctrl,
                i.modifiers.shift,
            )
        });
        if ctrl || pinch != 1.0 {
            let anchor = ui.input(|i| i.pointer.hover_pos()).unwrap_or(rect.center());
            let old = state.zoom;
            state.zoom = (old
                * if pinch != 1.0 {
                    pinch
                } else {
                    (scroll.y * 0.002).exp()
                })
            .clamp(0.1, 10.0);
            state.pan = zoom_around_point(state.pan, old, state.zoom, anchor - rect.min);
        } else if shift {
            state.pan += egui::vec2(scroll.x + scroll.y, 0.0);
        } else {
            state.pan += scroll;
        }
        if scroll != Vec2::ZERO {
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        }
    }
    if ui.is_enabled() && !ui.ctx().text_edit_focused() {
        if state.linear_draft.is_some() {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                state.linear_draft = None;
            } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter))
                && finish_linear_draft(&mut elements, &drawing, state, state.width)
            {
                changed = true;
            }
        }
        for (key, tool) in [
            (Key::Num1, Tool::Select),
            (Key::V, Tool::Select),
            (Key::H, Tool::Hand),
            (Key::Num2, Tool::Rect),
            (Key::R, Tool::Rect),
            (Key::Num3, Tool::Diamond),
            (Key::D, Tool::Diamond),
            (Key::Num4, Tool::Ellipse),
            (Key::O, Tool::Ellipse),
            (Key::Num5, Tool::Arrow),
            (Key::A, Tool::Arrow),
            (Key::Num6, Tool::Line),
            (Key::L, Tool::Line),
            (Key::Num7, Tool::Freedraw),
            (Key::P, Tool::Freedraw),
            (Key::Num8, Tool::Text),
            (Key::T, Tool::Text),
            (Key::Num0, Tool::Eraser),
            (Key::E, Tool::Eraser),
            (Key::Escape, Tool::Select),
        ] {
            if ui.input(|i| i.key_pressed(key) && !i.modifiers.command) {
                state.tool = tool;
            }
        }
        let redo = ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z)
        }) || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Y));
        if redo && let Some(next) = state.redo.pop() {
            state.undo.push(snapshot(&elements, &drawing));
            elements = next.elements;
            drawing.data["files"] = next.files;
            changed = true;
        } else if !redo
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z))
            && let Some(previous) = state.undo.pop()
        {
            state.redo.push(snapshot(&elements, &drawing));
            elements = previous.elements;
            drawing.data["files"] = previous.files;
            changed = true;
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            state.selected.clear();
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::A)) {
            state.selected = elements
                .iter()
                .filter(|e| visible(e))
                .filter_map(|e| e["id"].as_str().map(str::to_owned))
                .collect();
        }
        let copy = ui.input(|i| {
            i.events
                .iter()
                .any(|event| matches!(event, egui::Event::Copy))
        }) || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::C));
        let cut = ui.input(|i| {
            i.events
                .iter()
                .any(|event| matches!(event, egui::Event::Cut))
        }) || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::X));
        let clipboard_ids = deletion_ids(&elements, &state.selected);
        if (copy || cut)
            && let Some(payload) =
                clipboard_payload(&elements, &drawing.data["files"], &clipboard_ids)
        {
            ui.ctx().copy_text(payload);
            if cut {
                let before = elements.clone();
                elements.retain(|e| !selected(e, &clipboard_ids));
                drop_bindings_to(&mut elements, &clipboard_ids);
                state.selected.clear();
                remember(state, snapshot(&before, &drawing));
                changed = true;
            }
        }
        let ungroup = ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::G)
        });
        if ungroup && !state.selected.is_empty() {
            let before = elements.clone();
            for element in elements.iter_mut().filter(|e| selected(e, &state.selected)) {
                if let Some(groups) = element["groupIds"].as_array().cloned()
                    && !groups.is_empty()
                {
                    element["groupIds"] = json!(groups[..groups.len() - 1].to_vec());
                }
            }
            remember(state, snapshot(&before, &drawing));
            changed = true;
        } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::G))
            && state.selected.len() > 1
        {
            let selected_elements: Vec<&Value> = elements
                .iter()
                .filter(|e| selected(e, &state.selected))
                .collect();
            let existing = selected_elements
                .first()
                .and_then(|element| element["groupIds"].as_array())
                .and_then(|groups| groups.last())
                .and_then(Value::as_str);
            let already_grouped = existing.is_some_and(|group| {
                selected_elements.iter().all(|element| {
                    element["groupIds"]
                        .as_array()
                        .and_then(|groups| groups.last())
                        .and_then(Value::as_str)
                        == Some(group)
                })
            });
            if !already_grouped {
                let before = elements.clone();
                let group = format!("group-{:016x}", fastrand::u64(..));
                for element in elements.iter_mut().filter(|e| selected(e, &state.selected)) {
                    let mut groups: Vec<String> = element["groupIds"]
                        .as_array()
                        .map(|values| {
                            values
                                .iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default();
                    if !groups.iter().any(|id| id == &group) {
                        groups.push(group.clone());
                    }
                    element["groupIds"] = json!(groups);
                }
                remember(state, snapshot(&before, &drawing));
                changed = true;
            }
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::D)) && state.drag.is_none()
        {
            let before = elements.clone();
            let copy_ids = duplication_ids(&elements, &state.selected);
            let mut copies: Vec<Value> = elements
                .iter()
                .filter(|e| selected(e, &copy_ids))
                .cloned()
                .collect();
            state.selected = remap_copied_elements(&mut copies);
            for e in &mut copies {
                e["x"] = json!(number(e, "x") + 12.0);
                e["y"] = json!(number(e, "y") + 12.0);
            }
            if !copies.is_empty() {
                elements.extend(copies);
                remember(state, snapshot(&before, &drawing));
                changed = true;
            }
        }
        let z_action = if ui.input_mut(|i| {
            i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                Key::CloseBracket,
            )
        }) {
            Some("front")
        } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::CloseBracket)) {
            Some("forward")
        } else if ui.input_mut(|i| {
            i.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                Key::OpenBracket,
            )
        }) {
            Some("back")
        } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::OpenBracket)) {
            Some("backward")
        } else {
            None
        };
        if let Some(action) = z_action {
            let before = snapshot(&elements, &drawing);
            if reorder_selected(&mut elements, &state.selected, action) {
                remember(state, before);
                changed = true;
            }
        }
        let mut delta = Vec2::ZERO;
        let step = if ui.input(|i| i.modifiers.shift) {
            10.0
        } else {
            1.0
        };
        for (key, d) in [
            (Key::ArrowLeft, egui::vec2(-step, 0.0)),
            (Key::ArrowRight, egui::vec2(step, 0.0)),
            (Key::ArrowUp, egui::vec2(0.0, -step)),
            (Key::ArrowDown, egui::vec2(0.0, step)),
        ] {
            if ui.input(|i| i.key_pressed(key) && !i.modifiers.command) {
                delta += d;
            }
        }
        if delta != Vec2::ZERO && !state.selected.is_empty() {
            let before = elements.clone();
            for e in elements.iter_mut().filter(|e| selected(e, &state.selected)) {
                e["x"] = json!(number(e, "x") + delta.x);
                e["y"] = json!(number(e, "y") + delta.y);
            }
            translate_bound_arrows(&mut elements, &state.selected, delta, &state.selected);
            sync_container_texts(&mut elements);
            if elements != before {
                remember(state, snapshot(&before, &drawing));
                changed = true;
            }
        }
        if ui.input(|i| i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace))
            && !state.selected.is_empty()
        {
            let before = elements.clone();
            let removal = deletion_ids(&elements, &state.selected);
            elements.retain(|e| !selected(e, &removal));
            drop_bindings_to(&mut elements, &removal);
            state.selected.clear();
            if elements != before {
                remember(state, snapshot(&before, &drawing));
                changed = true;
            }
        }
        let reset_zoom = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Num0));
        let zoom_in = ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::COMMAND, Key::Plus)
                || i.consume_key(egui::Modifiers::COMMAND, Key::Equals)
        });
        let zoom_out = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Minus));
        if reset_zoom {
            state.zoom = 1.0;
            state.pan = rect.size() / 2.0;
        } else if zoom_in || zoom_out {
            let factor = if zoom_out { 1.0 / 1.2 } else { 1.2 };
            let old = state.zoom;
            state.zoom = (old * factor).clamp(0.1, 10.0);
            state.pan = zoom_around_point(state.pan, old, state.zoom, rect.size() / 2.0);
        } else if ui.input(|i| i.modifiers.shift && i.key_pressed(Key::Num1))
            && let Some((zoom, pan)) = zoom_to_fit(&elements, rect.size())
        {
            state.zoom = zoom;
            state.pan = pan;
        }
    }
    let pointer = response.interact_pointer_pos();
    let copy_drag_modifiers = ui.input(|i| i.modifiers.ctrl && i.modifiers.alt);
    let shift_locked = ui.input(|i| i.modifiers.shift);
    if response.drag_started()
        && let Some(p) = pointer
    {
        let start = canvas_pos(
            ui.input(|i| i.pointer.press_origin()).unwrap_or(p),
            rect,
            state,
        );
        let pan = state.tool == Tool::Hand
            || ui.input(|i| i.pointer.middle_down() || i.key_down(Key::Space));
        let index = elements
            .iter()
            .rposition(|e| visible(e) && hit(e, start, state.zoom));
        let mut selection = selection_bounds(&elements, &state.selected);
        let rotate = if !pan && state.tool == Tool::Select {
            selection.and_then(|r| {
                (rotation_handle(r, state.zoom).distance(start) <= 8.0 / state.zoom).then(|| {
                    RotateDrag {
                        center: r.center(),
                        start_angle: pointer_angle(r.center(), start),
                    }
                })
            })
        } else {
            None
        };
        let resize = if !pan && state.tool == Tool::Select && rotate.is_none() {
            selection.and_then(|r| {
                handles(r)
                    .iter()
                    .position(|h| h.distance(start) <= 7.0 / state.zoom)
            })
        } else {
            None
        };
        if !pan && state.tool == Tool::Select && resize.is_none() && rotate.is_none() {
            if let Some(index) = index {
                let members = group_member_selection(&elements, index);
                if !members.is_empty()
                    && !members
                        .iter()
                        .all(|id| state.selected.iter().any(|selected| selected == id))
                {
                    if !ui.input(|i| i.modifiers.shift) {
                        state.selected.clear();
                    }
                    for id in members {
                        if !state.selected.iter().any(|selected| selected == &id) {
                            state.selected.push(id);
                        }
                    }
                }
            } else if !selection.is_some_and(|r| r.contains(start)) {
                state.selected.clear();
            }
            selection = selection_bounds(&elements, &state.selected);
        }
        let original = elements.clone();
        let mut baseline = original.clone();
        let mut copied = false;
        if copy_drag_modifiers
            && state.tool == Tool::Select
            && resize.is_none()
            && rotate.is_none()
            && (index.is_some() || selection.is_some_and(|r| r.contains(start)))
        {
            let copy_ids = duplication_ids(&elements, &state.selected);
            let mut copies: Vec<Value> = original
                .iter()
                .filter(|element| selected(element, &copy_ids))
                .cloned()
                .collect();
            if !copies.is_empty() {
                state.selected = remap_copied_elements(&mut copies);
                baseline.extend(copies);
                copied = true;
            }
        }
        if copied {
            elements = baseline.clone();
        }
        state.drag = Some(Drag {
            start,
            move_origin: start,
            baseline,
            original,
            copied,
            index,
            points: vec![start],
            pan,
            resize,
            rotate,
            selection_bounds: selection,
        });
    }
    if let Some(p) = pointer {
        let current = canvas_pos(p, rect, state);
        let style_width = state.width;
        let style_stroke_style = state.stroke_style;
        let style_stroke = colors[state.color];
        let style_curve = state.curve;
        if let Some(drag) = state.drag.as_mut() {
            if drag.pan {
                state.pan += response.drag_delta();
            } else if response.dragged() || response.drag_stopped() {
                let start = drag.start;
                let index = drag.index;
                let moving_selection = state.tool == Tool::Select
                    && drag.resize.is_none()
                    && drag.rotate.is_none()
                    && (index.is_some()
                        || drag.selection_bounds.is_some_and(|r| r.contains(start)));
                if moving_selection && copy_drag_modifiers && !drag.copied {
                    duplicate_dragged_selection(
                        &mut elements,
                        drag,
                        &mut state.selected,
                        current,
                        shift_locked,
                    );
                }
                if state.tool == Tool::Eraser {
                    let hit_ids: Vec<String> = elements
                        .iter()
                        .filter(|element| visible(element) && hit(element, current, state.zoom))
                        .filter_map(|element| element["id"].as_str().map(str::to_owned))
                        .collect();
                    if !hit_ids.is_empty() {
                        let removal = deletion_ids(&elements, &hit_ids);
                        elements.retain(|element| !selected(element, &removal));
                    }
                } else if state.tool == Tool::Select
                    && let Some(rotate) = &drag.rotate
                {
                    elements = drag.baseline.clone();
                    let delta = normalized_angle(
                        pointer_angle(rotate.center, current) - rotate.start_angle,
                    );
                    for e in elements.iter_mut().filter(|e| selected(e, &state.selected)) {
                        let center = rotation_center(e);
                        let moved = rotate_point(center, rotate.center, delta);
                        let shift = moved - center;
                        e["angle"] = json!(normalized_angle(element_angle(e) + delta));
                        e["x"] = json!(number(e, "x") + shift.x);
                        e["y"] = json!(number(e, "y") + shift.y);
                    }
                    sync_container_texts(&mut elements);
                } else if state.tool == Tool::Select
                    && let Some(handle) = drag.resize
                    && let Some(from) = drag.selection_bounds
                {
                    let delta = current - start;
                    let mut to = from;
                    if matches!(handle, 0 | 6 | 7) {
                        to.min.x = (from.min.x + delta.x).min(from.max.x - 0.001);
                    }
                    if matches!(handle, 2..=4) {
                        to.max.x = (from.max.x + delta.x).max(from.min.x + 0.001);
                    }
                    if matches!(handle, 0..=2) {
                        to.min.y = (from.min.y + delta.y).min(from.max.y - 0.001);
                    }
                    if matches!(handle, 4..=6) {
                        to.max.y = (from.max.y + delta.y).max(from.min.y + 0.001);
                    }
                    elements = drag.baseline.clone();
                    for e in elements.iter_mut().filter(|e| selected(e, &state.selected)) {
                        resize_element(e, from, to);
                    }
                    sync_container_texts(&mut elements);
                } else if state.tool == Tool::Select
                    && (index.is_some() || drag.selection_bounds.is_some_and(|r| r.contains(start)))
                {
                    elements = drag.baseline.clone();
                    let movement = axis_locked(current - drag.move_origin, shift_locked);
                    for e in elements.iter_mut().filter(|e| selected(e, &state.selected)) {
                        e["x"] = json!(number(e, "x") + movement.x);
                        e["y"] = json!(number(e, "y") + movement.y);
                    }
                    translate_bound_arrows(
                        &mut elements,
                        &state.selected,
                        movement,
                        &state.selected,
                    );
                    sync_container_texts(&mut elements);
                } else if state.tool == Tool::Select {
                    state.selected = ids_with_group_members(
                        &elements,
                        &marquee_select(&elements, Rect::from_two_pos(start, current)),
                    );
                } else if matches!(
                    state.tool,
                    Tool::Rect
                        | Tool::Diamond
                        | Tool::Ellipse
                        | Tool::Arrow
                        | Tool::Line
                        | Tool::Freedraw
                ) {
                    if state.tool == Tool::Freedraw {
                        drag.points.push(current);
                    }
                    elements = drag.baseline.clone();
                    let kind = match state.tool {
                        Tool::Rect => "rectangle",
                        Tool::Diamond => "diamond",
                        Tool::Ellipse => "ellipse",
                        Tool::Arrow => "arrow",
                        Tool::Line => "line",
                        _ => "freedraw",
                    };
                    let linear = matches!(state.tool, Tool::Arrow | Tool::Line | Tool::Freedraw);
                    let origin = if linear {
                        start
                    } else {
                        egui::pos2(start.x.min(current.x), start.y.min(current.y))
                    };
                    let mut e = new_element(kind, origin, style_stroke, style_width);
                    let fill = (state.fill > 0).then(|| fills[state.fill - 1]);
                    style_new_element(&mut e, style_width, style_stroke_style, style_stroke, fill);
                    if matches!(state.tool, Tool::Arrow | Tool::Line) {
                        set_linear_curve(&mut e, style_curve);
                    }
                    e["width"] = json!(if linear {
                        current.x - start.x
                    } else {
                        (current.x - start.x).abs()
                    });
                    e["height"] = json!(if linear {
                        current.y - start.y
                    } else {
                        (current.y - start.y).abs()
                    });
                    if linear {
                        let points = if state.tool == Tool::Freedraw {
                            drag.points.clone()
                        } else {
                            vec![start, current]
                        };
                        e["points"] = json!(
                            points
                                .iter()
                                .map(|p| vec![p.x - start.x, p.y - start.y])
                                .collect::<Vec<_>>()
                        );
                    }
                    let id = e["id"].as_str().unwrap_or_default().to_owned();
                    elements.push(e);
                    state.selected = vec![id];
                }
            }
        }
    }
    if response.drag_stopped()
        && let Some(drag) = state.drag.take()
        && elements != drag.original
    {
        if state.tool == Tool::Arrow
            && let Some(arrow_id) = state.selected.first().cloned()
        {
            bind_arrow_endpoints(&mut elements, &arrow_id, state.zoom);
        }
        remember(
            state,
            Snapshot {
                elements: drag.original,
                files: drawing.data["files"].clone(),
            },
        );
        changed = true;
        if !state.tool_locked && state.tool != Tool::Select {
            state.tool = Tool::Select;
        }
    }
    if (response.clicked() || response.double_clicked())
        && let Some(p) = pointer
    {
        let p = canvas_pos(p, rect, state);
        if state.text_position.is_some() {
            if finish_text(&mut elements, &drawing, state, colors[state.color]) {
                changed = true;
            }
        } else {
            let index = elements
                .iter()
                .rposition(|e| visible(e) && hit(e, p, state.zoom));
            match state.tool {
                Tool::Select => {
                    if let Some(index) = index {
                        let members = group_member_selection(&elements, index);
                        let id = elements[index]["id"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned();
                        if ui.input(|i| i.modifiers.shift) {
                            if members
                                .iter()
                                .all(|id| state.selected.iter().any(|selected| selected == id))
                            {
                                state
                                    .selected
                                    .retain(|selected| !members.contains(selected));
                            } else {
                                for id in members {
                                    if !state.selected.iter().any(|selected| selected == &id) {
                                        state.selected.push(id);
                                    }
                                }
                            }
                        } else {
                            state.selected = members;
                        }
                        let repeated_click =
                            state.last_click.as_ref().is_some_and(|(last_id, when)| {
                                last_id == &id && when.elapsed().as_secs_f32() < 0.55
                            });
                        let double_click = response.double_clicked() || repeated_click;
                        state.last_click = Some((id.clone(), Instant::now()));
                        if double_click {
                            let element_type = elements[index]["type"].as_str().unwrap_or("");
                            if element_type == "text" {
                                state.text = elements[index]["originalText"]
                                    .as_str()
                                    .or_else(|| elements[index]["text"].as_str())
                                    .unwrap_or("")
                                    .to_owned();
                                state.text_position = Some(point(&elements[index]));
                                state.text_id = Some(id.to_owned());
                                state.text_container = None;
                            } else if matches!(
                                element_type,
                                "rectangle" | "diamond" | "ellipse" | "arrow"
                            ) {
                                let bound_text = elements[index]["boundElements"]
                                    .as_array()
                                    .and_then(|bound| {
                                        bound.iter().find_map(|item| {
                                            (item["type"] == "text")
                                                .then(|| item["id"].as_str().map(str::to_owned))
                                                .flatten()
                                        })
                                    })
                                    .and_then(|text_id| {
                                        elements.iter().find(|element| {
                                            element["id"].as_str() == Some(text_id.as_str())
                                        })
                                    })
                                    .cloned();
                                if let Some(text_element) = bound_text {
                                    state.text = text_element["originalText"]
                                        .as_str()
                                        .or_else(|| text_element["text"].as_str())
                                        .unwrap_or("")
                                        .to_owned();
                                    state.text_position = Some(point(&text_element));
                                    state.text_id = text_element["id"].as_str().map(str::to_owned);
                                    state.text_container = None;
                                } else {
                                    state.text.clear();
                                    state.text_position =
                                        Some(unrotated_bounds(&elements[index]).center());
                                    state.text_id = None;
                                    state.text_container = Some(id.to_owned());
                                }
                            }
                        }
                    } else {
                        state.selected.clear();
                    }
                }
                Tool::Eraser => {
                    if let Some(index) = index {
                        let before = elements.clone();
                        let id = elements[index]["id"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned();
                        let removal = deletion_ids(&elements, &[id]);
                        elements.retain(|e| !selected(e, &removal));
                        drop_bindings_to(&mut elements, &removal);
                        remember(state, snapshot(&before, &drawing));
                        changed = true;
                    }
                }
                Tool::Text => {
                    state.text.clear();
                    state.text_position = Some(p);
                    state.text_id = None;
                    state.text_container = None;
                }
                Tool::Arrow | Tool::Line => {
                    let arrow = state.tool == Tool::Arrow;
                    if response.double_clicked() {
                        if finish_linear_draft(&mut elements, &drawing, state, state.width) {
                            changed = true;
                        }
                    } else {
                        let restart = state
                            .linear_draft
                            .as_ref()
                            .is_none_or(|draft| draft.arrow != arrow);
                        if restart {
                            state.linear_draft = Some(LinearDraft {
                                arrow,
                                points: vec![p],
                                color: colors[state.color],
                            });
                        } else if let Some(draft) = state.linear_draft.as_mut()
                            && draft
                                .points
                                .last()
                                .is_none_or(|last| last.distance(p) > 1.0 / state.zoom)
                        {
                            draft.points.push(p);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    for element in &elements {
        if state.text_id.as_deref() != element["id"].as_str() || state.text_id.is_none() {
            paint(ui, rect, state, element, &drawing.data["files"]);
        }
    }
    if let Some(draft) = &state.linear_draft {
        let mut points: Vec<Pos2> = draft
            .points
            .iter()
            .map(|p| screen_pos(*p, rect, state))
            .collect();
        if let Some(p) = pointer {
            points.push(p);
        }
        let stroke = Stroke::new(state.width, draft.color);
        if points.len() >= 2 {
            painter.line(points.clone(), stroke);
            if draft.arrow {
                paint_arrowhead(
                    &painter,
                    *points.last().unwrap(),
                    points[points.len() - 2],
                    Some("arrow"),
                    stroke,
                );
            }
        }
    }
    if let Some(r) = selection_bounds(&elements, &state.selected) {
        let screen = Rect::from_two_pos(
            screen_pos(r.min, rect, state),
            screen_pos(r.max, rect, state),
        );
        let accent = Color32::from_rgb(105, 101, 219);
        painter.rect_stroke(
            screen,
            0,
            Stroke::new(1.0, accent),
            egui::StrokeKind::Middle,
        );
        let rotate_canvas = rotation_handle(r, state.zoom);
        let rotate_screen = screen_pos(rotate_canvas, rect, state);
        painter.line_segment(
            [
                screen_pos(egui::pos2(r.center().x, r.top()), rect, state),
                rotate_screen,
            ],
            Stroke::new(1.0, accent),
        );
        painter.circle_filled(rotate_screen, 4.0, Color32::WHITE);
        painter.circle_stroke(rotate_screen, 4.0, Stroke::new(1.0, accent));
        for hp in handles(r) {
            let p = screen_pos(hp, rect, state);
            painter.rect_filled(
                Rect::from_center_size(p, egui::vec2(8.0, 8.0)),
                0,
                Color32::WHITE,
            );
            painter.rect_stroke(
                Rect::from_center_size(p, egui::vec2(8.0, 8.0)),
                0,
                Stroke::new(1.0, accent),
                egui::StrokeKind::Middle,
            );
        }
    }
    if let Some(drag) = &state.drag
        && !drag.pan
        && drag.index.is_none()
        && drag.selection_bounds.is_none()
        && state.tool == Tool::Select
        && let Some(p) = pointer
    {
        let r = Rect::from_two_pos(screen_pos(drag.start, rect, state), p);
        painter.rect_filled(r, 0, Color32::from_rgba_unmultiplied(105, 101, 219, 35));
        painter.rect_stroke(
            r,
            0,
            Stroke::new(1.0, Color32::from_rgb(105, 101, 219)),
            egui::StrokeKind::Middle,
        );
    }
    if response.hovered() {
        let cursor = if state.drag.as_ref().is_some_and(|d| d.pan) {
            egui::CursorIcon::Grabbing
        } else if state.tool == Tool::Hand || ui.input(|i| i.key_down(Key::Space)) {
            egui::CursorIcon::Grab
        } else if state.tool == Tool::Select {
            let p = ui
                .input(|i| i.pointer.hover_pos())
                .map(|p| canvas_pos(p, rect, state));
            let handle = p.and_then(|p| {
                selection_bounds(&elements, &state.selected).and_then(|r| {
                    handles(r)
                        .iter()
                        .position(|h| h.distance(p) <= 7.0 / state.zoom)
                })
            });
            match handle {
                Some(0 | 4) => egui::CursorIcon::ResizeNwSe,
                Some(2 | 6) => egui::CursorIcon::ResizeNeSw,
                Some(1 | 5) => egui::CursorIcon::ResizeVertical,
                Some(3 | 7) => egui::CursorIcon::ResizeHorizontal,
                _ if p.is_some_and(|p| {
                    selection_bounds(&elements, &state.selected).is_some_and(|r| r.contains(p))
                }) =>
                {
                    egui::CursorIcon::Move
                }
                _ => egui::CursorIcon::Default,
            }
        } else {
            egui::CursorIcon::Crosshair
        };
        ui.ctx().set_cursor_icon(cursor);
    }
    if let Some(p) = state.text_position {
        let pos = screen_pos(p, rect, state);
        let lines = state.text.lines().count().max(1) as f32;
        let longest = state
            .text
            .lines()
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(1) as f32;
        let font_size = 20.0 * state.zoom;
        let max_width = (rect.width() - space::XL).max(180.0);
        let width = (longest * font_size * 0.56 + 24.0).clamp(180.0, max_width);
        let height = (lines * font_size * 1.25 + 12.0).clamp(34.0, 180.0);
        let response = ui.put(
            Rect::from_min_size(pos, egui::vec2(width, height)),
            egui::TextEdit::multiline(&mut state.text)
                .id_salt("drawing-text")
                .font(egui::FontId::new(
                    font_size,
                    egui::FontFamily::Name("excalidraw-hand".into()),
                ))
                .desired_width(width - 16.0),
        );
        if !response.has_focus() && !response.lost_focus() {
            response.request_focus();
        }
        if response.lost_focus()
            && !ui.input(|i| i.key_pressed(Key::Escape))
            && finish_text(&mut elements, &drawing, state, colors[state.color])
        {
            changed = true;
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            state.text_position = None;
            state.text_id = None;
            state.tool = Tool::Select;
        }
    }
    egui::Area::new(ui.scope_id().with("drawing-controls"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(rect.left_bottom() + egui::vec2(space::M, -space::M))
        .show(ui.ctx(), |ui| {
            ui.spacing_mut().item_spacing.x = space::S;
            ui.spacing_mut().interact_size.y = space::CONTROL_SM;
            ui.horizontal(|ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(crate::theme::space::margin(
                        crate::theme::space::XS,
                        crate::theme::space::XS - crate::theme::space::HAIRLINE,
                    ))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.spacing_mut().interact_size.y = space::CONTROL_SM;
                        ui.horizontal(|ui| {
                            if zoom_button(ui, false).clicked() {
                                let old = state.zoom;
                                state.zoom = (old / 1.2).max(0.1);
                                state.pan = zoom_around_point(
                                    state.pan,
                                    old,
                                    state.zoom,
                                    rect.size() / 2.0,
                                );
                            }
                            if zoom_percentage(ui, state.zoom).clicked() {
                                state.zoom = 1.0;
                                state.pan = rect.size() / 2.0;
                            }
                            if zoom_button(ui, true).clicked() {
                                let old = state.zoom;
                                state.zoom = (old * 1.2).min(10.0);
                                state.pan = zoom_around_point(
                                    state.pan,
                                    old,
                                    state.zoom,
                                    rect.size() / 2.0,
                                );
                            }
                        });
                    });
                egui::Frame::popup(ui.style())
                    .inner_margin(crate::theme::space::margin(
                        crate::theme::space::XS,
                        crate::theme::space::XS - crate::theme::space::HAIRLINE,
                    ))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.spacing_mut().interact_size.y = space::CONTROL_SM;
                        ui.horizontal(|ui| {
                            if history_button(ui, false)
                                && let Some(previous) = state.undo.pop()
                            {
                                state.redo.push(snapshot(&elements, &drawing));
                                elements = previous.elements;
                                drawing.data["files"] = previous.files;
                                changed = true;
                            }
                            if history_button(ui, true)
                                && let Some(next) = state.redo.pop()
                            {
                                state.undo.push(snapshot(&elements, &drawing));
                                elements = next.elements;
                                drawing.data["files"] = next.files;
                                changed = true;
                            }
                        });
                    });
            });
        });
    let saved = changed && save(document, &mut drawing, &elements);
    if saved {
        state.last_text = Some(document.text.clone());
    }
    saved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_preserves_canvas_position_under_anchor() {
        for (pan, old, new, anchor) in [
            (Vec2::ZERO, 1.0, 2.0, egui::vec2(150.0, 75.0)),
            (egui::vec2(-30.0, 40.0), 0.1, 10.0, egui::vec2(1.0, 2.0)),
            (egui::vec2(90.0, -60.0), 4.0, 0.5, Vec2::ZERO),
        ] {
            let before = (anchor - pan) / old;
            let after = (anchor - zoom_around_point(pan, old, new, anchor)) / new;
            assert!((before - after).length() < 0.001);
        }
    }

    #[test]
    fn new_rectangles_and_diamonds_use_excalidraw_rounded_edges() {
        for kind in ["rectangle", "diamond"] {
            let element = new_element(kind, egui::pos2(10.0, 20.0), Color32::BLACK, 2.0);
            assert_eq!(element["roundness"]["type"].as_i64(), Some(3));
        }
    }

    #[test]
    fn rounded_rectangle_points_follow_each_corner() {
        let points = rounded_rectangle_points(egui::pos2(10.0, 20.0), egui::vec2(100.0, 50.0), 8.0);
        assert!(points.len() > 16);
        assert!(points.iter().all(|p| (10.0..=110.0).contains(&p.x)));
        assert!(points.iter().all(|p| (20.0..=70.0).contains(&p.y)));
        assert!(
            points
                .iter()
                .any(|p| (p.x - 102.0).abs() < 0.1 && (p.y - 20.0).abs() < 0.1)
        );
    }

    #[test]
    fn opening_view_zooms_out_to_fit_but_does_not_zoom_in() {
        let small = [json!({"x":100,"y":100,"width":40,"height":30,"type":"rectangle"})];
        let large = [json!({"x":0,"y":0,"width":1000,"height":700,"type":"rectangle"})];
        let (small_zoom, _) = opening_view(&small, egui::vec2(600.0, 500.0));
        let (large_zoom, _) = opening_view(&large, egui::vec2(600.0, 500.0));
        assert_eq!(small_zoom, 1.0);
        assert!(large_zoom < 1.0);
    }

    #[test]
    fn opening_view_leaves_room_for_floating_canvas_controls() {
        let elements = [json!({"x":0,"y":0,"width":1000,"height":650,"type":"rectangle"})];
        let (_, pan) = opening_view(&elements, egui::vec2(1200.0, 800.0));
        assert!(pan.y > 40.0);
    }

    #[test]
    fn fit_centers_visible_elements_and_handles_empty_drawings() {
        assert!(zoom_to_fit(&[], egui::vec2(400.0, 300.0)).is_none());
        let elements = vec![
            json!({"x": 10, "y": 20, "width": 100, "height": 50}),
            json!({"x": 9000, "y": 9000, "width": 1, "height": 1, "isDeleted": true}),
        ];
        let (zoom, pan) = zoom_to_fit(&elements, egui::vec2(400.0, 300.0)).unwrap();
        assert!((zoom - 3.2).abs() < 0.001);
        assert!((pan + egui::vec2(60.0, 45.0) * zoom - egui::vec2(200.0, 150.0)).length() < 0.001);
    }

    #[test]
    fn marquee_finds_intersections_and_ignores_deleted_elements() {
        let elements = vec![
            json!({"id":"a", "x":0, "y":0, "width":10, "height":10}),
            json!({"id":"b", "x":30, "y":30, "width":5, "height":5}),
            json!({"id":"c", "x":0, "y":0, "width":5, "height":5, "isDeleted":true}),
        ];
        assert_eq!(
            marquee_select(
                &elements,
                Rect::from_min_max(egui::pos2(9.0, 9.0), egui::pos2(12.0, 12.0))
            ),
            vec!["a"]
        );
        assert!(
            marquee_select(
                &elements,
                Rect::from_min_max(egui::pos2(15.0, 15.0), egui::pos2(20.0, 20.0))
            )
            .is_empty()
        );
    }

    #[test]
    fn resizing_scales_relative_points_and_zero_dimensions_remain_finite() {
        let mut element = json!({"x":10, "y":20, "width":10, "height":0, "points":[[0,0],[10,0]]});
        resize_element(
            &mut element,
            Rect::from_min_max(egui::pos2(10.0, 20.0), egui::pos2(20.0, 20.0)),
            Rect::from_min_max(egui::pos2(5.0, 10.0), egui::pos2(25.0, 10.0)),
        );
        assert_eq!(number(&element, "x"), 5.0);
        assert_eq!(number(&element, "width"), 20.0);
        assert_eq!(element["points"][1][0].as_f64(), Some(20.0));
        assert_eq!(number(&element, "height"), 0.0);
    }

    #[test]
    fn line_hit_testing_uses_segments() {
        let line = json!({"type":"line", "x":0, "y":0, "width":100, "height":100, "points":[[0,0],[100,100]]});
        assert!(hit(&line, egui::pos2(50.0, 53.0), 1.0));
        assert!(!hit(&line, egui::pos2(10.0, 90.0), 1.0));
        assert!(!hit(&line, egui::pos2(50.0, 57.0), 2.0));
    }

    #[test]
    fn curved_line_hit_testing_uses_the_rendered_curve() {
        let points = [[0, 0], [200, 0], [200, 200]];
        let sharp = json!({"type":"line", "x":0, "y":0, "width":200, "height":200, "points":points, "roundness":null});
        let curved = json!({"type":"line", "x":0, "y":0, "width":200, "height":200, "points":points, "roundness":{"type":2}});
        assert!(!hit(&sharp, egui::pos2(100.0, -12.5), 1.0));
        assert!(hit(&curved, egui::pos2(100.0, -12.5), 1.0));
    }

    #[test]
    fn shift_axis_lock_chooses_the_dominant_direction() {
        assert_eq!(
            axis_locked(egui::vec2(30.0, 20.0), true),
            egui::vec2(30.0, 0.0)
        );
        assert_eq!(
            axis_locked(egui::vec2(20.0, 30.0), true),
            egui::vec2(0.0, 30.0)
        );
        assert_eq!(
            axis_locked(egui::vec2(30.0, 20.0), false),
            egui::vec2(30.0, 20.0)
        );
    }

    #[test]
    fn round_linear_elements_render_as_smooth_curves() {
        let straight = [egui::pos2(0.0, 0.0), egui::pos2(10.0, 0.0)];
        assert_eq!(curved_points(&straight), straight);
        let points = [
            egui::pos2(0.0, 0.0),
            egui::pos2(10.0, 10.0),
            egui::pos2(20.0, 0.0),
        ];
        let curved = curved_points(&points);
        assert!(curved.len() > points.len());
        assert_eq!(curved.first(), points.first());
        assert_eq!(curved.last(), points.last());
        assert!(curved.iter().any(|p| (p.y - 7.5).abs() > 0.2));
    }

    #[test]
    fn duplication_includes_container_text_in_either_direction() {
        let elements = vec![
            json!({"id":"shape", "type":"rectangle"}),
            json!({"id":"label", "type":"text", "containerId":"shape"}),
            json!({"id":"loose", "type":"text"}),
        ];
        assert_eq!(
            duplication_ids(&elements, &["shape".to_owned()]),
            vec!["shape", "label"]
        );
        assert_eq!(
            duplication_ids(&elements, &["label".to_owned()]),
            vec!["label", "shape"]
        );
    }

    #[test]
    fn copied_bindings_remap_only_when_both_sides_are_copied() {
        let mut copies = [
            json!({"id":"shape", "type":"rectangle", "boundElements":[{"id":"label", "type":"text"}, {"id":"arrow", "type":"arrow"}]}),
            json!({"id":"label", "type":"text", "containerId":"shape"}),
            json!({"id":"arrow", "type":"arrow", "startBinding":{"elementId":"shape"}, "endBinding":{"elementId":"outside"}}),
        ];
        let selected = remap_copied_elements(&mut copies);
        assert_eq!(selected.len(), 3);
        assert_eq!(
            copies[0]["boundElements"][0]["id"].as_str(),
            Some(selected[1].as_str())
        );
        assert_eq!(
            copies[0]["boundElements"][1]["id"].as_str(),
            Some(selected[2].as_str())
        );
        assert_eq!(
            copies[1]["containerId"].as_str(),
            Some(selected[0].as_str())
        );
        assert_eq!(
            copies[2]["startBinding"]["elementId"].as_str(),
            Some(selected[0].as_str())
        );
        assert!(copies[2]["endBinding"].is_null());
    }

    #[test]
    fn hand_drawn_paths_are_deterministic_wavy_and_preserve_endpoints() {
        let line = [egui::pos2(0.0, 0.0), egui::pos2(200.0, 0.0)];
        let first = rough_open_path(&line, 42, 0, 1.0);
        assert_eq!(first, rough_open_path(&line, 42, 0, 1.0));
        assert_ne!(first, rough_open_path(&line, 42, 1, 1.0));
        assert_eq!(first.first(), line.first());
        assert_eq!(first.last(), line.last());
        assert!(first.len() > 2);
        assert!(first.iter().any(|p| p.y.abs() > 0.05));

        let square = [
            egui::pos2(0.0, 0.0),
            egui::pos2(100.0, 0.0),
            egui::pos2(100.0, 100.0),
            egui::pos2(0.0, 100.0),
        ];
        let closed = rough_closed_path(&square, 42, 0, 1.0);
        assert_eq!(closed.first(), closed.last());
        assert!(closed.len() > square.len());
    }

    #[test]
    fn neutral_drawing_strokes_follow_the_interface_theme() {
        assert_eq!(
            color(&json!({"strokeColor":"#212529"}), Color32::WHITE),
            Color32::WHITE
        );
        assert_eq!(
            color(&json!({"strokeColor":"#ffffff"}), Color32::BLACK),
            Color32::BLACK
        );
        assert_eq!(
            color(&json!({"strokeColor":"#e03131"}), Color32::WHITE),
            Color32::from_rgb(224, 49, 49)
        );
    }

    #[test]
    fn excalidraw_default_text_uses_the_handwritten_font() {
        let hand = text_font(&json!({"fontSize":20, "fontFamily":1}), 1.0);
        assert_eq!(
            hand.family,
            egui::FontFamily::Name("excalidraw-hand".into())
        );
        assert_eq!(
            text_font(&json!({"fontSize":20, "fontFamily":2}), 1.0).family,
            egui::FontFamily::Proportional
        );
        assert_eq!(
            text_font(&json!({"fontSize":20, "fontFamily":3}), 1.0).family,
            egui::FontFamily::Monospace
        );
    }

    #[test]
    fn copied_bindings_to_uncopied_elements_are_dropped() {
        let mut copies = [
            json!({"id":"shape", "type":"rectangle", "boundElements":[{"id":"arrow", "type":"arrow"}]}),
            json!({"id":"arrow", "type":"arrow", "startBinding":{"elementId":"shape"}, "endBinding":{"elementId":"other"}}),
        ];
        remap_copied_elements(&mut copies[..1]);
        assert_eq!(copies[0]["boundElements"].as_array().unwrap().len(), 0);

        let mut arrow = vec![copies[1].clone()];
        remap_copied_elements(&mut arrow);
        assert!(arrow[0]["startBinding"].is_null());
        assert!(arrow[0]["endBinding"].is_null());
    }
}
