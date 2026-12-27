//! An editable vector canvas for Excalidraw documents.
#[path = "excalidraw_ui/chrome.rs"]
mod chrome;
#[path = "excalidraw_ui/clipboard_export.rs"]
mod clipboard_export;
#[path = "excalidraw_ui/commands.rs"]
mod commands;
#[path = "excalidraw_ui/constraints.rs"]
mod constraints;
#[path = "excalidraw_ui/context_menu.rs"]
mod context_menu;
#[path = "excalidraw_ui/diagrams.rs"]
mod diagrams;
#[path = "excalidraw_ui/files.rs"]
mod files;
#[path = "excalidraw_ui/flowchart.rs"]
mod flowchart;
#[path = "excalidraw_ui/frame_actions.rs"]
mod frame_actions;
#[path = "excalidraw_ui/icons.rs"]
mod icons;
#[path = "excalidraw_ui/ink.rs"]
mod ink;
#[path = "excalidraw_ui/interaction.rs"]
mod interaction;
#[path = "excalidraw_ui/labels.rs"]
mod labels;
#[path = "excalidraw_ui/library_panel.rs"]
mod library_panel;
#[path = "excalidraw_ui/minimap.rs"]
mod minimap;
#[path = "excalidraw_ui/regions.rs"]
mod regions;

use crate::theme::{self, space};
use chrome::{action_button, choice_button, color_swatch};
use eframe::egui::{self, Color32, Key, Pos2, Rect, Sense, Stroke, Vec2};
use rustidian::{
    excalidraw::{
        Drawing, binding as xbinding, elements as xelements, export as xexport, fonts as xfonts,
        geometry as xgeometry,
    },
    vault::Document,
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Instant,
};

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
    Sticky,
    Lasso,
    Bucket,
    Recognize,
    Image,
    Eraser,
    Frame,
    Laser,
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
    linear_point: Option<(String, usize)>,
    linear_segment: Option<(String, usize)>,
    crop_handle: Option<u8>,
    pressures: Vec<f32>,
    eraser_ids: Vec<String>,
}

struct LinearDraft {
    arrow: bool,
    points: Vec<Pos2>,
    color: Color32,
    seed: u32,
}

#[derive(PartialEq)]
struct StyleControls {
    color: usize,
    fill: usize,
    custom_stroke: Option<Color32>,
    custom_fill: Option<Color32>,
    width: f32,
    constant_stroke: bool,
    stroke_style: usize,
    fill_style: usize,
    roughness: i64,
    edges_round: bool,
    arrow_type: xelements::ArrowType,
    start_arrowhead: String,
    end_arrowhead: String,
    font_family: i64,
    font_size: f32,
    text_align: String,
    text_vertical_align: String,
    opacity: f32,
}

impl StyleControls {
    fn from_state(state: &ExcalidrawViewState) -> Self {
        Self {
            color: state.color,
            fill: state.fill,
            custom_stroke: state.custom_stroke,
            custom_fill: state.custom_fill,
            width: state.width,
            constant_stroke: state.constant_stroke,
            stroke_style: state.stroke_style,
            fill_style: state.fill_style,
            roughness: state.roughness,
            edges_round: state.edges_round,
            arrow_type: state.arrow_type,
            start_arrowhead: state.start_arrowhead.clone(),
            end_arrowhead: state.end_arrowhead.clone(),
            font_family: state.font_family,
            font_size: state.font_size,
            text_align: state.text_align.clone(),
            text_vertical_align: state.text_vertical_align.clone(),
            opacity: state.opacity,
        }
    }
}

#[derive(Clone)]
struct Snapshot {
    elements: Vec<Value>,
    files: Option<Value>,
    app_state: Option<Value>,
}

impl Snapshot {
    fn restore(self, drawing: &mut Drawing) -> Vec<Value> {
        if let Some(app) = self.app_state {
            drawing.data["appState"] = app;
        } else if let Some(scene) = drawing.data.as_object_mut() {
            scene.remove("appState");
        }
        if let Some(files) = self.files {
            drawing.data["files"] = files;
        } else if let Some(scene) = drawing.data.as_object_mut() {
            scene.remove("files");
        }
        self.elements
    }
}

pub struct ExcalidrawViewState {
    tool: Tool,
    tool_locked: bool,
    color: usize,
    fill: usize,
    custom_stroke: Option<Color32>,
    custom_fill: Option<Color32>,
    width: f32,
    constant_stroke: bool,
    stroke_style: usize,
    fill_style: usize,
    roughness: i64,
    edges_round: bool,
    curve: bool,
    arrow_type: xelements::ArrowType,
    start_arrowhead: String,
    end_arrowhead: String,
    font_family: i64,
    font_size: f32,
    text_align: String,
    text_vertical_align: String,
    opacity: f32,
    style_selection: Vec<String>,
    point_edit: Option<String>,
    selected_points: Vec<usize>,
    editing_group: Option<String>,
    frame_membership_explicit: bool,
    frame_title: Option<(String, String, bool)>,
    crop_edit: Option<(String, f32, f32)>,
    copied_style: Option<Value>,
    grid: bool,
    snap_objects: bool,
    minimap: bool,
    arrow_binding: bool,
    snap_midpoints: bool,
    zen_mode: bool,
    view_mode: bool,
    canvas_dark: bool,
    canvas_background: usize,
    custom_background: Option<Color32>,
    help_open: bool,
    menu_open: bool,
    extras_open: bool,
    confirm_clear: bool,
    confirm_clear_focus: bool,
    guides: Vec<(Pos2, Pos2)>,
    laser_trail: Vec<(Pos2, Instant)>,
    image_picker: rustidian::native_picker::Picker,
    library: library_panel::State,
    files: files::State,
    commands: commands::State,
    diagram: Option<diagrams::Source>,
    link_edit: Option<String>,
    link_text: String,
    pan: Vec2,
    zoom: f32,
    selected: Vec<String>,
    drag: Option<Drag>,
    flow: Option<flowchart::Preview>,
    linear_draft: Option<LinearDraft>,
    text: String,
    text_position: Option<Pos2>,
    text_click: Option<Pos2>,
    text_id: Option<String>,
    text_container: Option<String>,
    last_click: Option<(String, Instant)>,
    context_selection: bool,
    context_position: Pos2,
    paste_position: Option<Pos2>,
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
            custom_stroke: None,
            custom_fill: None,
            width: 2.0,
            constant_stroke: true,
            stroke_style: 0,
            fill_style: 2,
            roughness: 1,
            edges_round: true,
            curve: true,
            arrow_type: xelements::ArrowType::Curved,
            start_arrowhead: "none".into(),
            end_arrowhead: "arrow".into(),
            font_family: 5,
            font_size: 20.0,
            text_align: "left".into(),
            text_vertical_align: "middle".into(),
            opacity: 100.0,
            style_selection: Vec::new(),
            point_edit: None,
            selected_points: Vec::new(),
            editing_group: None,
            frame_membership_explicit: false,
            frame_title: None,
            crop_edit: None,
            copied_style: None,
            grid: false,
            snap_objects: false,
            minimap: false,
            arrow_binding: true,
            snap_midpoints: true,
            zen_mode: false,
            view_mode: false,
            canvas_dark: false,
            canvas_background: 0,
            custom_background: None,
            help_open: false,
            menu_open: false,
            extras_open: false,
            confirm_clear: false,
            confirm_clear_focus: false,
            guides: Vec::new(),
            laser_trail: Vec::new(),
            image_picker: Default::default(),
            library: Default::default(),
            files: Default::default(),
            commands: Default::default(),
            diagram: None,
            link_edit: None,
            link_text: String::new(),
            pan: Vec2::ZERO,
            zoom: 1.0,
            selected: Vec::new(),
            drag: None,
            flow: None,
            linear_draft: None,
            text: String::new(),
            text_position: None,
            text_click: None,
            text_id: None,
            text_container: None,
            last_click: None,
            context_selection: false,
            context_position: Pos2::ZERO,
            paste_position: None,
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

fn model_point(p: Pos2) -> xgeometry::Point {
    xgeometry::Point::new(p.x, p.y)
}

fn egui_point(p: xgeometry::Point) -> Pos2 {
    egui::pos2(p.x, p.y)
}

fn model_points(points: &[Pos2]) -> Vec<xgeometry::Point> {
    points.iter().copied().map(model_point).collect()
}

fn egui_points(points: &[xgeometry::Point]) -> Vec<Pos2> {
    points.iter().copied().map(egui_point).collect()
}

fn curved_points(points: &[Pos2]) -> Vec<Pos2> {
    egui_points(&xgeometry::smooth_curve(&model_points(points)))
}

fn linear_render_points(points: &[Pos2], element: &Value) -> Vec<Pos2> {
    if element["elbowed"].as_bool().unwrap_or(false) {
        egui_points(&xgeometry::elbow_route(&model_points(points)))
    } else if matches!(element["type"].as_str(), Some("line" | "arrow"))
        && !element["roundness"].is_null()
    {
        curved_points(points)
    } else {
        points.to_vec()
    }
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

// A single two-point connector or elbow is manipulated by its points.
// Keep the invisible corners out of hit testing as well as painting.
fn transform_box(elements: &[Value], state: &ExcalidrawViewState) -> Option<Rect> {
    if state.point_edit.is_some() {
        return None;
    }
    if state.selected.len() == 1
        && let Some(e) = elements.iter().find(|e| selected(e, &state.selected))
        && matches!(e["type"].as_str(), Some("arrow" | "line"))
        && (xelements::arrow_type(e) == xelements::ArrowType::Elbow
            || e["points"].as_array().is_some_and(|p| p.len() <= 2))
    {
        return None;
    }
    selection_bounds(elements, &state.selected)
}

fn bulk_selectable(element: &Value) -> bool {
    visible(element)
        && !element["locked"].as_bool().unwrap_or(false)
        && !(element["type"].as_str() == Some("text") && element["containerId"].is_string())
}

fn frame_clip(elements: &[Value], element: &Value) -> Option<Rect> {
    let frame_id = element["frameId"].as_str()?;
    elements
        .iter()
        .find(|frame| {
            visible(frame)
                && matches!(frame["type"].as_str(), Some("frame" | "magicframe"))
                && frame["id"].as_str() == Some(frame_id)
        })
        .map(bounds)
}

// Rebuild from the current drawing each paint so dragging and Undo cannot leave stale clips.
#[derive(Default)]
struct PaintClips<'a> {
    frames: HashMap<&'a str, Rect>,
    labels: HashMap<&'a str, &'a Value>,
}

impl<'a> PaintClips<'a> {
    fn new(elements: &'a [Value]) -> Self {
        let mut clips = Self::default();
        for element in elements {
            // Keep the first visible match in document order, even for duplicate IDs.
            match element["type"].as_str() {
                Some("frame" | "magicframe") if visible(element) => {
                    if let Some(id) = element["id"].as_str() {
                        clips.frames.entry(id).or_insert_with(|| bounds(element));
                    }
                }
                Some("text") if visible(element) => {
                    if let Some(id) = element["containerId"].as_str() {
                        clips.labels.entry(id).or_insert(element);
                    }
                }
                _ => {}
            }
        }
        clips
    }

    fn frame(&self, element: &Value) -> Option<Rect> {
        self.frames.get(element["frameId"].as_str()?).copied()
    }

    fn arrow_label(&self, element: &Value) -> Option<&'a Value> {
        if element["type"] != "arrow" {
            return None;
        }
        self.labels.get(element["id"].as_str()?).copied()
    }
}

fn marquee_select(elements: &[Value], area: Rect) -> Vec<String> {
    elements
        .iter()
        .filter(|e| {
            let visible_bounds =
                frame_clip(elements, e).map_or(bounds(e), |clip| bounds(e).intersect(clip));
            bulk_selectable(e)
                && visible_bounds.max.x >= visible_bounds.min.x
                && visible_bounds.max.y >= visible_bounds.min.y
                && area.contains_rect(visible_bounds)
        })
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
        if xelements::closed_path(element)
            && fill_color(element).is_some_and(|c| c.a() > 0)
            && ink::contains(&points, p)
        {
            return true;
        }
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
    if xelements::shape(element) {
        return xbinding::contains_with_margin(element, model_point(p), 4.0 / zoom);
    }
    let local = rotate_point(p, rotation_center(element), -element_angle(element));
    unrotated_bounds(element).expand(4.0 / zoom).contains(local)
}

fn hit_in_frame(elements: &[Value], element: &Value, p: Pos2, zoom: f32) -> bool {
    frame_clip(elements, element).is_none_or(|clip| clip.contains(p)) && hit(element, p, zoom)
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
    if let Some(points) = element.get_mut("points").and_then(Value::as_array_mut) {
        for p in points {
            if let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64()) {
                p[0] = json!(x * f64::from(scale.x));
                p[1] = json!(y * f64::from(scale.y));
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
    let adjusted =
        (available.x / bounds.width().max(1.0)).min(available.y / bounds.height().max(1.0));
    let zoom = normalized_zoom(((adjusted / ZOOM_STEP) + 0.001).floor() * ZOOM_STEP);
    let region_center = egui::vec2(size.x / 2.0, top_margin + available.y / 2.0);
    Some((zoom, region_center - bounds.center().to_vec2() * zoom))
}

fn zoom_to_fit(elements: &[Value], size: Vec2) -> Option<(f32, Vec2)> {
    zoom_to_fit_region(elements, size, 40.0, 40.0)
}

fn zoom_to_fit_capped(elements: &[Value], size: Vec2) -> Option<(f32, Vec2)> {
    let (zoom, pan) = zoom_to_fit(elements, size)?;
    if zoom <= 1.0 {
        return Some((zoom, pan));
    }
    let bounds = elements
        .iter()
        .filter(|e| visible(e))
        .map(bounds)
        .reduce(|a, b| a.union(b))?;
    Some((1.0, size / 2.0 - bounds.center().to_vec2()))
}

fn zoom_fit_shortcut_enabled(fit_key: u8, view_mode: bool) -> bool {
    fit_key == 1 || !view_mode
}

fn shifted_physical_key_pressed(input: &egui::InputState, desired_key: Key) -> bool {
    input.events.iter().any(|event| {
        matches!(
            event,
            egui::Event::Key {
                physical_key: Some(key),
                pressed: true,
                modifiers,
                ..
            } if *key == desired_key && modifiers.shift && !modifiers.command && !modifiers.alt
        )
    })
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

/// Desktop Excalidraw hides side handles but retains an outside resize band.
/// The element's painted edge itself remains available for moving the selection.
fn selection_resize_handle(r: Rect, p: Pos2, zoom: f32) -> Option<usize> {
    if let Some((index, _)) = handles(r)
        .iter()
        .enumerate()
        .find(|(index, point)| index % 2 == 0 && point.distance(p) <= 7.0 / zoom)
    {
        return Some(index);
    }
    let spacing = 4.0 / zoom;
    let border = r.expand(spacing);
    [
        (1, border.left_top(), border.right_top()),
        (3, border.right_top(), border.right_bottom()),
        (5, border.right_bottom(), border.left_bottom()),
        (7, border.left_bottom(), border.left_top()),
    ]
    .into_iter()
    .find(|(_, a, b)| {
        let delta = *b - *a;
        let fraction = ((p - *a).dot(delta) / delta.length_sq().max(0.001)).clamp(0.0, 1.0);
        (*a + fraction * delta).distance(p) < spacing - 0.001
    })
    .map(|(index, _, _)| index)
}

fn resized_bounds(from: Rect, handle: usize, delta: Vec2, centered: bool, aspect: bool) -> Rect {
    let left = matches!(handle, 0 | 6 | 7);
    let right = matches!(handle, 2..=4);
    let top = matches!(handle, 0..=2);
    let bottom = matches!(handle, 4..=6);
    let factor = if centered { 2.0 } else { 1.0 };
    let width = from.width().max(0.001);
    let height = from.height().max(0.001);
    let mut next_width = (width
        + factor
            * if left {
                -delta.x
            } else if right {
                delta.x
            } else {
                0.0
            })
    .max(0.001);
    let mut next_height = (height
        + factor
            * if top {
                -delta.y
            } else if bottom {
                delta.y
            } else {
                0.0
            })
    .max(0.001);
    if aspect {
        let x_changed = left || right;
        let y_changed = top || bottom;
        let use_width = x_changed
            && (!y_changed
                || (next_width / width - 1.0).abs() >= (next_height / height - 1.0).abs());
        if use_width {
            next_height = (height * next_width / width).max(0.001);
        } else if y_changed {
            next_width = (width * next_height / height).max(0.001);
        }
    }
    let center = from.center();
    let min_x = if centered || !(left || right) {
        center.x - next_width / 2.0
    } else if left {
        from.max.x - next_width
    } else {
        from.min.x
    };
    let min_y = if centered || !(top || bottom) {
        center.y - next_height / 2.0
    } else if top {
        from.max.y - next_height
    } else {
        from.min.y
    };
    Rect::from_min_size(
        egui::pos2(min_x, min_y),
        egui::vec2(next_width, next_height),
    )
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
        3 => Some(Color32::from_rgb(
            ((n >> 8) as u8 & 15) * 17,
            ((n >> 4) as u8 & 15) * 17,
            (n as u8 & 15) * 17,
        )),
        4 => Some(Color32::from_rgba_unmultiplied(
            ((n >> 12) as u8 & 15) * 17,
            ((n >> 8) as u8 & 15) * 17,
            ((n >> 4) as u8 & 15) * 17,
            (n as u8 & 15) * 17,
        )),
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
    if element["strokeColor"] == "transparent" {
        return Color32::TRANSPARENT;
    }
    element["strokeColor"]
        .as_str()
        .and_then(hex_color)
        .unwrap_or(fallback)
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
        Some("rectangle" | "diamond" | "ellipse" | "freedraw" | "line")
    ) {
        element["backgroundColor"] =
            json!(fill.map(color_hex).unwrap_or_else(|| "transparent".into()));
    }
}

fn active_stroke(state: &ExcalidrawViewState, colors: &[Color32]) -> Color32 {
    state
        .custom_stroke
        .unwrap_or(colors[state.color.min(colors.len().saturating_sub(1))])
}

fn active_fill(state: &ExcalidrawViewState, fills: &[Color32]) -> Option<Color32> {
    if state.custom_fill.is_some() {
        return state.custom_fill;
    }
    (state.fill > 0).then(|| fills[(state.fill - 1).min(fills.len().saturating_sub(1))])
}

fn color_index(color: Color32, choices: &[Color32]) -> Option<usize> {
    choices.iter().position(|choice| *choice == color)
}

fn apply_style_controls(
    element: &mut Value,
    controls: &StyleControls,
    stroke: Color32,
    fill: Option<Color32>,
) {
    let width = if element["type"] == "freedraw" {
        controls.width * 0.5
    } else {
        controls.width
    };
    style_new_element(element, width, controls.stroke_style, stroke, fill);
    if element["type"] == "freedraw" {
        element["strokeOptions"] = json!({"variability": if controls.constant_stroke { "constant" } else { "variable" }, "streamline": 0.5});
    }
    element["fillStyle"] = json!(["hachure", "cross-hatch", "solid"][controls.fill_style.min(2)]);
    xelements::set_roughness(element, controls.roughness);
    element["opacity"] = json!(controls.opacity.clamp(0.0, 100.0));
    if xelements::shape(element) || element["type"].as_str() == Some("line") {
        xelements::set_edges(element, controls.edges_round);
    }
    if element["type"].as_str() == Some("arrow") {
        xelements::set_arrow_type(element, controls.arrow_type);
    }
    if element["type"].as_str() == Some("arrow") {
        element["startArrowhead"] = if controls.start_arrowhead == "none" {
            Value::Null
        } else {
            json!(controls.start_arrowhead)
        };
        element["endArrowhead"] = if controls.end_arrowhead == "none" {
            Value::Null
        } else {
            json!(controls.end_arrowhead)
        };
    }
    if element["type"].as_str() == Some("text") {
        element["fontFamily"] = json!(controls.font_family);
        element["lineHeight"] = json!(xfonts::line_height(controls.font_family));
        element["fontSize"] = json!(controls.font_size);
        element["textAlign"] = json!(controls.text_align);
        if !element["containerId"].is_null() {
            element["verticalAlign"] = json!(controls.text_vertical_align);
        }
    }
}

fn apply_style_changes(
    element: &mut Value,
    before: &StyleControls,
    after: &StyleControls,
    stroke: Color32,
    fill: Option<Color32>,
) {
    if before.color != after.color || before.custom_stroke != after.custom_stroke {
        element["strokeColor"] = json!(color_hex(stroke));
    }
    if before.width != after.width {
        element["strokeWidth"] = json!(if element["type"] == "freedraw" {
            after.width * 0.5
        } else {
            after.width
        });
    }
    if before.constant_stroke != after.constant_stroke && element["type"] == "freedraw" {
        if !element["strokeOptions"].is_object() {
            element["strokeOptions"] = json!({});
        }
        element["strokeOptions"]["variability"] = json!(if after.constant_stroke {
            "constant"
        } else {
            "variable"
        });
    }
    if before.stroke_style != after.stroke_style {
        element["strokeStyle"] = json!(stroke_style_name(after.stroke_style));
    }
    if (before.fill != after.fill || before.custom_fill != after.custom_fill)
        && (xelements::shape(element)
            || matches!(element["type"].as_str(), Some("line" | "freedraw")))
    {
        element["backgroundColor"] =
            json!(fill.map(color_hex).unwrap_or_else(|| "transparent".into()));
    }
    if before.fill_style != after.fill_style {
        element["fillStyle"] = json!(["hachure", "cross-hatch", "solid"][after.fill_style.min(2)]);
    }
    if before.roughness != after.roughness {
        xelements::set_roughness(element, after.roughness);
    }
    if before.opacity != after.opacity {
        element["opacity"] = json!(after.opacity.clamp(0.0, 100.0));
    }
    if before.edges_round != after.edges_round
        && (xelements::shape(element) || element["type"].as_str() == Some("line"))
    {
        xelements::set_edges(element, after.edges_round);
    }
    if before.arrow_type != after.arrow_type && element["type"].as_str() == Some("arrow") {
        xelements::set_arrow_type(element, after.arrow_type);
    }
    if element["type"].as_str() == Some("arrow") {
        if before.start_arrowhead != after.start_arrowhead {
            element["startArrowhead"] = if after.start_arrowhead == "none" {
                Value::Null
            } else {
                json!(after.start_arrowhead)
            };
        }
        if before.end_arrowhead != after.end_arrowhead {
            element["endArrowhead"] = if after.end_arrowhead == "none" {
                Value::Null
            } else {
                json!(after.end_arrowhead)
            };
        }
    }
    apply_text_style_changes(element, before, after);
}

fn apply_text_style_changes(element: &mut Value, before: &StyleControls, after: &StyleControls) {
    if element["type"].as_str() == Some("text") {
        if before.text_vertical_align != after.text_vertical_align
            && !element["containerId"].is_null()
        {
            element["verticalAlign"] = json!(after.text_vertical_align);
        }
        if before.font_family != after.font_family {
            element["fontFamily"] = json!(after.font_family);
            element["lineHeight"] = json!(xfonts::line_height(after.font_family));
        }
        if before.font_size != after.font_size {
            element["fontSize"] = json!(after.font_size);
        }
        if before.text_align != after.text_align {
            element["textAlign"] = json!(after.text_align);
        }
    }
}

fn load_style_from_element(
    state: &mut ExcalidrawViewState,
    element: &Value,
    colors: &[Color32],
    fills: &[Color32],
) {
    let stroke = color(element, colors[0]);
    if let Some(index) = color_index(stroke, colors) {
        state.color = index;
        state.custom_stroke = None;
    } else {
        state.custom_stroke = Some(stroke);
    }
    if let Some(fill) = fill_color(element) {
        if let Some(index) = color_index(fill, fills) {
            state.fill = index + 1;
            state.custom_fill = None;
        } else {
            state.custom_fill = Some(fill);
        }
    } else {
        state.fill = 0;
        state.custom_fill = None;
    }
    state.width = number(element, "strokeWidth").max(0.01)
        * if element["type"] == "freedraw" {
            2.0
        } else {
            1.0
        };
    if element["type"] == "freedraw" {
        state.constant_stroke = element["strokeOptions"]["variability"] == "constant";
    }
    state.stroke_style = match element["strokeStyle"].as_str().unwrap_or("solid") {
        "dashed" => 1,
        "dotted" => 2,
        _ => 0,
    };
    state.fill_style = match element["fillStyle"].as_str().unwrap_or("solid") {
        "cross-hatch" => 1,
        "solid" => 2,
        _ => 0,
    };
    state.roughness = number(element, "roughness").round() as i64;
    if xelements::shape(element) || element["type"].as_str() == Some("line") {
        state.edges_round = !element["roundness"].is_null();
    }
    if element["type"].as_str() == Some("arrow") {
        state.arrow_type = xelements::arrow_type(element);
        state.curve = state.arrow_type == xelements::ArrowType::Curved;
    }
    if element["type"].as_str() == Some("arrow") {
        state.start_arrowhead = element["startArrowhead"]
            .as_str()
            .unwrap_or("none")
            .to_owned();
        state.end_arrowhead = element["endArrowhead"]
            .as_str()
            .unwrap_or("arrow")
            .to_owned();
    }
    if element["type"].as_str() == Some("text") {
        state.font_family = element["fontFamily"].as_i64().unwrap_or(5);
        state.font_size = element["fontSize"].as_f64().unwrap_or(20.0) as f32;
        state.text_align = element["textAlign"].as_str().unwrap_or("left").to_owned();
        state.text_vertical_align = element["verticalAlign"]
            .as_str()
            .unwrap_or("middle")
            .to_owned();
    }
    state.opacity = number(element, "opacity").clamp(0.0, 100.0);
}

fn sync_style_from_selection(
    state: &mut ExcalidrawViewState,
    elements: &[Value],
    colors: &[Color32],
    fills: &[Color32],
) {
    let ids = if state.text_position.is_some() {
        state.text_id.iter().cloned().collect::<Vec<_>>()
    } else {
        state.selected.clone()
    };
    if state.style_selection == ids {
        return;
    }
    if let Some(element) = elements.iter().find(|element| selected(element, &ids)) {
        load_style_from_element(state, element, colors, fills);
    }
    if let Some(label) = elements.iter().find(|element| {
        element["type"] == "text"
            && element["containerId"]
                .as_str()
                .is_some_and(|id| ids.iter().any(|selected| selected == id))
    }) {
        state.font_family = label["fontFamily"].as_i64().unwrap_or(5);
        state.font_size = label["fontSize"].as_f64().unwrap_or(20.0) as f32;
        state.text_align = label["textAlign"].as_str().unwrap_or("center").to_owned();
        state.text_vertical_align = label["verticalAlign"]
            .as_str()
            .unwrap_or("middle")
            .to_owned();
    }
    state.style_selection = ids;
}

fn set_state_arrow_type(state: &mut ExcalidrawViewState, arrow_type: xelements::ArrowType) {
    state.arrow_type = arrow_type;
    state.curve = arrow_type == xelements::ArrowType::Curved;
}

fn snap_point_to_grid(point: Pos2) -> Pos2 {
    egui_point(xgeometry::snap_to_grid(model_point(point), 20.0))
}

fn set_grid_mode(state: &mut ExcalidrawViewState, enabled: bool) {
    state.grid = enabled;
    if enabled {
        state.snap_objects = false;
    }
}

fn set_object_snap_mode(state: &mut ExcalidrawViewState, enabled: bool) {
    state.snap_objects = enabled;
    if enabled {
        state.grid = false;
    }
}

fn editing_action_available(state: &ExcalidrawViewState) -> bool {
    !state.view_mode
}

fn object_snap_action_available(state: &ExcalidrawViewState) -> bool {
    editing_action_available(state)
}

fn element_lock_action_available(state: &ExcalidrawViewState) -> bool {
    editing_action_available(state) && !state.selected.is_empty()
}

#[derive(Clone, Copy)]
struct FlipAction {
    label: &'static str,
    shortcut: &'static str,
    name: &'static str,
    key: Key,
    horizontal: bool,
}

const FLIPS: [FlipAction; 2] = [
    FlipAction {
        label: "Flip horizontally",
        shortcut: "Shift+H",
        name: "flip-horizontal",
        key: Key::H,
        horizontal: true,
    },
    FlipAction {
        label: "Flip vertically",
        shortcut: "Shift+V",
        name: "flip-vertical",
        key: Key::V,
        horizontal: false,
    },
];

fn element_flip_action_available(state: &ExcalidrawViewState, elements: &[Value]) -> bool {
    editing_action_available(state)
        && !state.selected.is_empty()
        && xelements::should_lock(elements, &state.selected)
}

fn flip_selection(
    ctx: &egui::Context,
    elements: &mut [Value],
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
    horizontal: bool,
) -> bool {
    mutate_selection(ctx, elements, drawing, state, |items, ids| {
        xelements::flip_elements(items, ids, horizontal)
    })
}

fn hyperlink_action_available(state: &ExcalidrawViewState) -> bool {
    editing_action_available(state) && state.selected.len() == 1
}

fn model_box(rect: Rect) -> xgeometry::Box2 {
    xgeometry::Box2::new(model_point(rect.min), model_point(rect.max))
}

fn snapped_selection_movement(
    baseline: &[Value],
    selected_ids: &[String],
    movement: Vec2,
    grid: bool,
    object_snap: bool,
    zoom: f32,
    shift: bool,
) -> (Vec2, Vec<(Pos2, Pos2)>) {
    let locked = axis_locked(movement, shift);
    let mut movement = locked;
    let mut guides = Vec::new();
    let Some(selected_bounds) = selection_bounds(baseline, selected_ids) else {
        return (movement, guides);
    };
    if grid {
        let desired = selected_bounds.min + movement;
        let snapped = snap_point_to_grid(desired);
        movement += snapped - desired;
    }
    let single_arrow = selected_ids.len() == 1
        && baseline.iter().any(|element| {
            element["id"].as_str() == selected_ids.first().map(String::as_str)
                && element["type"].as_str() == Some("arrow")
        });
    if object_snap && !single_arrow {
        let moving = Rect::from_min_max(
            selected_bounds.min + movement,
            selected_bounds.max + movement,
        );
        let targets: Vec<xgeometry::Box2> = baseline
            .iter()
            .filter(|element| visible(element) && !selected(element, selected_ids))
            .map(|element| model_box(bounds(element)))
            .collect();
        let (offset, raw_guides) =
            xgeometry::snap_box_offset(model_box(moving), &targets, 5.0 / zoom.max(0.1));
        movement += egui::vec2(offset.x, offset.y);
        guides = raw_guides
            .chunks_exact(2)
            .map(|pair| (egui_point(pair[0]), egui_point(pair[1])))
            .collect();
    }
    // Grid and object snapping may only adjust the axis being dragged.
    if shift {
        if locked.x == 0.0 {
            movement.x = 0.0;
            guides.retain(|(a, b)| a.y == b.y);
        }
        if locked.y == 0.0 {
            movement.y = 0.0;
            guides.retain(|(a, b)| a.x == b.x);
        }
    }
    (movement, guides)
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

fn group_member_selection(
    elements: &[Value],
    index: usize,
    editing_group: Option<&str>,
) -> Vec<String> {
    let element = &elements[index];
    let target = if element["type"].as_str() == Some("text") {
        element["containerId"].as_str().and_then(|container| {
            elements.iter().find(|candidate| {
                visible(candidate)
                    && candidate["id"].as_str() == Some(container)
                    && matches!(
                        candidate["type"].as_str(),
                        Some("rectangle" | "diamond" | "ellipse" | "stickynote" | "arrow")
                    )
            })
        })
    } else {
        None
    }
    .unwrap_or(element);
    let Some(id) = target["id"].as_str() else {
        return Vec::new();
    };
    let groups = target["groupIds"].as_array().cloned().unwrap_or_default();
    let outer = editing_group
        .and_then(|group| {
            groups
                .iter()
                .position(|value| value.as_str() == Some(group))
        })
        .unwrap_or(groups.len());
    if outer == 0 {
        return vec![id.to_owned()];
    }
    let group = &groups[outer - 1];
    elements
        .iter()
        .filter(|element| {
            visible(element)
                && element["groupIds"]
                    .as_array()
                    .is_some_and(|groups| groups.contains(group))
        })
        .filter_map(|element| element["id"].as_str().map(str::to_owned))
        .collect()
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

// Cut includes frame contents, while ordinary frame deletion leaves them on
// the board. Use the same selection expansion for keyboard and menu actions.
fn copy_selection(
    ctx: &egui::Context,
    elements: &mut Vec<Value>,
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
    cut: bool,
) -> bool {
    let ids = duplication_ids(elements, &state.selected);
    let Some(payload) = clipboard_payload(elements, &drawing.data["files"], &ids) else {
        return false;
    };
    ctx.copy_text(payload);
    if !cut {
        return false;
    }
    let before = snapshot(elements, drawing);
    elements.retain(|e| !selected(e, &ids));
    xbinding::drop_bindings_to(elements, &ids);
    state.selected.clear();
    state.point_edit = None;
    state.selected_points.clear();
    remember(state, before);
    true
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

fn text_layout(
    ctx: &egui::Context,
    element: &Value,
    text: &str,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let font = text_font(element, 1.0);
    let line_height = element["lineHeight"].as_f64().unwrap_or(1.25) as f32 * font.size;
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, Color32::BLACK, width);
    job.first_row_min_height = line_height;
    for section in &mut job.sections {
        section.format.line_height = Some(line_height);
    }
    ctx.fonts_mut(|fonts| fonts.layout_job(job))
}

fn update_text_metrics(ctx: &egui::Context, element: &mut Value) {
    let text = element["text"].as_str().unwrap_or("");
    let galley = text_layout(ctx, element, text, f32::INFINITY);
    element["width"] = json!(galley.size().x.max(4.0));
    let family = element["fontFamily"].as_i64().unwrap_or(5);
    let line = element["lineHeight"]
        .as_f64()
        .unwrap_or_else(|| xfonts::line_height(family));
    let height = element["fontSize"].as_f64().unwrap_or(20.) * line;
    element["height"] = json!(height * galley.rows.len().max(1) as f64);
}

fn wrap_text_for_width(ctx: &egui::Context, element: &Value, text: &str, width: f32) -> String {
    text_layout(ctx, element, text, width)
        .rows
        .iter()
        .map(|row| row.text().trim_end().to_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

// Excalidraw textElement.ts: five-pixel padding and inscribed text areas.
fn bound_text_area(kind: &str, bounds: Rect, font_size: f32) -> Rect {
    if kind == "arrow" {
        return Rect::from_center_size(
            bounds.center(),
            egui::vec2(
                (bounds.width() * 0.7).max(font_size * 11.0),
                bounds.height(),
            ),
        );
    }
    let factor = match kind {
        "ellipse" => std::f32::consts::FRAC_1_SQRT_2,
        "diamond" => 0.5,
        _ => 1.0,
    };
    let offset = bounds.size() * ((1.0 - factor) * 0.5) + Vec2::splat(5.0);
    let size = if factor == 1.0 {
        bounds.size()
    } else {
        egui::vec2(
            (bounds.width() * factor).round(),
            (bounds.height() * factor).round(),
        )
    } - Vec2::splat(10.0);
    Rect::from_min_size(bounds.min + offset, size.max(Vec2::splat(1.0)))
}

// Keep the wrapping width, but center the label halfway along the entire route.
fn label_bounds(element: &Value) -> Rect {
    let bounds = unrotated_bounds(element);
    if element["type"] != "arrow" {
        return bounds;
    }
    let points = linear_render_points(&linear_absolute_points(element), element);
    let center = xgeometry::path_metrics(&model_points(&points))
        .map_or(bounds.center(), |(point, _)| egui_point(point));
    Rect::from_center_size(transformed_point(element, center), bounds.size())
}

fn sync_container_texts(ctx: &egui::Context, elements: &mut [Value], before: &[Value]) -> bool {
    let containers: Vec<(String, String, Rect, f32)> = elements
        .iter()
        .filter(|element| visible(element))
        .filter(|element| {
            matches!(
                element["type"].as_str(),
                Some("rectangle" | "diamond" | "ellipse" | "stickynote" | "arrow")
            )
        })
        .filter_map(|element| {
            Some((
                element["id"].as_str()?.to_owned(),
                element["type"].as_str()?.to_owned(),
                label_bounds(element),
                element_angle(element),
            ))
        })
        .collect();
    let mut changed = false;
    for element in elements.iter_mut() {
        if !visible(element) || element["type"].as_str() != Some("text") {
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
        let old_text = before.iter().find(|old| old["id"] == element["id"]);
        let old_container = before
            .iter()
            .find(|old| old["id"].as_str() == Some(container_id));
        let text_changed = old_text.is_none_or(|old| {
            [
                "originalText",
                "text",
                "fontFamily",
                "fontSize",
                "textAlign",
                "verticalAlign",
            ]
            .iter()
            .any(|key| old[*key] != element[*key])
        });
        let resized = old_container.is_none_or(|old| {
            if old["type"] != container_type
                || old_text.is_some_and(|label| label["containerId"] != element["containerId"])
            {
                return true;
            }
            let previous = label_bounds(old);
            (previous.width() - container_bounds.width()).abs() > 0.01
                || (previous.height() - container_bounds.height()).abs() > 0.01
        });
        if !text_changed
            && !resized
            && old_container.is_some_and(|old| {
                label_bounds(old) == container_bounds && element_angle(old) == container_angle
            })
        {
            continue;
        }
        if !text_changed
            && !resized
            && let (Some(old_label), Some(old_box)) = (old_text, old_container)
        {
            let previous = label_bounds(old_box);
            let delta_angle = container_angle - element_angle(old_box);
            let label_center = rotate_point(
                unrotated_bounds(old_label).center(),
                previous.center(),
                delta_angle,
            ) + (container_bounds.center() - previous.center());
            element["x"] = json!(label_center.x - number(old_label, "width") / 2.0);
            element["y"] = json!(label_center.y - number(old_label, "height") / 2.0);
            element["angle"] = json!(normalized_angle(element_angle(old_label) + delta_angle));
            changed = true;
            continue;
        }
        if text_changed || resized {
            let wrap_width = bound_text_area(
                &container_type,
                container_bounds,
                number(element, "fontSize"),
            )
            .width();
            let original = element["originalText"]
                .as_str()
                .unwrap_or_else(|| element["text"].as_str().unwrap_or(""))
                .to_owned();
            let wrapped = wrap_text_for_width(ctx, element, &original, wrap_width);
            if element["text"].as_str() != Some(wrapped.as_str()) {
                element["text"] = json!(wrapped);
                changed = true;
            }
            let before_width = number(element, "width");
            let before_height = number(element, "height");
            update_text_metrics(ctx, element);
            if (number(element, "width") - before_width).abs() > 0.01
                || (number(element, "height") - before_height).abs() > 0.01
            {
                changed = true;
            }
        }
        if old_text.is_none() {
            element["textAlign"] = json!("center");
            element["verticalAlign"] = json!("middle");
        }
        let text_area = bound_text_area(
            &container_type,
            container_bounds,
            number(element, "fontSize"),
        );
        let center = text_area.center();
        let x = match element["textAlign"].as_str() {
            Some("left") => text_area.left(),
            Some("right") => text_area.right() - number(element, "width"),
            _ => center.x - number(element, "width") / 2.0,
        };
        let y = match element["verticalAlign"].as_str() {
            Some("top") => text_area.top(),
            Some("bottom") => text_area.bottom() - number(element, "height"),
            _ => center.y - number(element, "height") / 2.0,
        };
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
        if let Some(bound) = element
            .get_mut("boundElements")
            .and_then(Value::as_array_mut)
        {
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

fn eraser_target_ids(elements: &[Value], at: Pos2, zoom: f32) -> Vec<String> {
    let hit_ids: Vec<String> = elements
        .iter()
        .filter(|element| visible(element) && hit_in_frame(elements, element, at, zoom))
        .filter_map(|element| element["id"].as_str().map(str::to_owned))
        .collect();
    ids_with_group_members(elements, &hit_ids)
}

fn eraser_target_ids_along(elements: &[Value], from: Pos2, to: Pos2, zoom: f32) -> Vec<String> {
    let distance = from.distance(to);
    let step = (2.0 / zoom.max(0.1)).min(distance.max(1.0));
    let steps = (distance / step).ceil().max(1.0) as usize;
    let mut ids = Vec::new();
    for index in 0..=steps {
        let at = from + (to - from) * (index as f32 / steps as f32);
        for id in eraser_target_ids(elements, at, zoom) {
            if !ids.iter().any(|existing| existing == &id) {
                ids.push(id);
            }
        }
    }
    ids
}

fn apply_eraser_hit(
    eraser_ids: &mut Vec<String>,
    elements: &[Value],
    from: Pos2,
    to: Pos2,
    zoom: f32,
    unerase: bool,
) {
    for id in eraser_target_ids_along(elements, from, to, zoom) {
        if unerase {
            eraser_ids.retain(|existing| existing != &id);
        } else if !eraser_ids.iter().any(|existing| existing == &id) {
            eraser_ids.push(id);
        }
    }
}

fn duplication_ids(elements: &[Value], ids: &[String]) -> Vec<String> {
    let ids = xelements::selection_with_frame_children(elements, ids);
    let mut copied = deletion_ids(elements, &ids);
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

fn drag_copy_baseline(elements: &[Value], selected_ids: &[String]) -> Option<Vec<Value>> {
    let copy_ids = duplication_ids(elements, selected_ids);
    let mut copies: Vec<Value> = elements
        .iter()
        .filter(|element| selected(element, &copy_ids))
        .cloned()
        .collect();
    if copies.is_empty() {
        return None;
    }
    remap_copied_elements(&mut copies);
    let mut copies = copies.into_iter();
    let mut baseline = Vec::with_capacity(elements.len() + copy_ids.len());
    let mut originals = Vec::new();
    for element in elements {
        if selected(element, &copy_ids) {
            baseline.push(copies.next().expect("Each selected element has a copy"));
            originals.push(element.clone());
        } else {
            baseline.push(element.clone());
        }
    }
    baseline.extend(originals);
    Some(baseline)
}

fn duplicate_dragged_selection(
    elements: &mut Vec<Value>,
    drag: &mut Drag,
    selected_ids: &[String],
) {
    if let Some(baseline) = drag_copy_baseline(&drag.baseline, selected_ids) {
        *elements = baseline.clone();
        drag.baseline = baseline;
        drag.copied = true;
    }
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

fn point_handle(element: &Value, editing: bool, index: usize, count: usize) -> bool {
    index == 0
        || index + 1 == count
        || (editing && xelements::arrow_type(element) != xelements::ArrowType::Elbow)
}

// Painting and pointer dispatch must agree, including at low zoom.
fn segment_handle(
    element: &Value,
    points: &[xgeometry::Point],
    segment: usize,
    state: &ExcalidrawViewState,
) -> Option<Pos2> {
    let kind = xelements::arrow_type(element);
    let elbow = kind == xelements::ArrowType::Elbow;
    if !elbow
        && points.len() > 2
        && state.point_edit.as_deref() != element["id"].as_str()
        && !element["boundElements"]
            .as_array()
            .is_some_and(|items| items.iter().any(|entry| entry["type"] == "text"))
    {
        return None;
    }
    let (mid, length) =
        xgeometry::segment_metrics(points, segment, kind == xelements::ArrowType::Curved)?;
    let minimum = if elbow { 5.0 } else { 40.0 };
    (length * state.zoom >= minimum).then(|| transformed_point(element, egui_point(mid)))
}

fn hit_linear_control(
    elements: &[Value],
    state: &ExcalidrawViewState,
    at: Pos2,
) -> Option<(String, usize)> {
    if state.selected.len() != 1 {
        return None;
    }
    let tolerance = 11.0 / state.zoom;
    for element in elements.iter().rev() {
        if !matches!(element["type"].as_str(), Some("line" | "arrow")) || !visible(element) {
            continue;
        }
        let id = element["id"].as_str()?;
        let editing = state.point_edit.as_deref() == Some(id);
        let selected_element = selected(element, &state.selected);
        if element["locked"] == true || (!editing && !selected_element) {
            continue;
        }
        let points = linear_absolute_points(element);
        for (index, point) in points.iter().enumerate().rev() {
            if point_handle(element, editing, index, points.len())
                && transformed_point(element, *point).distance(at) < tolerance
            {
                return Some((id.to_owned(), index));
            }
        }
    }
    None
}

fn hit_segment_handle(
    elements: &[Value],
    state: &ExcalidrawViewState,
    at: Pos2,
    elbow: bool,
) -> Option<(String, usize)> {
    if state.selected.len() != 1 {
        return None;
    }
    for element in elements.iter().rev() {
        if !matches!(element["type"].as_str(), Some("line" | "arrow"))
            || !selected(element, &state.selected)
            || element["locked"] == true
            || (xelements::arrow_type(element) == xelements::ArrowType::Elbow) != elbow
        {
            continue;
        }
        let mut points = linear_absolute_points(element);
        if elbow {
            points = linear_render_points(&points, element);
        }
        let model = model_points(&points);
        for segment in 0..model.len().saturating_sub(1) {
            if let Some(mid) = segment_handle(element, &model, segment, state)
                && mid.distance(at) * state.zoom < 11.0
            {
                return Some((element["id"].as_str()?.to_owned(), segment));
            }
        }
    }
    None
}

fn normalize_elbow_points(element: &mut Value) {
    if xelements::arrow_type(element) != xelements::ArrowType::Elbow {
        return;
    }
    let logical = linear_absolute_points(element);
    let routed = linear_render_points(&logical, element);
    let unchanged = logical.len() == routed.len()
        && logical
            .iter()
            .zip(&routed)
            .all(|(a, b)| a.distance(*b) <= f32::EPSILON);
    if !unchanged {
        write_linear_points(element, routed);
    }
}

fn move_elbow_segment(element: &mut Value, segment: usize, delta: Vec2) {
    let mut points = linear_absolute_points(element);
    if segment + 1 >= points.len() {
        return;
    }
    let start = points[segment];
    let end = points[segment + 1];
    if (end.x - start.x).abs() >= (end.y - start.y).abs() {
        points[segment].y += delta.y;
        points[segment + 1].y += delta.y;
    } else {
        points[segment].x += delta.x;
        points[segment + 1].x += delta.x;
    }
    write_linear_points(element, points);
}

fn move_linear_control(element: &mut Value, index: usize, at: Pos2, lock: bool) {
    let mut points = linear_absolute_points(element);
    if index >= points.len() || points.len() < 2 {
        return;
    }
    let mut target = at;
    if lock && xelements::arrow_type(element) != xelements::ArrowType::Elbow {
        let pivot = points[if index == 0 { 1 } else { index - 1 }];
        target = constraints::linear(
            transformed_point(element, pivot),
            at,
            Some(transformed_point(element, points[index])),
        );
    }
    points[index] = rotate_point(target, rotation_center(element), -element_angle(element));
    if element["polygon"] == true && (index == 0 || index + 1 == points.len()) {
        points[0] = points[index];
        *points.last_mut().unwrap() = points[0];
    }
    write_linear_points(element, points);
}

fn insert_linear_midpoint(element: &mut Value, segment: usize) -> Option<usize> {
    let absolute = linear_absolute_points(element);
    let model: Vec<xgeometry::Point> = model_points(&absolute);
    let curved = xelements::arrow_type(element) == xelements::ArrowType::Curved;
    let (inserted, index) = xgeometry::insert_midpoint(&model, segment, curved)?;
    write_linear_points(element, inserted.into_iter().map(egui_point).collect());
    Some(index)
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
    // Keep stationary vertices fixed when the edit changes the rotation pivot.
    let center = first + bounds.size() * 0.5;
    let origin = if element_angle(element) == 0.0 {
        first
    } else {
        first + (transformed_point(element, center) - center)
    };
    element["x"] = json!(origin.x);
    element["y"] = json!(origin.y);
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

fn push_linear_draft_point(draft: &mut LinearDraft, point: Pos2, zoom: f32) {
    if draft
        .points
        .last()
        .is_none_or(|last| last.distance(point) > 1.0 / zoom)
    {
        draft.points.push(point);
    }
}

fn linear_draft_element(
    draft: &LinearDraft,
    points: Vec<Pos2>,
    state: &ExcalidrawViewState,
    stroke_width: f32,
) -> Value {
    let kind = if draft.arrow { "arrow" } else { "line" };
    let mut element = new_element(kind, points[0], draft.color, stroke_width);
    element["seed"] = json!(draft.seed);
    apply_style_controls(
        &mut element,
        &StyleControls::from_state(state),
        draft.color,
        None,
    );
    write_linear_points(&mut element, points);
    element
}

// Only move an endpoint close to a side. Interior starts must stay put.
fn arrow_tip(elements: &[Value], at: Pos2, zoom: f32, snap: bool) -> Pos2 {
    let radius = 8.0 / zoom.max(0.1);
    for target in elements
        .iter()
        .rev()
        .filter(|e| visible(e) && xelements::bindable_container(e))
    {
        let b = unrotated_bounds(target);
        let c = b.center();
        let p = rotate_point(at, c, -element_angle(target));
        let gap = 5.0 + number(target, "strokeWidth") * 0.5;
        let delta = p - c;
        let mut tip = p;
        if (delta.x.abs() - b.width() * 0.5).abs() <= radius && p.y >= b.top() && p.y <= b.bottom()
        {
            if snap && delta.y.abs() <= radius {
                tip.y = c.y;
            } else if matches!(target["type"].as_str(), Some("ellipse" | "diamond")) {
                continue;
            }
            tip.x = c.x + (b.width() * 0.5 + gap).copysign(delta.x);
        } else if (delta.y.abs() - b.height() * 0.5).abs() <= radius
            && p.x >= b.left()
            && p.x <= b.right()
        {
            if snap && delta.x.abs() <= radius {
                tip.x = c.x;
            } else if matches!(target["type"].as_str(), Some("ellipse" | "diamond")) {
                continue;
            }
            tip.y = c.y + (b.height() * 0.5 + gap).copysign(delta.y);
        } else {
            continue;
        }
        return rotate_point(tip, c, element_angle(target));
    }
    at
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
    let mut element = linear_draft_element(&draft, draft.points.clone(), state, stroke_width);
    if !draft.arrow
        && draft.points.len() >= 4
        && draft.points[0].distance(*draft.points.last().unwrap()) * state.zoom <= 8.
    {
        ink::polygon(&mut element, true);
    }
    let id = element["id"].as_str().unwrap_or_default().to_owned();
    elements.push(element);
    if draft.arrow && state.arrow_binding {
        xbinding::bind_arrow_endpoints(elements, &id, (8.0 / state.zoom.max(0.1)).max(8.0));
    }
    state.selected = if state.tool_locked {
        Vec::new()
    } else {
        vec![id]
    };
    remember(state, snapshot(&before, drawing));
    if !state.tool_locked {
        state.tool = Tool::Select;
    }
    true
}

fn clear_canvas(
    elements: &mut [Value],
    drawing: &mut Drawing,
    state: &mut ExcalidrawViewState,
) -> bool {
    let has_files = drawing.data["files"]
        .as_object()
        .is_some_and(|files| !files.is_empty());
    if elements.is_empty() && !has_files {
        return false;
    }
    for element in elements.iter_mut() {
        element["isDeleted"] = json!(true);
    }
    drawing.data["files"] = json!({});
    state.selected.clear();
    state.editing_group = None;
    state.point_edit = None;
    state.selected_points.clear();
    state.linear_draft = None;
    state.flow = None;
    state.text_position = None;
    state.text_id = None;
    state.text_container = None;
    state.link_edit = None;
    state.link_text.clear();
    state.text.clear();
    state.style_selection.clear();
    state.last_click = None;
    state.drag = None;
    state.color = 0;
    state.fill = 0;
    state.custom_stroke = None;
    state.custom_fill = None;
    state.width = 2.0;
    state.constant_stroke = true;
    state.stroke_style = 0;
    state.fill_style = 2;
    state.roughness = 1;
    state.edges_round = true;
    state.curve = true;
    state.arrow_type = xelements::ArrowType::Curved;
    state.start_arrowhead = "none".into();
    state.end_arrowhead = "arrow".into();
    state.font_family = 5;
    state.font_size = 20.0;
    state.text_align = "left".into();
    state.text_vertical_align = "middle".into();
    state.opacity = 100.0;
    state.snap_objects = false;
    state.minimap = false;
    state.arrow_binding = true;
    state.snap_midpoints = true;
    state.zen_mode = false;
    state.view_mode = false;
    state.canvas_dark = false;
    state.canvas_background = 0;
    state.help_open = false;
    state.menu_open = false;
    state.extras_open = false;
    state.confirm_clear = false;
    state.confirm_clear_focus = false;
    state.guides.clear();
    state.zoom = 1.0;
    state.pan = Vec2::ZERO;
    if state.tool == Tool::Image {
        state.tool = Tool::Select;
    }
    true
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
        for key in ["containerId", "frameId"] {
            if let Some(old) = element[key].as_str().map(str::to_owned) {
                element[key] = ids.get(&old).map(|id| json!(id)).unwrap_or(Value::Null);
            }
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
                let new_id = if target.get(id).is_some_and(|existing| existing != file) {
                    format!("{:016x}{:016x}", fastrand::u64(..), fastrand::u64(..))
                } else {
                    id.clone()
                };
                let mut file = file.clone();
                if new_id != *id {
                    for element in &mut copies {
                        if element["fileId"].as_str() == Some(id) {
                            element["fileId"] = json!(new_id);
                        }
                    }
                    if file.is_object() {
                        file["id"] = json!(new_id);
                    }
                }
                target.insert(new_id, file);
            }
        }
    }
    elements.extend(copies);
    state.selected = selected_ids;
    remember(state, before);
    true
}

fn insert_pasted_text(
    ctx: &egui::Context,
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
    element["fontSize"] = json!(state.font_size);
    element["fontFamily"] = json!(state.font_family);
    element["lineHeight"] = json!(xfonts::line_height(state.font_family));
    update_text_metrics(ctx, &mut element);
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
        files: drawing.data.get("files").cloned(),
        app_state: drawing.data.get("appState").cloned(),
    }
}
fn remember(state: &mut ExcalidrawViewState, before: Snapshot) {
    state.undo.push(before);
    state.redo.clear();
}
fn finish_text(
    ctx: &egui::Context,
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
    if let Some(index) = existing
        && elements[index]["originalText"]
            .as_str()
            .or_else(|| elements[index]["text"].as_str())
            == Some(state.text.as_str())
    {
        state.text.clear();
        return false;
    }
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
        e["fontSize"] = json!(state.font_size);
        e["fontFamily"] = json!(state.font_family);
        e["lineHeight"] = json!(xfonts::line_height(state.font_family));
        if let Some(container_id) = text_container {
            e["containerId"] = json!(container_id);
        }
    }
    if existing.is_some() && e["containerId"].is_null() {
        labels::fit(ctx, &mut e);
    } else {
        update_text_metrics(ctx, &mut e);
    }
    if text_id.is_none()
        && elements
            .iter()
            .any(|note| note["type"] == "stickynote" && note["id"] == e["containerId"])
    {
        e["baseFontSize"] = e["fontSize"].clone();
    }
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
    sync_container_texts(ctx, elements, &before.elements);
    state.selected = elements
        .iter()
        .position(|element| element["id"].as_str() == Some(id.as_str()))
        .map(|index| group_member_selection(elements, index, state.editing_group.as_deref()))
        .unwrap_or_else(|| vec![id]);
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
fn insert_image_file(
    elements: &mut Vec<Value>,
    drawing: &mut Drawing,
    state: &mut ExcalidrawViewState,
    path: &Path,
    center: Pos2,
) -> Result<(), String> {
    let bytes =
        std::fs::read(path).map_err(|error| format!("Cannot read {}: {error}", path.display()))?;
    let image = image::load_from_memory(&bytes)
        .map_err(|error| format!("Cannot decode {}: {error}", path.display()))?
        .to_rgba8();
    let (width, height) = image.dimensions();
    let color_image =
        egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], image.as_raw());
    insert_pasted_image(elements, drawing, state, &color_image, center)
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
            element["fontFamily"] = json!(5);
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
            element["name"] = json!("Frame");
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
    let cycle = dash + gap;
    let mut phase = 0.0_f32;
    for pair in points.windows(2) {
        let delta = pair[1] - pair[0];
        let length = delta.length();
        if length <= f32::EPSILON {
            continue;
        }
        let direction = delta / length;
        let mut at = 0.0;
        while at < length {
            let drawing = phase < dash;
            let remaining = if drawing { dash - phase } else { cycle - phase };
            let advance = remaining.min(length - at);
            if drawing {
                painter.line_segment(
                    [
                        pair[0] + direction * at,
                        pair[0] + direction * (at + advance),
                    ],
                    stroke,
                );
            }
            at += advance;
            phase += advance;
            if phase >= cycle - 0.0001 {
                phase = 0.0;
            } else if (phase - dash).abs() < 0.0001 {
                phase = dash;
            }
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

fn roughness_scale(element: &Value) -> f32 {
    match number(element, "roughness").round() as i64 {
        0 => 0.0,
        2 => 1.75,
        _ => 1.0,
    }
}

fn rough_pass_count(element: &Value) -> usize {
    match number(element, "roughness").round() as i64 {
        0 => 1,
        2 => 3,
        _ => 2,
    }
}

fn rough_amplitude(zoom: f32, scale: f32) -> f32 {
    (2.0 * zoom * scale).clamp(0.0, 5.0)
}

fn smooth_noise(seed: u64, sample: usize, salt: u64) -> f32 {
    let at = sample as f32;
    let first = noise_unit(seed, salt) * std::f32::consts::TAU;
    let second = noise_unit(seed, salt + 101) * std::f32::consts::TAU;
    0.68 * (at * 0.45 + first).sin() + 0.32 * (at * 0.17 + second).sin()
}

fn smooth_noise_vec(seed: u64, sample: usize) -> Vec2 {
    egui::vec2(
        smooth_noise(seed, sample, 3),
        smooth_noise(seed, sample, 17),
    )
}

fn rough_open_path(points: &[Pos2], seed: u64, pass: u64, zoom: f32, element: &Value) -> Vec<Pos2> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let seed = pass_seed(seed, pass);
    let amplitude = rough_amplitude(zoom, roughness_scale(element));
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

fn rough_closed_path(
    points: &[Pos2],
    seed: u64,
    pass: u64,
    zoom: f32,
    element: &Value,
) -> Vec<Pos2> {
    if points.len() < 3 {
        return rough_open_path(points, seed, pass, zoom, element);
    }
    let seed = pass_seed(seed, pass);
    let amplitude = rough_amplitude(zoom, roughness_scale(element));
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

fn third_pass(stroke: Stroke) -> Stroke {
    Stroke::new(
        (stroke.width * 0.55).max(1.0),
        stroke.color.gamma_multiply(0.34),
    )
}

fn paint_styled_path(
    painter: &egui::Painter,
    points: Vec<Pos2>,
    stroke: Stroke,
    element: &Value,
    zoom: f32,
) {
    if points.len() < 2 {
        return;
    }
    match element["strokeStyle"].as_str().unwrap_or("solid") {
        "dashed" => {
            dash_polyline(
                painter,
                &points,
                stroke,
                8.0 * zoom,
                8.0 * zoom + stroke.width,
            );
        }
        "dotted" => {
            dash_polyline(
                painter,
                &points,
                stroke,
                1.5 * zoom,
                6.0 * zoom + stroke.width,
            );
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
    if hand_drawn {
        let seed = element_seed(element);
        let passes = rough_pass_count(element);
        for pass in 0..passes {
            let pass_stroke = match pass {
                0 => stroke,
                1 => second_pass(stroke),
                _ => third_pass(stroke),
            };
            let rough = rough_open_path(&points, seed, pass as u64, zoom, element);
            if solid {
                painter.line(rough, pass_stroke);
            } else {
                paint_styled_path(painter, rough, pass_stroke, element, zoom);
            }
        }
    } else {
        paint_styled_path(painter, points, stroke, element, zoom);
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
    let solid = element["strokeStyle"].as_str().unwrap_or("solid") == "solid";
    for pass in 0..rough_pass_count(element) {
        let pass_stroke = match pass {
            0 => stroke,
            1 => second_pass(stroke),
            _ => third_pass(stroke),
        };
        let rough = rough_closed_path(points, seed, pass as u64, zoom, element);
        if solid {
            painter.line(rough, pass_stroke);
        } else {
            paint_styled_path(painter, rough, pass_stroke, element, zoom);
        }
    }
}

/// Upstream `getArrowheadSize` in element units: the head's reach along the line.
pub(super) struct ArrowheadScale {
    pub(super) zoom: f32,
    pub(super) size: Option<f32>,
}

fn paint_arrowhead(
    painter: &egui::Painter,
    tip: Pos2,
    before: Pos2,
    kind: Option<&str>,
    stroke: Stroke,
    rough: Option<(u64, f32)>,
    scale: ArrowheadScale,
) {
    let ArrowheadScale { zoom, size } = scale;
    let Some(kind) = xelements::normalized_arrowhead(kind) else {
        return;
    };
    let direction = tip - before;
    if direction.length_sq() <= f32::EPSILON {
        return;
    }
    let direction = direction.normalized();
    let side = egui::vec2(-direction.y, direction.x);
    let size = size.unwrap_or_else(|| rustidian::excalidraw::arrowheads::base_size(kind)) * zoom;
    let angle = rustidian::excalidraw::arrowheads::angle(kind, size / zoom.max(f32::EPSILON));
    // The perpendicular half-span is the rotation's sine component, so a bar's
    // 90 degrees spans exactly its size instead of blowing up the tangent.
    let half = size * angle.sin();
    // Hand-drawn arrowheads are irregular mostly at their vertices: displace
    // the control points once so every segment of the head stays connected.
    let nudge = |p: Pos2, sample: usize| -> Pos2 {
        match rough {
            Some((seed, amplitude)) => p + smooth_noise_vec(seed, sample) * amplitude,
            None => p,
        }
    };
    let tip = nudge(tip, 0);
    let back = nudge(tip - direction * size, 1);
    // Wings are the back point rotated around the tip, the upstream geometry;
    // rotating pulls them slightly toward the tip instead of sliding sideways.
    let left = nudge(rotate_point(back, tip, -angle), 2);
    let right = nudge(rotate_point(back, tip, angle), 3);
    let triangle = |fill: Option<Color32>| {
        if let Some(fill) = fill {
            painter.add(egui::Shape::convex_polygon(
                vec![tip, left, right],
                fill,
                Stroke::NONE,
            ));
        } else {
            painter.line(vec![left, tip, right, left], stroke);
        }
    };
    match kind {
        "bar" => {
            painter.line_segment([tip + side * half, tip - side * half], stroke);
        }
        "dot" | "circle" => {
            painter.circle_filled(
                tip,
                (size + stroke.width - 2.0 * zoom).max(0.0) * 0.5,
                stroke.color,
            );
        }
        "circle_outline" => {
            painter.circle_stroke(
                tip,
                (size + stroke.width - 2.0 * zoom).max(0.0) * 0.5,
                stroke,
            );
        }
        "triangle" => triangle(Some(stroke.color)),
        "triangle_outline" => triangle(None),
        "diamond" | "diamond_outline" => {
            let opposite = tip - direction * size * 2.0;
            let points = vec![tip, left, opposite, right];
            if kind == "diamond" {
                painter.add(egui::Shape::convex_polygon(
                    points,
                    stroke.color,
                    Stroke::NONE,
                ));
            } else {
                painter.line(points.into_iter().chain([tip]).collect(), stroke);
            }
        }
        "crowfoot_one" => {
            painter.line_segment([back, tip], stroke);
            painter.line_segment([back + side * half, back - side * half], stroke);
        }
        "crowfoot_many" => {
            painter.line_segment([back, tip], stroke);
            painter.line_segment([back + side * half, tip], stroke);
            painter.line_segment([back - side * half, tip], stroke);
        }
        "crowfoot_one_or_many" => {
            let bar = tip - direction * size * 0.82;
            painter.line_segment([bar + side * half, bar - side * half], stroke);
            painter.line_segment([back + side * half, tip], stroke);
            painter.line_segment([back - side * half, tip], stroke);
        }
        _ => {
            painter.line(vec![left, tip, right], stroke);
        }
    }
}

fn text_font(element: &Value, zoom: f32) -> egui::FontId {
    let size = element["fontSize"].as_f64().unwrap_or(20.0) as f32 * zoom;
    egui::FontId::new(
        size,
        egui::FontFamily::Name(rustidian::excalidraw::fonts::face(element).name.into()),
    )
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

fn paint_hatch_fill(painter: &egui::Painter, polygon: &[Pos2], color: Color32, cross: bool) {
    if polygon.len() < 3 {
        return;
    }
    let mut bounds = Rect::NOTHING;
    for point in polygon {
        bounds.extend_with(*point);
    }
    if !bounds.is_finite() {
        return;
    }
    let polygon_model = model_points(polygon);
    let stroke = Stroke::new(1.0, color);
    let spacing = 9.0;
    let height = bounds.height().max(1.0);
    let width = bounds.width().max(1.0);
    let mut x = bounds.left() - height - width;
    while x < bounds.right() + height {
        for reverse in [false, true] {
            if reverse && !cross {
                continue;
            }
            let a = egui::pos2(
                x,
                if reverse {
                    bounds.top()
                } else {
                    bounds.bottom()
                },
            );
            let b = egui::pos2(
                x + height,
                if reverse {
                    bounds.bottom()
                } else {
                    bounds.top()
                },
            );
            if let Some((start, end)) =
                xgeometry::clip_segment_to_polygon(model_point(a), model_point(b), &polygon_model)
            {
                // Hachure strokes in a hand-drawn fill are never machine-even: each
                // line is nudged a little and overshoots the outline slightly.
                let line_seed = (x * 97.0) as i64 as u64;
                let jitter = noise_unit(line_seed, 7) * 1.4;
                let overshoot = 1.2 + noise_unit(line_seed, 13).abs() * 1.6;
                let dx = end.x - start.x;
                let dy = end.y - start.y;
                let length = (dx * dx + dy * dy).sqrt().max(1.0);
                let (ux, uy) = (dx / length, dy / length);
                let (px, py) = (-uy, ux);
                let start_out = egui::pos2(
                    start.x - ux * overshoot + px * jitter,
                    start.y - uy * overshoot + py * jitter,
                );
                let end_out = egui::pos2(
                    end.x + ux * overshoot + px * jitter,
                    end.y + uy * overshoot + py * jitter,
                );
                painter.line_segment([start_out, end_out], stroke);
            }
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

fn paint_shape_fill(
    painter: &egui::Painter,
    points: &[Pos2],
    fill: Option<Color32>,
    fill_style: &str,
) {
    let Some(fill) = fill else { return };
    if matches!(fill_style, "hachure" | "cross-hatch") {
        paint_hatch_fill(painter, points, fill, fill_style == "cross-hatch");
    } else {
        painter.add(egui::Shape::convex_polygon(
            points.to_vec(),
            fill,
            Stroke::NONE,
        ));
    }
}

#[path = "excalidraw_ui/contours.rs"]
mod contours;

fn paint_freehand(painter: &egui::Painter, points: &[Pos2], color: Color32, id: &str) {
    let mut batch = contours::Batch::default();
    batch.push(painter, points, color, id, true);
    batch.finish();
}

fn paint(ui: &egui::Ui, rect: Rect, state: &ExcalidrawViewState, element: &Value, files: &Value) {
    let mut batch = contours::Batch::default();
    paint_element(ui, rect, state, element, files, &mut batch);
    batch.finish();
}

fn paint_element(
    ui: &egui::Ui,
    rect: Rect,
    state: &ExcalidrawViewState,
    element: &Value,
    files: &Value,
    batch: &mut contours::Batch,
) {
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
        "rectangle" | "stickynote" => {
            let note = element["type"] == "stickynote";
            let rounding = if element["roundness"].is_null() {
                0.0
            } else {
                (size.x.abs().min(size.y.abs()) * 0.16).min(if note { 10. } else { 18. })
            };
            let outline_local = rounded_rectangle_points(origin, size, rounding);
            let outline: Vec<Pos2> = outline_local
                .into_iter()
                .map(|p| screen_element_point(element, p, rect, state))
                .collect();
            paint_shape_fill(
                painter,
                &outline,
                fill,
                element["fillStyle"].as_str().unwrap_or("solid"),
            );
            if note {
                if let Some(date) = xelements::note_date(element) {
                    painter.text(
                        screen_element_point(
                            element,
                            origin + size - Vec2::splat(14.),
                            rect,
                            state,
                        ),
                        egui::Align2::RIGHT_BOTTOM,
                        date,
                        egui::FontId::proportional(12. * state.zoom),
                        stroke.color,
                    );
                }
            } else {
                paint_rough_outline(painter, &outline, stroke, element, state.zoom);
            }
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
            paint_shape_fill(
                painter,
                &points,
                fill,
                element["fillStyle"].as_str().unwrap_or("solid"),
            );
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
            paint_shape_fill(
                painter,
                &points,
                fill,
                element["fillStyle"].as_str().unwrap_or("solid"),
            );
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
                let [sx, sy] = xelements::image_scale(element);
                if sx < 0.0 {
                    std::mem::swap(&mut uv.min.x, &mut uv.max.x);
                }
                if sy < 0.0 {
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
        "freedraw" => {
            if fill.is_some() && xelements::closed_path(element) {
                let loop_points = linear_absolute_points(element)
                    .into_iter()
                    .map(|p| screen_element_point(element, p, rect, state))
                    .collect::<Vec<_>>();
                ink::background(batch, painter, element, &loop_points, fill);
            }
            let points: Vec<Pos2> = rustidian::excalidraw::freehand::outline(element)
                .iter()
                .map(|p| screen_element_point(element, origin + egui::vec2(p.x, p.y), rect, state))
                .collect();
            batch.push(
                painter,
                &points,
                stroke.color,
                element["id"].as_str().unwrap_or("draft"),
                true,
            );
        }
        "line" | "arrow" => {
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
            let control_points = points.clone();
            let curved = matches!(element["type"].as_str(), Some("line" | "arrow"))
                && !element["roundness"].is_null()
                && !element["elbowed"].as_bool().unwrap_or(false);
            let mut points = linear_render_points(&points, element);
            if element["elbowed"].as_bool().unwrap_or(false) {
                points = egui_points(&xgeometry::rounded_orthogonal(
                    &model_points(&points),
                    16.0 * state.zoom,
                ));
            }
            if points.len() >= 2 {
                ink::background(batch, painter, element, &points, fill);
                if element["polygon"] == true && stroke.color == Color32::TRANSPARENT {
                    return;
                }
                if curved {
                    let size = number(element, "width").max(number(element, "height"));
                    let roughness = number(element, "roughness");
                    let roughness = if size >= 50.0 {
                        roughness
                    } else {
                        (roughness / if size < 10.0 { 3.0 } else { 2.0 }).min(2.5)
                    };
                    let solid = element["strokeStyle"].as_str().unwrap_or("solid") == "solid";
                    for overlay in [false, true].into_iter().take(if solid { 2 } else { 1 }) {
                        let path = xgeometry::rough_curve(
                            &model_points(&control_points),
                            roughness,
                            element_seed(element) as u32,
                            state.zoom,
                            overlay,
                        );
                        paint_styled_path(painter, egui_points(&path), stroke, element, state.zoom);
                    }
                } else {
                    paint_polyline(painter, points.clone(), stroke, element, state.zoom);
                }
                if element["type"] == "arrow" {
                    let end_kind = element["endArrowhead"].as_str().or(Some("arrow"));
                    let head_amplitude =
                        rough_amplitude(state.zoom, roughness_scale(element)) * 0.5;
                    let seed = element_seed(element);
                    paint_arrowhead(
                        painter,
                        points[points.len() - 1],
                        points[points.len() - 2],
                        end_kind,
                        stroke,
                        Some((pass_seed(seed, 101), head_amplitude)),
                        ArrowheadScale {
                            zoom: state.zoom,
                            size: Some(rustidian::excalidraw::arrowheads::size(
                                element,
                                end_kind.unwrap_or("arrow"),
                                true,
                            )),
                        },
                    );
                    paint_arrowhead(
                        painter,
                        points[0],
                        points[1],
                        element["startArrowhead"].as_str(),
                        stroke,
                        Some((pass_seed(seed, 202), head_amplitude)),
                        ArrowheadScale {
                            zoom: state.zoom,
                            size: Some(rustidian::excalidraw::arrowheads::size(
                                element,
                                element["startArrowhead"].as_str().unwrap_or("none"),
                                false,
                            )),
                        },
                    );
                }
            }
        }
        "text" => {
            let font = text_font(element, state.zoom);
            let text_color = stroke.color;
            let text = element["text"].as_str().unwrap_or("").to_owned();
            let bound = !element["containerId"].is_null();
            let horizontal =
                element["textAlign"]
                    .as_str()
                    .unwrap_or(if bound { "center" } else { "left" });
            let mut job =
                egui::text::LayoutJob::simple(text, font.clone(), text_color, f32::INFINITY);
            job.halign = match horizontal {
                "center" => egui::Align::Center,
                "right" => egui::Align::Max,
                _ => egui::Align::Min,
            };
            for section in &mut job.sections {
                section.format.line_height =
                    Some(font.size * element["lineHeight"].as_f64().unwrap_or(1.25) as f32);
            }
            let galley = painter.layout_job(job);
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
            let pos = center - galley_size / 2.0 - galley.rect.min.to_vec2();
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
                chrome::selected_fill(ui.visuals().dark_mode)
            } else {
                chrome::hover_fill(ui.visuals().dark_mode)
            },
        );
    }
    let color = ui.visuals().text_color();
    let stroke = Stroke::new(1.5, color);
    let p = |x: f32, y: f32| rect.center() + egui::vec2(x - 15.0, y - 15.0) * (space::ICON / 20.0);
    let artwork = match tool {
        Tool::Select => "select",
        Tool::Freedraw => "freedraw",
        Tool::Eraser => "eraser",
        Tool::Arrow => "arrow-straight",
        Tool::Hand => "hand",
        Tool::Rect => "rectangle",
        Tool::Diamond => "diamond",
        Tool::Ellipse => "ellipse",
        Tool::Line => "line",
        Tool::Text => "text",
        Tool::Sticky => "stickynote",
        Tool::Lasso => "lasso",
        Tool::Bucket => "bucket",
        Tool::Recognize => "draw-to-shape",
        Tool::Image => "image",
        Tool::Frame => "frame",
        Tool::Laser => "laser",
    };
    if !icons::paint(ui, artwork, rect, color) {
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
            Tool::Sticky | Tool::Lasso | Tool::Bucket | Tool::Recognize => {}
            Tool::Text => {
                painter.line_segment([p(7., 23.), p(14., 6.)], stroke);
                painter.line_segment([p(14., 6.), p(21., 23.)], stroke);
                painter.line_segment([p(10., 17.), p(18., 17.)], stroke);
            }
            Tool::Image => {
                painter.rect_stroke(
                    Rect::from_min_max(p(6., 7.), p(24., 22.)),
                    2,
                    stroke,
                    egui::StrokeKind::Middle,
                );
                painter.circle_stroke(p(11., 12.), 1.8 * space::ICON / 20.0, stroke);
                painter.line_segment([p(7., 21.), p(13., 15.)], stroke);
                painter.line_segment([p(13., 15.), p(17., 19.)], stroke);
                painter.line_segment([p(17., 19.), p(23., 12.)], stroke);
            }
            Tool::Frame => {
                painter.rect_stroke(
                    Rect::from_min_max(p(6., 9.), p(24., 23.)),
                    1,
                    stroke,
                    egui::StrokeKind::Middle,
                );
                painter.line_segment([p(6., 9.), p(6., 5.)], stroke);
                painter.line_segment([p(6., 5.), p(20., 5.)], stroke);
            }
            Tool::Laser => {
                painter.circle_filled(p(8., 22.), 2.0 * space::ICON / 20.0, color);
                painter.line_segment([p(10., 20.), p(23., 7.)], stroke);
                painter.circle_stroke(p(23., 7.), 2.2 * space::ICON / 20.0, stroke);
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
        Tool::Sticky => "stickynote",
        Tool::Lasso => "lasso",
        Tool::Bucket => "bucket",
        Tool::Recognize => "draw-to-shape",
        Tool::Image => "image",
        Tool::Eraser => "eraser",
        Tool::Frame => "frame",
        Tool::Laser => "laser",
    };
    crate::ui_probe::record(ui.ctx(), format!("drawing-tool:{name}"), rect);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), active, tip)
    });
    response.on_hover_text(tip).clicked()
}

fn rgb01(color: Color32) -> [f32; 3] {
    [
        color.r() as f32 / 255.0,
        color.g() as f32 / 255.0,
        color.b() as f32 / 255.0,
    ]
}

fn color_from_rgb01(rgb: [f32; 3]) -> Color32 {
    Color32::from_rgb(
        (rgb[0] * 255.0).round() as u8,
        (rgb[1] * 255.0).round() as u8,
        (rgb[2] * 255.0).round() as u8,
    )
}

fn compact_color_edit_button_rgb(ui: &mut egui::Ui, rgb: &mut [f32; 3]) -> egui::Response {
    let interact_size = ui.spacing().interact_size;
    ui.spacing_mut().interact_size = Vec2::splat(space::CONTROL_SM);
    let response = ui.color_edit_button_rgb(rgb);
    ui.spacing_mut().interact_size = interact_size;
    response
}

fn delete_selection(
    elements: &mut Vec<Value>,
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
) -> bool {
    if state.selected.is_empty() {
        return false;
    }
    let before = elements.clone();
    let removal = deletion_ids(elements, &state.selected);
    elements.retain(|element| !selected(element, &removal));
    xbinding::drop_bindings_to(elements, &removal);
    state.selected.clear();
    state.point_edit = None;
    state.selected_points.clear();
    if *elements == before {
        return false;
    }
    remember(state, snapshot(&before, drawing));
    true
}

fn duplicate_selection(
    elements: &mut Vec<Value>,
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
) -> bool {
    if state.selected.is_empty() {
        return false;
    }
    let before = elements.clone();
    let copy_ids = duplication_ids(elements, &state.selected);
    let mut copies: Vec<Value> = elements
        .iter()
        .filter(|element| selected(element, &copy_ids))
        .cloned()
        .collect();
    let source_ids: Vec<String> = copies
        .iter()
        .filter_map(|element| element["id"].as_str().map(str::to_owned))
        .collect();
    state.selected = remap_copied_elements(&mut copies);
    for element in &mut copies {
        element["x"] = json!(number(element, "x") + 10.0);
        element["y"] = json!(number(element, "y") + 10.0);
    }
    if copies.is_empty() {
        return false;
    }
    insert_duplicates_after_originals(elements, source_ids, copies);
    remember(state, snapshot(&before, drawing));
    true
}

fn insert_duplicates_after_originals(
    elements: &mut Vec<Value>,
    source_ids: Vec<String>,
    copies: Vec<Value>,
) {
    let mut insertions: std::collections::HashMap<usize, Vec<Value>> =
        std::collections::HashMap::new();
    for (source_id, copy) in source_ids.into_iter().zip(copies) {
        let Some(source_index) = elements
            .iter()
            .position(|element| element["id"].as_str() == Some(source_id.as_str()))
        else {
            continue;
        };
        let group = elements[source_index]["groupIds"]
            .as_array()
            .and_then(|groups| groups.last())
            .and_then(Value::as_str)
            .map(str::to_owned);
        let target = group.map_or(source_index, |group| {
            elements
                .iter()
                .rposition(|element| {
                    element["groupIds"].as_array().is_some_and(|groups| {
                        groups.iter().any(|id| id.as_str() == Some(group.as_str()))
                    })
                })
                .unwrap_or(source_index)
        });
        insertions.entry(target).or_default().push(copy);
    }
    let inserted: usize = insertions.values().map(Vec::len).sum();
    let mut rebuilt = Vec::with_capacity(elements.len() + inserted);
    for (index, element) in elements.drain(..).enumerate() {
        rebuilt.push(element);
        if let Some(copies) = insertions.remove(&index) {
            rebuilt.extend(copies);
        }
    }
    *elements = rebuilt;
}

fn group_selection(
    elements: &mut [Value],
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
) -> bool {
    if state.selected.len() < 2 {
        return false;
    }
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
    if already_grouped {
        return false;
    }
    let before = elements.to_vec();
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
    if *elements == before {
        return false;
    }
    remember(state, snapshot(&before, drawing));
    true
}

fn ungroup_selection(
    elements: &mut [Value],
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
) -> bool {
    if state.selected.is_empty() {
        return false;
    }
    let before = elements.to_vec();
    for element in elements.iter_mut().filter(|e| selected(e, &state.selected)) {
        if let Some(groups) = element["groupIds"].as_array().cloned()
            && !groups.is_empty()
        {
            element["groupIds"] = json!(groups[..groups.len() - 1].to_vec());
        }
    }
    if *elements == before {
        return false;
    }
    remember(state, snapshot(&before, drawing));
    true
}

fn mutate_selection(
    ctx: &egui::Context,
    elements: &mut [Value],
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
    mutate: impl FnOnce(&mut [Value], &[String]) -> bool,
) -> bool {
    let before = elements.to_vec();
    if !mutate(elements, &state.selected) {
        return false;
    }
    let moved: Vec<String> = state
        .selected
        .iter()
        .filter(|id| {
            let old = before
                .iter()
                .find(|element| element["id"].as_str() == Some(id.as_str()));
            let new = elements
                .iter()
                .find(|element| element["id"].as_str() == Some(id.as_str()));
            old.zip(new).is_some_and(|(old, new)| {
                ["x", "y", "width", "height", "angle", "points"]
                    .iter()
                    .any(|key| old[*key] != new[*key])
            })
        })
        .cloned()
        .collect();
    if !moved.is_empty() {
        xbinding::refresh_bound_arrows(elements, &moved);
        if state.arrow_binding {
            xbinding::bind_selected_arrows(elements, &moved, 8.0 / state.zoom.max(0.1));
        }
        sync_container_texts(ctx, elements, &before);
    }
    remember(state, snapshot(&before, drawing));
    true
}

const CANVAS_COLORS: [Color32; 5] = [
    Color32::from_rgb(255, 255, 255),
    Color32::from_rgb(248, 249, 250),
    Color32::from_rgb(245, 250, 255),
    Color32::from_rgb(255, 252, 232),
    Color32::from_rgb(253, 248, 246),
];
fn canvas_background(state: &ExcalidrawViewState) -> Color32 {
    if state.canvas_dark {
        Color32::from_rgb(18, 18, 18)
    } else {
        state
            .custom_background
            .unwrap_or(CANVAS_COLORS[state.canvas_background.min(4)])
    }
}

fn export_stem(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("drawing");
    name.trim_end_matches(".excalidraw.md")
        .trim_end_matches(".excalidraw")
        .trim_end_matches(".md")
        .to_owned()
}

fn unique_export_path(root: &Path, document: &Document, extension: &str, name: &str) -> PathBuf {
    let folder = document.path.parent().unwrap_or_else(|| Path::new(""));
    let stem = if name.is_empty() {
        export_stem(&document.path)
    } else {
        name.to_owned()
    };
    for index in 0..1000 {
        let suffix = if index == 0 {
            String::new()
        } else {
            format!("-{index}")
        };
        let path = root
            .join(folder)
            .join(format!("{stem}{suffix}.{extension}"));
        if !path.exists() {
            return path;
        }
    }
    root.join(folder)
        .join(format!("{stem}-{}.{}", fastrand::u32(..), extension))
}

const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 30.0;
const ZOOM_STEP: f32 = 0.1;

fn normalized_zoom(zoom: f32) -> f32 {
    ((zoom * 1_000_000.0).round() / 1_000_000.0).clamp(MIN_ZOOM, MAX_ZOOM)
}

fn zoom_around_point(pan: Vec2, old_zoom: f32, new_zoom: f32, anchor: Vec2) -> Vec2 {
    anchor - (anchor - pan) * (new_zoom / old_zoom)
}

fn step_zoom_at_center(state: &mut ExcalidrawViewState, viewport_size: Vec2, direction: f32) {
    let old_zoom = state.zoom;
    state.zoom = normalized_zoom(old_zoom + ZOOM_STEP * direction);
    state.pan = zoom_around_point(state.pan, old_zoom, state.zoom, viewport_size / 2.0);
}

fn reset_zoom_at_center(state: &mut ExcalidrawViewState, viewport_size: Vec2) {
    let old_zoom = state.zoom;
    state.zoom = 1.0;
    state.pan = zoom_around_point(state.pan, old_zoom, state.zoom, viewport_size / 2.0);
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
    if !icons::paint(
        ui,
        if active { "lock" } else { "unlock" },
        rect,
        stroke.color,
    ) {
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
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::Button,
            ui.is_enabled(),
            active,
            "Keep tool active",
        )
    });
    response.on_hover_text("Keep tool active — Q").clicked()
}

fn history_button(ui: &mut egui::Ui, redo: bool) -> bool {
    let (r, response) = ui.allocate_exact_size(Vec2::splat(space::CONTROL_SM), Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(r, theme::radius::ROW, ui.visuals().widgets.hovered.bg_fill);
    }
    let p = |x: f32, y: f32| r.min + egui::vec2(if redo { 28.0 - x } else { x }, y);
    let stroke = Stroke::new(1.5, ui.visuals().text_color());
    if !icons::paint(ui, if redo { "redo" } else { "undo" }, r, stroke.color) {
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
    }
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
pub fn show(
    ui: &mut egui::Ui,
    document: &mut Document,
    root: &Path,
    state: &mut ExcalidrawViewState,
) -> bool {
    if state
        .last_text
        .as_deref()
        .is_some_and(|text| text != document.text)
    {
        state.undo.clear();
        state.redo.clear();
        state.drag = None;
        state.flow = None;
        state.selected.clear();
        state.text_position = None;
        state.text_id = None;
        state.frame_title = None;
        state.commands.close();
        state.files.open = false;
        state.diagram = None;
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
    if let Some((crop_id, _, _)) = &state.crop_edit
        && !elements
            .iter()
            .any(|element| element["id"].as_str() == Some(crop_id.as_str()))
    {
        state.crop_edit = None;
    }
    let saved_background = drawing.data["appState"]["viewBackgroundColor"]
        .as_str()
        .and_then(hex_color)
        .unwrap_or(CANVAS_COLORS[0]);
    state.canvas_background = color_index(saved_background, &CANVAS_COLORS).unwrap_or(0);
    state.custom_background =
        (!CANVAS_COLORS.contains(&saved_background)).then_some(saved_background);
    let was_editing_text = state.text_position.is_some();
    let scene_before = elements.clone();
    state.frame_membership_explicit = false;
    let colors = [
        Color32::from_rgb(30, 30, 30),
        Color32::from_rgb(224, 49, 49),
        Color32::from_rgb(47, 158, 68),
        Color32::from_rgb(25, 113, 194),
        Color32::from_rgb(240, 140, 0),
    ];
    let fills = [
        Color32::from_rgb(255, 201, 201),
        Color32::from_rgb(178, 242, 187),
        Color32::from_rgb(165, 216, 255),
        Color32::from_rgb(255, 236, 153),
    ];
    let mut changed = false;
    let mut history_restored = false;
    sync_style_from_selection(state, &elements, &colors, &fills);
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
    let paste_center = if pasted_image.is_some() || pasted_text.is_some() {
        state
            .paste_position
            .take()
            .unwrap_or_else(|| canvas_pos(rect.center(), rect, state))
    } else {
        canvas_pos(rect.center(), rect, state)
    };
    if !state.view_mode
        && let Some(image) = pasted_image
    {
        match insert_pasted_image(&mut elements, &mut drawing, state, &image, paste_center) {
            Ok(()) => changed = true,
            Err(error) => crate::notices::once(ui.ctx(), "drawing-paste-image", error),
        }
    }
    changed |= files::poll(ui, &mut elements, &mut drawing, state, paste_center);
    if state.image_picker.active() || state.library.picker_active() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
    }
    if let Some(result) = state.image_picker.poll() {
        match result {
            Ok(Some(path)) => {
                if !state.view_mode {
                    match insert_image_file(&mut elements, &mut drawing, state, &path, paste_center)
                    {
                        Ok(()) => changed = true,
                        Err(error) => crate::notices::once(ui.ctx(), "drawing-image", error),
                    }
                }
            }
            Ok(None) => {}
            Err(error) => crate::notices::once(ui.ctx(), "drawing-image-picker", error),
        }
    }
    if let Some(index) = pasted_text
        .as_deref()
        .and_then(|s| s.trim().strip_prefix("?element="))
        .and_then(|id| elements.iter().position(|e| visible(e) && e["id"] == id))
    {
        commands::reveal(state, &elements, rect, index);
    } else if !state.view_mode
        && let Some(source) = pasted_text
            .as_deref()
            .and_then(|text| diagrams::Source::pasted(text, paste_center))
    {
        state.diagram = Some(source);
    } else if !state.view_mode
        && let Some(text) = pasted_text
    {
        let stroke = active_stroke(state, &colors);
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
            ui.ctx(),
            &mut elements,
            &drawing,
            state,
            &text,
            paste_center,
            stroke,
        );
        changed |= inserted;
    }
    let mut toolbar_bounds = Rect::from_min_size(
        rect.left_top() + egui::vec2(space::M, space::M),
        egui::vec2(space::CONTROL, space::CONTROL),
    );
    if !state.view_mode {
        toolbar_bounds = egui::Area::new(ui.scope_id().with("drawing-tools"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_TOP)
            .fixed_pos(rect.center_top() + egui::vec2((space::CONTROL + space::S) / 2.0, space::M))
            .show(ui.ctx(), |ui| {
                chrome::compact(ui);
                ui.set_max_width(
                    (rect.width() - 2.0 * space::M - space::CONTROL - space::S).max(space::CONTROL),
                );
                egui::Frame::popup(ui.style())
                    .inner_margin(space::margin(space::XS, space::XS))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = space::XS / 2.0;
                        ui.horizontal_wrapped(|ui| {
                            if lock_button(ui, state.tool_locked) {
                                interaction::toggle_lock(state);
                            }
                            separator(ui);
                            for (tool, hint, tip) in [
                                (Tool::Hand, "H", "Hand — H"),
                                (Tool::Select, "V", "Select — V or 1"),
                                (Tool::Rect, "R", "Rectangle — R or 2"),
                                (Tool::Diamond, "D", "Diamond — D or 3"),
                                (Tool::Ellipse, "O", "Ellipse — O or 4"),
                                (Tool::Arrow, "A", "Arrow — A or 5"),
                                (Tool::Line, "L", "Line — L or 6"),
                                (Tool::Freedraw, "P", "Draw — P or 7"),
                                (Tool::Text, "T", "Text — T or 8"),
                                (Tool::Image, "9", "Image — 9"),
                                (Tool::Eraser, "E", "Eraser — E or 0"),
                            ] {
                                if tool_button(ui, tool, state.tool == tool, hint, tip) {
                                    interaction::choose_tool(state, tool);
                                    if tool == Tool::Image && !state.image_picker.active() {
                                        let initial = root.join(
                                            document.path.parent().unwrap_or_else(|| Path::new("")),
                                        );
                                        if let Err(error) = state.image_picker.start(
                                            rustidian::native_picker::Kind::File,
                                            Some(&initial),
                                            "Choose an image",
                                        ) {
                                            crate::notices::once(
                                                ui.ctx(),
                                                "drawing-image-picker",
                                                error,
                                            );
                                        }
                                    }
                                }
                            }
                            separator(ui);
                            let extra_active = matches!(
                                state.tool,
                                Tool::Frame
                                    | Tool::Laser
                                    | Tool::Sticky
                                    | Tool::Lasso
                                    | Tool::Bucket
                                    | Tool::Recognize
                            );
                            let extra = theme::icon_toggle(
                                ui,
                                theme::Icon::More,
                                "Extra tools",
                                extra_active,
                            );
                            crate::ui_probe::record(ui.ctx(), "drawing-extra-tools", extra.rect);
                            if extra.on_hover_text("Extra tools").clicked() {
                                state.extras_open = !state.extras_open;
                            }
                        });
                    });
            })
            .response
            .rect;
    }
    if !state.view_mode && state.extras_open {
        egui::Area::new(ui.scope_id().with("drawing-extra-tools-popup"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(toolbar_bounds.right_bottom() + egui::vec2(0.0, space::XS))
            .show(ui.ctx(), |ui| {
                chrome::compact(ui);
                egui::Frame::popup(ui.style())
                    .inner_margin(space::margin(space::XS, space::XS))
                    .show(ui, |ui| {
                        ui.set_width(180.0);
                        for (tool, label, shortcut) in [
                            (Tool::Frame, "Frame", "F"),
                            (Tool::Laser, "Laser pointer", "K"),
                            (Tool::Sticky, "Sticky note", "N"),
                            (Tool::Lasso, "Lasso selection", ""),
                            (Tool::Bucket, "Bucket fill", "B"),
                            (Tool::Recognize, "Draw to shape", "Shift+X"),
                        ] {
                            let (row_rect, row) = ui.allocate_exact_size(
                                egui::vec2(180.0, space::CONTROL),
                                Sense::click(),
                            );
                            let active = state.tool == tool;
                            if active || row.hovered() {
                                ui.painter().rect_filled(
                                    row_rect,
                                    theme::radius::ROW,
                                    if active {
                                        chrome::selected_fill(ui.visuals().dark_mode)
                                    } else {
                                        chrome::hover_fill(ui.visuals().dark_mode)
                                    },
                                );
                            }
                            let color = ui.visuals().text_color();
                            for (text, x, alignment) in [
                                (label, row_rect.left() + 32.0, egui::Align2::LEFT_CENTER),
                                (shortcut, row_rect.right() - 8.0, egui::Align2::RIGHT_CENTER),
                            ] {
                                ui.painter().text(
                                    egui::pos2(x, row_rect.center().y),
                                    alignment,
                                    text,
                                    egui::TextStyle::Button.resolve(ui.style()),
                                    color,
                                );
                            }
                            row.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::Role::Button,
                                    ui.is_enabled(),
                                    active,
                                    label,
                                )
                            });
                            let name = match tool {
                                Tool::Frame => "frame",
                                Tool::Sticky => "stickynote",
                                Tool::Lasso => "lasso",
                                Tool::Bucket => "bucket",
                                Tool::Recognize => "draw-to-shape",
                                _ => "laser",
                            };
                            if matches!(tool, Tool::Frame | Tool::Laser) {
                                icons::paint(
                                    ui,
                                    name,
                                    Rect::from_center_size(
                                        egui::pos2(row.rect.left() + 12.0, row.rect.center().y),
                                        Vec2::splat(20.0),
                                    ),
                                    ui.visuals().text_color(),
                                );
                            }
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("drawing-tool:{name}"),
                                row.rect,
                            );
                            if row.clicked() {
                                interaction::choose_tool(state, tool);
                                state.extras_open = false;
                            }
                        }
                    });
            });
    }
    let editing_text = state.text_position.is_some();
    let style_before = StyleControls::from_state(state);
    let selected_elements: Vec<&Value> = elements
        .iter()
        .filter(|element| {
            if editing_text {
                state
                    .text_id
                    .as_deref()
                    .is_some_and(|id| element["id"].as_str() == Some(id))
            } else {
                selected(element, &state.selected)
            }
        })
        .collect();
    let selection_len = selected_elements.len();
    let arrow_context = state.tool == Tool::Arrow
        || selected_elements
            .iter()
            .any(|element| element["type"].as_str() == Some("arrow"));
    let line_context = state.tool == Tool::Line
        || selected_elements
            .iter()
            .any(|element| element["type"].as_str() == Some("line"));
    let freehand_context =
        state.tool == Tool::Freedraw || selected_elements.iter().any(|e| e["type"] == "freedraw");
    let freehand_only_context =
        freehand_context && selected_elements.iter().all(|e| e["type"] == "freedraw");
    let shape_context = matches!(state.tool, Tool::Rect | Tool::Diamond | Tool::Ellipse)
        || selected_elements
            .iter()
            .any(|element| xelements::shape(element));
    let bound_text_selected = elements.iter().any(|element| {
        element["type"] == "text"
            && element["containerId"]
                .as_str()
                .is_some_and(|id| state.selected.iter().any(|selected| selected == id))
    });
    let text_context = editing_text
        || bound_text_selected
        || state.tool == Tool::Text
        || selected_elements
            .iter()
            .any(|element| element["type"].as_str() == Some("text"));
    let text_only_context = editing_text
        || (text_context
            && selected_elements
                .iter()
                .all(|element| element["type"] == "text"));
    let drawing_tool = matches!(
        state.tool,
        Tool::Rect
            | Tool::Diamond
            | Tool::Ellipse
            | Tool::Arrow
            | Tool::Line
            | Tool::Freedraw
            | Tool::Text
            | Tool::Bucket
            | Tool::Recognize
            | Tool::Image
            | Tool::Frame
    );
    let show_properties =
        !state.zen_mode && !state.view_mode && (editing_text || selection_len > 0 || drawing_tool);
    let panel_pos = egui::pos2(rect.left() + space::M, toolbar_bounds.bottom() + space::S);
    if show_properties {
        let panel_height =
            (rect.bottom() - toolbar_bounds.bottom() - space::M - 3.0 * space::S).max(0.0);
        let properties = egui::Area::new(ui.scope_id().with("drawing-properties"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::LEFT_TOP)
            .fixed_pos(panel_pos)
            .show(ui.ctx(), |ui| {
                chrome::compact(ui);
                // A tall property panel must not steal width from its swatch rows.
                ui.spacing_mut().scroll.floating = true;
                ui.spacing_mut().scroll.floating_allocated_width = 0.0;
                egui::Frame::popup(ui.style())
                    .inner_margin(space::margin(space::S, space::S))
                    .show(ui, |ui| {
                        ui.set_width(184.0);
                        egui::ScrollArea::vertical()
                            .max_height(panel_height)
                            .min_scrolled_height(panel_height.min(620.0))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = space::XS;
                                if state.tool != Tool::Bucket {
                                    ui.label(egui::RichText::new("Stroke").strong());
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = space::XXS;
                                        for (index, color) in colors.iter().enumerate() {
                                            if color_swatch(
                                                ui,
                                                Some(*color),
                                                state.custom_stroke.is_none()
                                                    && state.color == index,
                                                &format!("drawing-stroke:{index}"),
                                            ) {
                                                state.color = index;
                                                state.custom_stroke = None;
                                            }
                                        }
                                        let mut rgb = rgb01(active_stroke(state, &colors));
                                        let picker = compact_color_edit_button_rgb(ui, &mut rgb);
                                        crate::ui_probe::record(
                                            ui.ctx(),
                                            "drawing-stroke-custom",
                                            picker.rect,
                                        );
                                        if picker.changed() {
                                            state.custom_stroke = Some(color_from_rgb01(rgb));
                                        }
                                    });
                                }
                                if shape_context
                                    || freehand_context
                                    || (line_context && !arrow_context)
                                    || state.tool == Tool::Bucket
                                {
                                    ui.add_space(space::XS);
                                    ui.label(egui::RichText::new("Background").strong());
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = space::XXS;
                                        if color_swatch(
                                            ui,
                                            None,
                                            state.custom_fill.is_none() && state.fill == 0,
                                            "drawing-fill:0",
                                        ) {
                                            state.fill = 0;
                                            state.custom_fill = None;
                                        }
                                        for (index, color) in fills.iter().enumerate() {
                                            let fill_index = index + 1;
                                            if color_swatch(
                                                ui,
                                                Some(*color),
                                                state.custom_fill.is_none()
                                                    && state.fill == fill_index,
                                                &format!("drawing-fill:{fill_index}"),
                                            ) {
                                                state.fill = fill_index;
                                                state.custom_fill = None;
                                            }
                                        }
                                        let mut rgb =
                                            rgb01(active_fill(state, &fills).unwrap_or(fills[0]));
                                        let picker = compact_color_edit_button_rgb(ui, &mut rgb);
                                        crate::ui_probe::record(
                                            ui.ctx(),
                                            "drawing-fill-custom",
                                            picker.rect,
                                        );
                                        if picker.changed() {
                                            state.custom_fill = Some(color_from_rgb01(rgb));
                                        }
                                    });
                                    ui.add_space(space::XS);
                                    ui.label(egui::RichText::new("Fill").strong());
                                    ui.horizontal(|ui| {
                                        for (index, label) in
                                            ["Hachure", "Cross", "Solid"].iter().enumerate()
                                        {
                                            if choice_button(
                                                ui,
                                                label,
                                                state.fill_style == index,
                                                &format!("drawing-fill-style:{label}"),
                                            ) {
                                                state.fill_style = index;
                                            }
                                        }
                                    });
                                }
                                ui.add_space(space::XS);
                                if !text_only_context && state.tool != Tool::Bucket {
                                    ui.label(egui::RichText::new("Stroke width").strong());
                                    ui.horizontal(|ui| {
                                        for (label, width) in
                                            [("Thin", 1.0), ("Bold", 2.0), ("Extra", 4.0)]
                                        {
                                            if choice_button(
                                                ui,
                                                label,
                                                (state.width - width).abs() < 0.01,
                                                &format!("drawing-width:{label}"),
                                            ) {
                                                state.width = width;
                                            }
                                        }
                                    });
                                    if freehand_context {
                                        ui.label(egui::RichText::new("Pressure").strong());
                                        ui.horizontal(|ui| {
                                            for (label, constant) in
                                                [("Constant", true), ("Variable", false)]
                                            {
                                                if chrome::stroke_mode_button(
                                                    ui,
                                                    label,
                                                    constant,
                                                    state.constant_stroke == constant,
                                                ) {
                                                    state.constant_stroke = constant;
                                                }
                                            }
                                        });
                                    }
                                    if !freehand_only_context {
                                        ui.label(egui::RichText::new("Stroke style").strong());
                                        ui.horizontal(|ui| {
                                            for (index, label) in
                                                ["Solid", "Dashed", "Dotted"].iter().enumerate()
                                            {
                                                if choice_button(
                                                    ui,
                                                    label,
                                                    state.stroke_style == index,
                                                    &format!(
                                                        "drawing-stroke-style:{}",
                                                        label.to_ascii_lowercase()
                                                    ),
                                                ) {
                                                    state.stroke_style = index;
                                                }
                                            }
                                        });
                                        ui.label(egui::RichText::new("Sloppiness").strong());
                                        ui.horizontal(|ui| {
                                            for (label, value) in
                                                [("Architect", 0), ("Artist", 1), ("Cartoonist", 2)]
                                            {
                                                if choice_button(
                                                    ui,
                                                    label,
                                                    state.roughness == value,
                                                    &format!("drawing-roughness:{value}"),
                                                ) {
                                                    state.roughness = value;
                                                }
                                            }
                                        });
                                    }
                                    if shape_context || (line_context && !arrow_context) {
                                        ui.label(egui::RichText::new("Edges").strong());
                                        ui.horizontal(|ui| {
                                            if choice_button(
                                                ui,
                                                "Sharp",
                                                !state.edges_round,
                                                "drawing-edges:sharp",
                                            ) {
                                                state.edges_round = false;
                                            }
                                            if choice_button(
                                                ui,
                                                "Round",
                                                state.edges_round,
                                                "drawing-edges:round",
                                            ) {
                                                state.edges_round = true;
                                            }
                                        });
                                    }
                                    if arrow_context {
                                        ui.label(egui::RichText::new("Arrow type").strong());
                                        ui.horizontal(|ui| {
                                            for (label, kind, probe) in [
                                                ("Sharp", xelements::ArrowType::Sharp, "sharp"),
                                                ("Round", xelements::ArrowType::Curved, "curve"),
                                                ("Elbow", xelements::ArrowType::Elbow, "elbow"),
                                            ] {
                                                if choice_button(
                                                    ui,
                                                    label,
                                                    state.arrow_type == kind,
                                                    &format!("drawing-line-shape:{probe}"),
                                                ) {
                                                    set_state_arrow_type(state, kind);
                                                }
                                            }
                                        });
                                    }
                                    if arrow_context {
                                        ui.label(egui::RichText::new("Arrowheads").strong());
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = space::XXS;
                                            for start in [true, false] {
                                                let side = if start { "start" } else { "end" };
                                                let tooltip = if start {
                                                    "Arrowhead start"
                                                } else {
                                                    "Arrowhead end"
                                                };
                                                let current = if start {
                                                    state.start_arrowhead.clone()
                                                } else {
                                                    state.end_arrowhead.clone()
                                                };
                                                let trigger = chrome::arrowhead_button(
                                                    ui,
                                                    tooltip,
                                                    &current,
                                                    start,
                                                    false,
                                                    &format!("drawing-arrowhead:{side}"),
                                                );
                                                let mut picked: Option<&'static str> = None;
                                                egui::Popup::menu(&trigger).show(|ui| {
                                                    let primary = [
                                                        "none",
                                                        "arrow",
                                                        "triangle",
                                                        "triangle_outline",
                                                    ];
                                                    let extra: [&[&str]; 3] = [
                                                        &[
                                                            "circle",
                                                            "circle_outline",
                                                            "diamond",
                                                            "diamond_outline",
                                                        ],
                                                        &[
                                                            "bar",
                                                            "dot",
                                                            "crowfoot_one",
                                                            "crowfoot_many",
                                                        ],
                                                        &["crowfoot_one_or_many"],
                                                    ];
                                                    let mut option =
                                                        |ui: &mut egui::Ui, kind: &'static str| {
                                                            let selected = current == kind
                                                                || (current.is_empty()
                                                                    && kind == "none");
                                                            if chrome::arrowhead_button(
                                                        ui,
                                                        &format!("{tooltip}: {kind}"),
                                                        kind,
                                                        start,
                                                        selected,
                                                        &format!(
                                                            "drawing-arrowhead-option:{side}:{kind}"
                                                        ),
                                                    )
                                                    .clicked()
                                                    {
                                                        picked = Some(kind);
                                                    }
                                                        };
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x =
                                                            space::XXS;
                                                        for kind in primary {
                                                            option(ui, kind);
                                                        }
                                                    });
                                                    let more_id = egui::Id::unique((
                                                        "drawing-arrowhead-more",
                                                        start,
                                                    ));
                                                    let more = ui
                                                        .ctx()
                                                        .data_mut(|d| d.get_temp::<bool>(more_id))
                                                        .unwrap_or(false);
                                                    let disclosure = if more {
                                                        "Fewer options"
                                                    } else {
                                                        "More options"
                                                    };
                                                    if ui.small_button(disclosure).clicked() {
                                                        ui.ctx().data_mut(|d| {
                                                            d.insert_temp(more_id, !more)
                                                        });
                                                    }
                                                    if more {
                                                        for row in extra {
                                                            ui.horizontal(|ui| {
                                                                ui.spacing_mut().item_spacing.x =
                                                                    space::XXS;
                                                                for &kind in row {
                                                                    option(ui, kind);
                                                                }
                                                            });
                                                        }
                                                    }
                                                });
                                                if let Some(kind) = picked {
                                                    if start {
                                                        state.start_arrowhead = kind.to_owned();
                                                    } else {
                                                        state.end_arrowhead = kind.to_owned();
                                                    }
                                                }
                                            }
                                        });
                                    }
                                }
                                if text_context {
                                    ui.label(egui::RichText::new("Text").strong());
                                    ui.horizontal(|ui| {
                                        for (label, family) in
                                            [("Hand-drawn", 5), ("Normal", 6), ("Code", 8)]
                                        {
                                            if choice_button(
                                                ui,
                                                label,
                                                state.font_family == family,
                                                &format!("drawing-font:{family}"),
                                            ) {
                                                state.font_family = family;
                                            }
                                        }
                                    });
                                    egui::ComboBox::from_id_salt("drawing-more-fonts")
                                        .selected_text("More fonts")
                                        .show_ui(ui, |ui| {
                                            for (label, family) in [
                                                ("Excalifont", 5),
                                                ("Nunito", 6),
                                                ("Comic Shanns", 8),
                                                ("Lilita One", 7),
                                                ("Liberation Sans", 9),
                                                ("Assistant", 10),
                                                ("Virgil", 1),
                                                ("Cascadia", 3),
                                                ("Helvetica (Liberation Sans)", 2),
                                            ] {
                                                let response = ui.selectable_value(
                                                    &mut state.font_family,
                                                    family,
                                                    label,
                                                );
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    format!("drawing-font:{family}"),
                                                    response.rect,
                                                );
                                            }
                                        });
                                    ui.horizontal(|ui| {
                                        for (label, size) in
                                            [("S", 16.0), ("M", 20.0), ("L", 28.0), ("XL", 36.0)]
                                        {
                                            if choice_button(
                                                ui,
                                                label,
                                                (state.font_size - size).abs() < 0.01,
                                                &format!("drawing-font-size:{label}"),
                                            ) {
                                                state.font_size = size;
                                            }
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        for (label, align) in [
                                            ("Left", "left"),
                                            ("Center", "center"),
                                            ("Right", "right"),
                                        ] {
                                            if choice_button(
                                                ui,
                                                label,
                                                state.text_align == align,
                                                &format!("drawing-text-align:{align}"),
                                            ) {
                                                state.text_align = align.to_owned();
                                            }
                                        }
                                    });
                                }
                                if text_context
                                    && elements.iter().any(|label| {
                                        label["type"] == "text"
                                            && label["containerId"].as_str().is_some_and(|id| {
                                                elements.iter().any(|container| {
                                                    container["id"] == id
                                                        && container["type"] != "arrow"
                                                        && (selected(container, &state.selected)
                                                            || selected(label, &state.selected)
                                                            || state.text_id.as_deref()
                                                                == label["id"].as_str())
                                                })
                                            })
                                    })
                                {
                                    ui.horizontal(|ui| {
                                        for (label, align, artwork) in [
                                            ("Align text to top", "top", "align-top"),
                                            (
                                                "Center text vertically",
                                                "middle",
                                                "center-vertically",
                                            ),
                                            ("Align text to bottom", "bottom", "align-bottom"),
                                        ] {
                                            let response = theme::toolbar_button(
                                                ui,
                                                label,
                                                state.text_vertical_align == align,
                                                |ui, rect, color| {
                                                    icons::paint(
                                                        ui,
                                                        artwork,
                                                        rect.shrink(6.0),
                                                        color,
                                                    );
                                                },
                                            );
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("drawing-text-vertical:{align}"),
                                                response.rect,
                                            );
                                            if response.clicked() {
                                                state.text_vertical_align = align.to_owned();
                                            }
                                        }
                                    });
                                }
                                ui.label(egui::RichText::new("Opacity").strong());
                                ui.add(
                                    egui::Slider::new(&mut state.opacity, 0.0..=100.0)
                                        .suffix("%")
                                        .show_value(true),
                                );
                                if selection_len > 0 {
                                    ui.separator();
                                    ui.label(egui::RichText::new("Layers").strong());
                                    ui.horizontal(|ui| {
                                        for (label, action, icon, tip) in [
                                            ("↓↓", "back", "send-to-back", "Send to back"),
                                            ("↓", "backward", "send-backward", "Send backward"),
                                            ("↑", "forward", "bring-forward", "Bring forward"),
                                            ("↑↑", "front", "bring-to-front", "Bring to front"),
                                        ] {
                                            let layer = icons::layer_button(ui, icon, label, tip);
                                            if layer.clicked() {
                                                let before = snapshot(&elements, &drawing);
                                                if reorder_selected(
                                                    &mut elements,
                                                    &state.selected,
                                                    action,
                                                ) {
                                                    remember(state, before);
                                                    changed = true;
                                                }
                                            }
                                        }
                                    });
                                }
                                if selection_len > 1 {
                                    ui.label(egui::RichText::new("Align").strong());
                                    ui.horizontal_wrapped(|ui| {
                                        for (label, artwork, align) in [
                                            ("Left", "align-left", xelements::Align::Left),
                                            (
                                                "Center",
                                                "center-horizontally",
                                                xelements::Align::Center,
                                            ),
                                            ("Right", "align-right", xelements::Align::Right),
                                            ("Top", "align-top", xelements::Align::Top),
                                            (
                                                "Middle",
                                                "center-vertically",
                                                xelements::Align::Middle,
                                            ),
                                            ("Bottom", "align-bottom", xelements::Align::Bottom),
                                        ] {
                                            if icons::button(ui, artwork, label, label).clicked() {
                                                changed |= mutate_selection(
                                                    ui.ctx(),
                                                    &mut elements,
                                                    &drawing,
                                                    state,
                                                    |elements, ids| {
                                                        xelements::align_elements(
                                                            elements, ids, align,
                                                        )
                                                    },
                                                );
                                            }
                                        }
                                    });
                                    if selection_len > 2 {
                                        ui.horizontal(|ui| {
                                            if icons::button(
                                                ui,
                                                "distribute-horizontally",
                                                "H",
                                                "Distribute horizontally",
                                            )
                                            .clicked()
                                            {
                                                changed |= mutate_selection(
                                                    ui.ctx(),
                                                    &mut elements,
                                                    &drawing,
                                                    state,
                                                    |elements, ids| {
                                                        xelements::distribute_elements(
                                                            elements,
                                                            ids,
                                                            xelements::Distribute::Horizontally,
                                                        )
                                                    },
                                                );
                                            }
                                            if icons::button(
                                                ui,
                                                "distribute-vertically",
                                                "V",
                                                "Distribute vertically",
                                            )
                                            .clicked()
                                            {
                                                changed |= mutate_selection(
                                                    ui.ctx(),
                                                    &mut elements,
                                                    &drawing,
                                                    state,
                                                    |elements, ids| {
                                                        xelements::distribute_elements(
                                                            elements,
                                                            ids,
                                                            xelements::Distribute::Vertically,
                                                        )
                                                    },
                                                );
                                            }
                                        });
                                    }
                                }
                                if selection_len > 0 && !editing_text {
                                    ui.separator();
                                    ui.label(egui::RichText::new("Actions").strong());
                                    ui.horizontal_wrapped(|ui| {
                                        if action_button(
                                            ui,
                                            "Duplicate selection — Ctrl+D",
                                            "drawing-action:duplicate",
                                            "duplicate",
                                        )
                                        .clicked()
                                        {
                                            changed |=
                                                duplicate_selection(&mut elements, &drawing, state);
                                        }
                                        if action_button(
                                            ui,
                                            "Delete selection",
                                            "drawing-action:delete",
                                            "delete",
                                        )
                                        .clicked()
                                        {
                                            changed |=
                                                delete_selection(&mut elements, &drawing, state);
                                        }
                                        if selection_len == 1 {
                                            let link = action_button(
                                                ui,
                                                "Edit element link — Ctrl+K",
                                                "drawing-action:link",
                                                "link",
                                            );
                                            if link.clicked()
                                                && let Some(element) =
                                                    elements.iter().find(|element| {
                                                        selected(element, &state.selected)
                                                    })
                                            {
                                                state.link_edit =
                                                    element["id"].as_str().map(str::to_owned);
                                                state.link_text = element["link"]
                                                    .as_str()
                                                    .unwrap_or_default()
                                                    .to_owned();
                                            }
                                        }
                                        let linear_id = if selection_len == 1 {
                                            elements
                                                .iter()
                                                .find(|element| {
                                                    matches!(
                                                        element["type"].as_str(),
                                                        Some("line" | "arrow")
                                                    ) && selected(element, &state.selected)
                                                        && !(element["type"].as_str()
                                                            == Some("arrow")
                                                            && element["elbowed"]
                                                                .as_bool()
                                                                .unwrap_or(false))
                                                })
                                                .and_then(|element| element["id"].as_str())
                                                .map(str::to_owned)
                                        } else {
                                            None
                                        };
                                        if let Some(id) = linear_id
                                            && action_button(
                                                ui,
                                                "Edit line points",
                                                "drawing-action:line-editor",
                                                "line-editor",
                                            )
                                            .clicked()
                                        {
                                            state.point_edit = Some(id);
                                            state.selected_points.clear();
                                        }
                                    });
                                }
                            });
                    });
            });
        crate::ui_probe::record(ui.ctx(), "drawing-properties", properties.response.rect);
    }
    let style_after = StyleControls::from_state(state);
    if style_before != style_after && (!state.selected.is_empty() || editing_text) {
        let before = elements.clone();
        let stroke = active_stroke(state, &colors);
        let fill = active_fill(state, &fills);
        for element in elements.iter_mut().filter(|element| {
            if editing_text {
                state
                    .text_id
                    .as_deref()
                    .is_some_and(|id| element["id"].as_str() == Some(id))
            } else {
                selected(element, &state.selected)
            }
        }) {
            apply_style_changes(element, &style_before, &style_after, stroke, fill);
        }
        if style_before.font_family != style_after.font_family
            || style_before.font_size != style_after.font_size
            || style_before.text_align != style_after.text_align
            || style_before.text_vertical_align != style_after.text_vertical_align
        {
            for label in elements.iter_mut().filter(|e| {
                e["type"] == "text" && e["containerId"].is_null() && selected(e, &state.selected)
            }) {
                labels::fit(ui.ctx(), label);
            }
            if !editing_text {
                for label in elements.iter_mut().filter(|element| {
                    element["type"] == "text"
                        && element["containerId"]
                            .as_str()
                            .is_some_and(|id| state.selected.iter().any(|selected| selected == id))
                }) {
                    apply_text_style_changes(label, &style_before, &style_after);
                }
            }
            sync_container_texts(ui.ctx(), &mut elements, &before);
        }
        if elements != before {
            remember(state, snapshot(&before, &drawing));
            changed = true;
        }
    }
    if !state.zen_mode {
        let menu_pos = rect.left_top() + egui::vec2(space::M, space::M);
        egui::Area::new(ui.scope_id().with("drawing-menu-button"))
            .order(egui::Order::Foreground)
            .fixed_pos(menu_pos)
            .show(ui.ctx(), |ui| {
                chrome::compact(ui);
                chrome::canvas_control(ui, |ui| {
                    let button = theme::toolbar_button(
                        ui,
                        "Drawing menu",
                        state.menu_open,
                        |ui, rect, color| {
                            for y in [-5.0, 0.0, 5.0] {
                                ui.painter().line_segment(
                                    [
                                        rect.center() + egui::vec2(-7.0, y),
                                        rect.center() + egui::vec2(7.0, y),
                                    ],
                                    Stroke::new(1.5, color),
                                );
                            }
                        },
                    );
                    crate::ui_probe::record(ui.ctx(), "drawing-menu", button.rect);
                    if button.clicked() {
                        state.menu_open = !state.menu_open;
                    }
                });
            });
        if state.menu_open {
            egui::Area::new(ui.scope_id().with("drawing-menu-popup"))
                .order(egui::Order::Foreground)
                .fixed_pos(menu_pos + egui::vec2(0.0, space::CONTROL + space::XS))
                .show(ui.ctx(), |ui| {
                    chrome::compact(ui);
                    egui::Frame::popup(ui.style())
                        .inner_margin(space::margin(space::S, space::S))
                        .show(ui, |ui| {
                            ui.set_width(210.0);
                            ui.label(egui::RichText::new("Canvas").strong());
                            ui.checkbox(&mut state.zen_mode, "Zen mode");
                            let mut grid = state.grid;
                            let grid_checkbox = ui.checkbox(&mut grid, "Grid");
                            crate::ui_probe::record(
                                ui.ctx(),
                                "drawing-menu-grid",
                                grid_checkbox.rect,
                            );
                            if grid_checkbox.changed() {
                                set_grid_mode(state, grid);
                            }
                            let mut snap_objects = state.snap_objects;
                            let snap_checkbox = ui.add_enabled(
                                object_snap_action_available(state),
                                egui::Checkbox::new(&mut snap_objects, "Snap to objects"),
                            );
                            crate::ui_probe::record(
                                ui.ctx(),
                                "drawing-menu-snap-objects",
                                snap_checkbox.rect,
                            );
                            if snap_checkbox.changed() {
                                set_object_snap_mode(state, snap_objects);
                            }
                            ui.horizontal(|ui| {
                                ui.label("Background");
                                for (index, color) in CANVAS_COLORS.into_iter().enumerate() {
                                    if color_swatch(
                                        ui,
                                        Some(color),
                                        !state.canvas_dark
                                            && state.custom_background.is_none()
                                            && state.canvas_background == index,
                                        &format!("drawing-canvas-bg:{index}"),
                                    ) {
                                        if color != saved_background
                                            && !state.view_mode
                                            && (drawing.data["appState"].is_null()
                                                || drawing.data["appState"].is_object())
                                        {
                                            remember(state, snapshot(&elements, &drawing));
                                            drawing.data["appState"]["viewBackgroundColor"] =
                                                json!(color_hex(color));
                                            state.canvas_background = index;
                                            state.custom_background = None;
                                            changed = true;
                                        }
                                        state.canvas_dark = false;
                                    }
                                }
                            });
                            if ui
                                .button(if state.canvas_dark {
                                    "Light canvas"
                                } else {
                                    "Dark canvas"
                                })
                                .clicked()
                            {
                                state.canvas_dark = !state.canvas_dark;
                            }
                            ui.separator();
                            let library = ui.button("Library");
                            crate::ui_probe::record(ui.ctx(), "drawing-library-open", library.rect);
                            if library.clicked() {
                                library_panel::open(state);
                                state.menu_open = false;
                            }
                            commands::menu(ui, state);
                            files::menu(ui, state, &drawing, root);
                            ui.separator();
                            if !state.view_mode {
                                let clear = ui.button("Reset the canvas");
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    "drawing-clear-canvas",
                                    clear.rect,
                                );
                                if clear.clicked() {
                                    state.confirm_clear = true;
                                    state.confirm_clear_focus = true;
                                    state.menu_open = false;
                                }
                            }
                            let markdown = ui.button("Markdown");
                            crate::ui_probe::record(ui.ctx(), "drawing-markdown", markdown.rect);
                            if markdown.clicked() {
                                state.show_markdown = true;
                                state.menu_open = false;
                            }
                        });
                });
        }
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0, canvas_background(state));
    let step = 20.0 * state.zoom;
    if state.grid && step >= 6.0 {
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
    crate::ui_probe::metric(ui.ctx(), "drawing-zoom", state.zoom);
    crate::ui_probe::metric(
        ui.ctx(),
        "drawing-grid-enabled",
        if state.grid { 1.0 } else { 0.0 },
    );
    crate::ui_probe::metric(
        ui.ctx(),
        "drawing-snap-objects-enabled",
        if state.snap_objects { 1.0 } else { 0.0 },
    );
    crate::ui_probe::metric(ui.ctx(), "drawing-pan-x", state.pan.x);
    crate::ui_probe::metric(ui.ctx(), "drawing-pan-y", state.pan.y);
    crate::ui_probe::metric(
        ui.ctx(),
        "drawing-selection-count",
        state.selected.len() as f32,
    );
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
            state.zoom = normalized_zoom(
                old * if pinch != 1.0 {
                    pinch
                } else {
                    (scroll.y * 0.002).exp()
                },
            );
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
    let dismissing_popup = ui.input(|i| i.key_pressed(Key::Escape))
        && (state.menu_open
            || state.commands.active()
            || state.extras_open
            || state.help_open
            || state.link_edit.is_some()
            || response.context_menu_opened());
    if ui.is_enabled()
        && !ui.ctx().text_edit_focused()
        && !dismissing_popup
        && !state.files.open
        && state.diagram.is_none()
    {
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Slash)) {
            state.commands.open(commands::Panel::Actions);
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::Slash)) {
            state.commands.open(commands::Panel::Properties);
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F)) {
            state.commands.open(commands::Panel::Find);
        }
        if ui
            .input_mut(|i| i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::E))
        {
            state
                .files
                .open_export(!state.selected.is_empty(), &drawing);
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT | egui::Modifiers::SHIFT, Key::C)) {
            clipboard_export::copy(
                ui,
                &elements,
                &drawing,
                state,
                &state.selected,
                clipboard_export::Format::Png,
            );
        }
        let copy_styles = editing_action_available(state)
            && ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::ALT, Key::C)
            });
        if copy_styles
            && let Some(element) = elements
                .iter()
                .find(|element| selected(element, &state.selected))
        {
            state.copied_style = Some(xelements::copy_style(element));
        }
        let paste_styles = editing_action_available(state)
            && ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::ALT, Key::V)
            });
        if paste_styles && let Some(style) = state.copied_style.clone() {
            let before = elements.clone();
            let mut applied = false;
            for element in elements
                .iter_mut()
                .filter(|element| selected(element, &state.selected))
            {
                applied |= xelements::apply_style(element, &style);
            }
            if applied {
                remember(state, snapshot(&before, &drawing));
                changed = true;
            }
        }
        if let Some(flip) = FLIPS
            .iter()
            .find(|flip| ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, flip.key)))
            && element_flip_action_available(state, &elements)
        {
            changed |= flip_selection(ui.ctx(), &mut elements, &drawing, state, flip.horizontal);
        }
        if element_lock_action_available(state)
            && ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::L)
            })
        {
            let lock = xelements::should_lock(&elements, &state.selected);
            changed |=
                mutate_selection(ui.ctx(), &mut elements, &drawing, state, |elements, ids| {
                    xelements::set_locked(elements, ids, lock)
                });
        }
        if hyperlink_action_available(state)
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::K))
            && let Some(element) = elements.iter().find(|element| {
                visible(element)
                    && element["id"].as_str() == state.selected.first().map(String::as_str)
            })
        {
            state.link_edit = element["id"].as_str().map(str::to_owned);
            state.link_text = element["link"].as_str().unwrap_or_default().to_owned();
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Quote)) {
            set_grid_mode(state, !state.grid);
        }
        if object_snap_action_available(state)
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::S))
        {
            set_object_snap_mode(state, !state.snap_objects);
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::Z)) {
            state.zen_mode = !state.zen_mode;
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::R)) {
            state.view_mode = !state.view_mode;
            if state.view_mode {
                state.link_edit = None;
                state.linear_draft = None;
                state.point_edit = None;
                state.selected_points.clear();
            }
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Questionmark)) {
            state.help_open = !state.help_open;
        }
        let editing_input = !state.view_mode && !state.confirm_clear;
        if editing_input
            && state.tool == Tool::Select
            && !was_editing_text
            && state.drag.is_none()
            && ui.input(|i| i.focused)
        {
            changed |= commands::layout_shortcut(ui, rect, state, &mut elements, &drawing);
            changed |= flowchart::keyboard(ui, &mut elements, &drawing, state);
        } else {
            state.flow = None;
        }
        if editing_input {
            if state.drag.is_none() && !was_editing_text {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::X)) {
                    interaction::choose_tool(state, Tool::Recognize);
                }
                let label_action = ui.input(|i| {
                    i.events.iter().find_map(|event| {
                        let egui::Event::Key {
                            key,
                            physical_key,
                            pressed: true,
                            modifiers,
                            ..
                        } = event
                        else {
                            return None;
                        };
                        match physical_key.unwrap_or(*key) {
                            Key::Period if modifiers.command && modifiers.shift => {
                                Some(labels::Edit::Grow)
                            }
                            Key::Comma if modifiers.command && modifiers.shift => {
                                Some(labels::Edit::Shrink)
                            }
                            Key::W if modifiers.alt && !modifiers.command => {
                                Some(labels::Edit::Wrap)
                            }
                            _ => None,
                        }
                    })
                });
                if let Some(action) = label_action {
                    changed |= labels::edit(ui.ctx(), &mut elements, &drawing, state, action);
                }
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Q)) {
                    interaction::toggle_lock(state);
                }
                let command_enter =
                    ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
                let enter = command_enter
                    || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter));
                if state.linear_draft.is_some() {
                    if enter || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
                    {
                        changed |= finish_linear_draft(&mut elements, &drawing, state, state.width);
                    }
                } else if enter && state.tool == Tool::Select {
                    interaction::enter(&elements, state, command_enter);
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
                (Key::X, Tool::Freedraw),
                (Key::Num8, Tool::Text),
                (Key::T, Tool::Text),
                (Key::N, Tool::Sticky),
                (Key::B, Tool::Bucket),
                (Key::Num9, Tool::Image),
                (Key::Num0, Tool::Eraser),
                (Key::E, Tool::Eraser),
                (Key::F, Tool::Frame),
                (Key::K, Tool::Laser),
                (Key::Escape, Tool::Select),
            ] {
                if ui.input(|i| {
                    i.events.iter().any(|event| {
                        matches!(event,
                        egui::Event::Key { key: pressed_key, pressed: true, modifiers, .. }
                        if *pressed_key == key && modifiers.is_none())
                    })
                }) {
                    interaction::tool_key(state, tool);
                }
            }
            let redo = ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::Z)
            }) || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Y));
            if redo && let Some(next) = state.redo.pop() {
                state.undo.push(snapshot(&elements, &drawing));
                elements = next.restore(&mut drawing);
                history_restored = true;
                changed = true;
            } else if !redo
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Z))
                && let Some(previous) = state.undo.pop()
            {
                state.redo.push(snapshot(&elements, &drawing));
                elements = previous.restore(&mut drawing);
                history_restored = true;
                changed = true;
            }
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                if state.crop_edit.take().is_some() {
                } else if state.point_edit.take().is_some() {
                    state.selected_points.clear();
                } else if state.editing_group.take().is_some() {
                    state.selected = ids_with_group_members(&elements, &state.selected);
                } else {
                    state.selected.clear();
                }
            }
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::A)) {
                state.selected = elements
                    .iter()
                    .filter(|e| bulk_selectable(e))
                    .filter(|e| {
                        state.editing_group.as_deref().is_none_or(|group| {
                            e["groupIds"]
                                .as_array()
                                .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(group)))
                        })
                    })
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
            if copy || cut {
                changed |= copy_selection(ui.ctx(), &mut elements, &drawing, state, cut);
            }
            let ungroup = ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, Key::G)
            });
            if ungroup {
                if ungroup_selection(&mut elements, &drawing, state) {
                    changed = true;
                }
            } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::G))
                && group_selection(&mut elements, &drawing, state)
            {
                changed = true;
            }
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::D))
                && state.drag.is_none()
            {
                if state.point_edit.is_some() {
                    let before = elements.clone();
                    if interaction::duplicate_points(&mut elements, state) {
                        sync_container_texts(ui.ctx(), &mut elements, &before);
                        remember(state, snapshot(&before, &drawing));
                        changed = true;
                    }
                } else {
                    changed |= duplicate_selection(&mut elements, &drawing, state);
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
                5.0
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
                let moved = xelements::selection_with_frame_children(&elements, &state.selected);
                for e in elements.iter_mut().filter(|e| selected(e, &moved)) {
                    e["x"] = json!(number(e, "x") + delta.x);
                    e["y"] = json!(number(e, "y") + delta.y);
                }
                xbinding::translate_bound_arrows(
                    &mut elements,
                    &moved,
                    xgeometry::Point::new(delta.x, delta.y),
                    &moved,
                );
                xbinding::refresh_bound_arrows(&mut elements, &moved);
                if state.arrow_binding {
                    xbinding::bind_selected_arrows(
                        &mut elements,
                        &moved,
                        8.0 / state.zoom.max(0.1),
                    );
                }
                sync_container_texts(ui.ctx(), &mut elements, &before);
                if elements != before {
                    remember(state, snapshot(&before, &drawing));
                    changed = true;
                }
            }
            let clear_canvas_key = ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::COMMAND, Key::Delete)
                    || i.consume_key(egui::Modifiers::COMMAND, Key::Backspace)
            });
            if clear_canvas_key {
                state.confirm_clear = true;
                state.confirm_clear_focus = true;
            } else if ui.input(|i| {
                (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace))
                    && !i.modifiers.command
            }) && !state.selected.is_empty()
            {
                let before = elements.clone();
                let editing = state.point_edit.as_deref().and_then(|id| {
                    elements.iter().position(|e| {
                        e["id"] == id && selected(e, &state.selected) && e["locked"] != true
                    })
                });
                if let Some(index) = editing
                    && !state.selected_points.is_empty()
                    && let Some(points) = elements[index]["points"].as_array()
                    && points.len() >= 2 + state.selected_points.len()
                {
                    let mut points = linear_absolute_points(&elements[index]);
                    let looped = elements[index]["polygon"] == true && points.len() >= 4;
                    if looped {
                        points.pop();
                    }
                    let mut remaining = points
                        .iter()
                        .enumerate()
                        .filter_map(|(i, p)| {
                            let duplicate =
                                looped && i == 0 && state.selected_points.contains(&points.len());
                            (!duplicate && !state.selected_points.contains(&i)).then_some(*p)
                        })
                        .collect::<Vec<_>>();
                    if looped {
                        if remaining.len() >= 3 {
                            remaining.push(remaining[0]);
                        } else if remaining.len() == 2 {
                            ink::polygon(&mut elements[index], false);
                        }
                    }
                    if remaining.len() >= 2 {
                        write_linear_points(&mut elements[index], remaining);
                    }
                    if state.arrow_binding
                        && let Some(id) = &state.point_edit
                    {
                        xbinding::bind_arrow_endpoints(
                            &mut elements,
                            id,
                            8.0 / state.zoom.max(0.1),
                        );
                    }
                    state.selected_points.clear();
                    sync_container_texts(ui.ctx(), &mut elements, &before);
                } else if state.point_edit.is_none()
                    || (editing.is_some() && !state.selected_points.is_empty())
                {
                    let removal = deletion_ids(&elements, &state.selected);
                    elements.retain(|e| !selected(e, &removal));
                    xbinding::drop_bindings_to(&mut elements, &removal);
                    state.selected.clear();
                    state.point_edit = None;
                    state.selected_points.clear();
                }
                if elements != before {
                    remember(state, snapshot(&before, &drawing));
                    changed = true;
                }
            }
        }
        let reset_zoom = ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::COMMAND, Key::Num0)
                || i.consume_key(egui::Modifiers::SHIFT, Key::Num0)
        });
        let zoom_in = ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::COMMAND, Key::Plus)
                || i.consume_key(egui::Modifiers::COMMAND, Key::Equals)
                || i.consume_key(egui::Modifiers::SHIFT, Key::Plus)
                || i.consume_key(egui::Modifiers::SHIFT, Key::Equals)
        });
        let zoom_out = ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::COMMAND, Key::Minus)
                || i.consume_key(egui::Modifiers::SHIFT, Key::Minus)
        });
        if reset_zoom {
            reset_zoom_at_center(state, rect.size());
        } else if zoom_in || zoom_out {
            step_zoom_at_center(state, rect.size(), if zoom_in { 1.0 } else { -1.0 });
        } else if let Some(fit_key) = ui.input(|i| {
            if !(i.modifiers.shift && !i.modifiers.command && !i.modifiers.alt) {
                return None;
            }
            if i.key_pressed(Key::Num1) || shifted_physical_key_pressed(i, Key::Num1) {
                Some(1)
            } else if i.key_pressed(Key::Num2) || shifted_physical_key_pressed(i, Key::Num2) {
                Some(2)
            } else if i.key_pressed(Key::Num3) || shifted_physical_key_pressed(i, Key::Num3) {
                Some(3)
            } else {
                None
            }
        }) {
            let fit_selection = fit_key != 1 && !state.selected.is_empty();
            let target: Vec<Value> = if fit_selection {
                elements
                    .iter()
                    .filter(|element| selected(element, &state.selected))
                    .cloned()
                    .collect()
            } else {
                elements.clone()
            };
            if zoom_fit_shortcut_enabled(fit_key, state.view_mode) {
                let fit_to_viewport = fit_key == 3;
                let fitted = if fit_to_viewport {
                    zoom_to_fit(&target, rect.size())
                } else {
                    zoom_to_fit_capped(&target, rect.size())
                };
                if let Some((zoom, pan)) = fitted {
                    state.zoom = zoom;
                    state.pan = pan;
                }
            }
        }
    }
    let pointer = response.interact_pointer_pos();
    let placing_library = state.library.pending.is_some();
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        state.library.pending = None;
    }
    let mut library_click_consumed = false;
    if !state.view_mode
        && response.clicked()
        && let Some(p) = pointer
        && let Some(entry) = state.library.pending.take()
        && let Some(copies) = entry["elements"].as_array()
    {
        let at = canvas_pos(p, rect, state);
        changed |= insert_clipboard_elements(
            &mut elements,
            &mut drawing,
            state,
            copies.clone(),
            entry["files"].clone(),
            at,
        );
        library_click_consumed = true;
    }

    if response.clicked()
        || response.secondary_clicked()
        || response.drag_started()
        || ui.input(|i| i.key_pressed(Key::Escape))
    {
        state.menu_open = false;
        state.extras_open = false;
        state.help_open = false;
        state.library.open = false;
        state.commands.close();
        state.link_edit = None;
    }
    if response.secondary_clicked()
        && let Some(p) = pointer
    {
        let stroke = active_stroke(state, &colors);
        changed |= finish_text(ui.ctx(), &mut elements, &drawing, state, stroke);
        let at = canvas_pos(p, rect, state);
        let index = elements.iter().rposition(|element| {
            if !visible(element) {
                return false;
            }
            let mut unlocked = element.clone();
            unlocked["locked"] = json!(false);
            interaction::selectable_at(&elements, &unlocked, state, at)
        });
        state.context_selection = index.is_some();
        state.context_position = at;
        if let Some(index) = index {
            let members = group_member_selection(&elements, index, state.editing_group.as_deref());
            if !members.iter().all(|id| state.selected.contains(id)) {
                state.selected = members;
            }
        }
        state.last_click = None;
    }
    egui::Popup::context_menu(&response)
        .frame(
            egui::Frame::popup(ui.style())
                .fill(chrome::surface(ui.visuals().dark_mode))
                .stroke(Stroke::new(1.0, chrome::border(ui.visuals().dark_mode)))
                .corner_radius(8.0),
        )
        .show(|ui| {
            changed |= context_menu::show(ui, &mut elements, &mut drawing, state);
        });
    // A key-up can share a frame with mouse-up across the plugin boundary.
    // Commit the modifiers held at release, even if the frame ends unmodified.
    let modifiers = ui.input(|input| {
        input
            .events
            .iter()
            .rev()
            .find_map(|event| match event {
                egui::Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers,
                    ..
                } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or(input.modifiers)
    });
    let alt = modifiers.alt;
    let shift_locked = modifiers.shift;
    let lock_segment = shift_locked
        && (state.tool == Tool::Line || state.arrow_type != xelements::ArrowType::Elbow);
    // While the crop editor owns an image its pointer gestures adjust the
    // crop window itself; clicking outside the image confirms and leaves.
    let mut crop_intercepted = false;
    if response.drag_started()
        && !placing_library
        && !ui.input(|i| i.pointer.secondary_down())
        && let Some(p) = pointer
        && let Some((crop_id, _, _)) = state.crop_edit.clone()
    {
        let start = canvas_pos(
            ui.input(|i| i.pointer.press_origin()).unwrap_or(p),
            rect,
            state,
        );
        let crop_element = elements
            .iter()
            .find(|element| element["id"].as_str() == Some(crop_id.as_str()));
        let crop_bounds = crop_element.map(unrotated_bounds);
        // Rotated images crop along their own axes: test the pointer in the
        // element's unrotated frame, exactly as upstream inverse-rotates it.
        // The drag baseline keeps the canvas-space start; the drag math
        // inverse-rotates the delta itself, which is the same transform.
        let angle = crop_element.map(element_angle).unwrap_or(0.0);
        let test_start =
            crop_bounds.map_or(start, |bounds| rotate_point(start, bounds.center(), -angle));
        if let Some(bounds) = crop_bounds {
            let handle = handles(bounds)
                .iter()
                .position(|h| h.distance(test_start) <= 7.0 / state.zoom);
            if let Some(handle) = handle.or(bounds.contains(test_start).then_some(8)) {
                state.drag = Some(Drag {
                    start,
                    move_origin: start,
                    baseline: elements.clone(),
                    original: elements.clone(),
                    copied: false,
                    index: None,
                    points: vec![start],
                    pan: false,
                    resize: None,
                    rotate: None,
                    selection_bounds: None,
                    linear_point: None,
                    linear_segment: None,
                    crop_handle: Some(handle as u8),
                    pressures: Vec::new(),
                    eraser_ids: Vec::new(),
                });
                crop_intercepted = true;
            } else {
                state.crop_edit = None;
            }
        } else {
            state.crop_edit = None;
        }
    }
    if response.drag_started()
        && !placing_library
        && !ui.input(|i| i.pointer.secondary_down())
        && !crop_intercepted
        && let Some(p) = pointer
    {
        state.extras_open = false;
        let start = canvas_pos(
            ui.input(|i| i.pointer.press_origin()).unwrap_or(p),
            rect,
            state,
        );
        let pan = state.view_mode
            || state.tool == Tool::Hand
            || ui.input(|i| i.pointer.middle_down() || i.key_down(Key::Space));
        let mut linear_insert_original = None;
        let mut linear_point = if !pan && state.tool == Tool::Select {
            hit_linear_control(&elements, state, start)
        } else {
            None
        };
        let mut linear_segment = None;
        if linear_point.is_none()
            && !pan
            && state.tool == Tool::Select
            && let Some((id, segment)) = hit_segment_handle(&elements, state, start, true)
        {
            state.selected_points.clear();
            state.selected = vec![id.clone()];
            linear_segment = Some((id, segment));
        }
        if linear_point.is_none()
            && linear_segment.is_none()
            && !pan
            && state.tool == Tool::Select
            && let Some((id, segment)) = hit_segment_handle(&elements, state, start, false)
        {
            let before_insert = elements.clone();
            let inserted = elements
                .iter_mut()
                .find(|element| element["id"].as_str() == Some(id.as_str()))
                .and_then(|element| insert_linear_midpoint(element, segment));
            if let Some(point_index) = inserted {
                linear_insert_original = Some(before_insert);
                state.point_edit = Some(id.clone());
                state.selected_points = vec![point_index];
                state.selected = vec![id.clone()];
                linear_point = Some((id, point_index));
            }
        }
        let index = elements
            .iter()
            .rposition(|e| interaction::selectable_at(&elements, e, state, start));
        if let Some((id, index)) = &linear_point
            && state.point_edit.as_ref() == Some(id)
            && !state.selected_points.contains(index)
        {
            state.selected_points = vec![*index];
        }
        let mut selection = transform_box(&elements, state);
        let rotate = if !pan && state.tool == Tool::Select && state.point_edit.is_none() {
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
        let resize =
            if !pan && state.tool == Tool::Select && rotate.is_none() && state.point_edit.is_none()
            {
                selection.and_then(|r| selection_resize_handle(r, start, state.zoom))
            } else {
                None
            };
        if !pan
            && state.tool == Tool::Select
            && resize.is_none()
            && rotate.is_none()
            && linear_point.is_none()
            && linear_segment.is_none()
        {
            if selection.is_some_and(|r| r.contains(start)) && !shift_locked {
                // Excalidraw gives the existing selection precedence inside its
                // bounds, even where a newer unselected element overlaps it.
            } else if let Some(index) = index {
                let members =
                    group_member_selection(&elements, index, state.editing_group.as_deref());
                if !members.is_empty()
                    && !members
                        .iter()
                        .all(|id| state.selected.iter().any(|selected| selected == id))
                {
                    if !shift_locked {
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
            selection = transform_box(&elements, state);
        }
        let original = linear_insert_original.unwrap_or_else(|| elements.clone());
        let mut baseline = elements.clone();
        let mut copied = false;
        if alt
            && !pan
            && state.tool == Tool::Select
            && resize.is_none()
            && rotate.is_none()
            && linear_point.is_none()
            && linear_segment.is_none()
            && (index.is_some() || selection.is_some_and(|r| r.contains(start)))
            && let Some(with_copies) = drag_copy_baseline(&original, &state.selected)
        {
            baseline = with_copies;
            copied = true;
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
            linear_point,
            linear_segment,
            crop_handle: None,
            pressures: Vec::new(),
            eraser_ids: Vec::new(),
        });
    }
    if let Some(p) = pointer {
        let mut current = canvas_pos(p, rect, state);
        let style_width = state.width;
        let style_stroke = active_stroke(state, &colors);
        let style_fill = active_fill(state, &fills);
        let style_controls = StyleControls::from_state(state);
        let pointer_samples = ui.input(|input| {
            let events = &input.events;
            let first = events
                .iter()
                .position(|event| {
                    matches!(
                        event,
                        egui::Event::PointerButton {
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            ..
                        }
                    )
                })
                .map_or(0, |i| i + 1);
            let mut samples = Vec::new();
            let mut released = false;
            for event in &events[first..] {
                match event {
                    egui::Event::PointerMoved(p) => samples.push(canvas_pos(*p, rect, state)),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        ..
                    } => {
                        samples.push(canvas_pos(*pos, rect, state));
                        released = true;
                        break;
                    }
                    _ => {}
                }
            }
            if !released {
                samples.push(current);
            }
            samples
        });
        if state.tool == Tool::Freedraw
            && let Some(last) = pointer_samples.last()
        {
            current = *last;
        }
        let forces = if state.tool == Tool::Freedraw {
            ui.input(|input| {
                input
                    .events
                    .iter()
                    .filter_map(|event| match event {
                        egui::Event::Touch {
                            pos,
                            force: Some(force),
                            phase: egui::TouchPhase::Move | egui::TouchPhase::Start,
                            ..
                        } if force.is_finite() => {
                            Some((canvas_pos(*pos, rect, state), force.clamp(0., 1.)))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            })
        } else {
            vec![]
        };
        if let Some(drag) = state.drag.as_mut() {
            if drag.pan {
                state.pan += response.drag_delta();
            } else if response.dragged() || response.drag_stopped() {
                let start = drag.start;
                let index = drag.index;
                let moving_selection = state.tool == Tool::Select
                    && drag.resize.is_none()
                    && drag.rotate.is_none()
                    && drag.linear_point.is_none()
                    && drag.linear_segment.is_none()
                    && (index.is_some()
                        || drag.selection_bounds.is_some_and(|r| r.contains(start)));
                if moving_selection && alt && !drag.copied {
                    duplicate_dragged_selection(&mut elements, drag, &state.selected);
                }
                if let Some(handle) = drag.crop_handle.map(usize::from) {
                    elements = drag.baseline.clone();
                    if let Some((crop_id, natural_w, natural_h)) = state.crop_edit.clone()
                        && let Some(element) = elements
                            .iter_mut()
                            .find(|element| element["id"].as_str() == Some(crop_id.as_str()))
                    {
                        let crop = element["crop"].clone();
                        let object = crop.as_object();
                        let cx = object.and_then(|crop| crop["x"].as_f64()).unwrap_or(0.0) as f32;
                        let cy = object.and_then(|crop| crop["y"].as_f64()).unwrap_or(0.0) as f32;
                        let cw = object
                            .and_then(|crop| crop["width"].as_f64())
                            .unwrap_or(natural_w as f64) as f32;
                        let ch = object
                            .and_then(|crop| crop["height"].as_f64())
                            .unwrap_or(natural_h as f64) as f32;
                        let element_x = number(element, "x");
                        let element_y = number(element, "y");
                        let element_w = number(element, "width").max(1.0);
                        let scale = (element_w / cw.max(1.0)).max(0.001);
                        // Excalidraw's MINIMAL_CROP_SIZE is 10, and an image
                        // already smaller than that crops no smaller.
                        let minimum_w = 10.0_f32.min(cw);
                        let minimum_h = 10.0_f32.min(ch);
                        // Inverse-rotating the delta puts the drag in the
                        // element's own frame, so a rotated crop follows the
                        // pointer along the image axes like upstream.
                        let delta = rotate_delta(current - start, -element_angle(element));
                        let (mut x, mut y, mut w, mut h) = (cx, cy, cw, ch);
                        if handle == 8 {
                            // Dragging inside the crop pulls the image with the
                            // pointer, so the window slides the other way over the
                            // natural image; the element itself stays where it is.
                            x = (cx - delta.x / scale).clamp(0.0, (natural_w - cw).max(0.0));
                            y = (cy - delta.y / scale).clamp(0.0, (natural_h - ch).max(0.0));
                        } else {
                            let left = matches!(handle, 0 | 6 | 7);
                            let right = matches!(handle, 2..=4);
                            let top = matches!(handle, 0..=2);
                            let bottom = matches!(handle, 4..=6);
                            if right {
                                let max_w = (natural_w - cx).max(minimum_w);
                                w = (cw + delta.x / scale).clamp(minimum_w, max_w);
                            }
                            if left {
                                let shift = (delta.x / scale).clamp(-cx, cw - minimum_w);
                                x = cx + shift;
                                w = cw - shift;
                            }
                            if bottom {
                                let max_h = (natural_h - cy).max(minimum_h);
                                h = (ch + delta.y / scale).clamp(minimum_h, max_h);
                            }
                            if top {
                                let shift = (delta.y / scale).clamp(-cy, ch - minimum_h);
                                y = cy + shift;
                                h = ch - shift;
                            }
                            // The crop always fills the element: resize the element
                            // in lockstep so the crop scale never changes. Rotated
                            // elements pin the crop in world space by revolving the
                            // new center around the old one, the upstream transform.
                            let element_h = number(element, "height").max(1.0);
                            let next_x = element_x + (x - cx) * scale;
                            let next_y = element_y + (y - cy) * scale;
                            let next_w = w * scale;
                            let next_h = h * scale;
                            let angle = element_angle(element);
                            let (next_x, next_y) = if angle.abs() > f32::EPSILON {
                                let old_center = egui::pos2(
                                    element_x + element_w / 2.0,
                                    element_y + element_h / 2.0,
                                );
                                let new_center =
                                    egui::pos2(next_x + next_w / 2.0, next_y + next_h / 2.0);
                                let revolved = rotate_point(new_center, old_center, angle);
                                (revolved.x - next_w / 2.0, revolved.y - next_h / 2.0)
                            } else {
                                (next_x, next_y)
                            };
                            element["x"] = json!(next_x);
                            element["y"] = json!(next_y);
                            element["width"] = json!(next_w);
                            element["height"] = json!(next_h);
                        }
                        element["crop"] = json!({
                            "x": x,
                            "y": y,
                            "width": w,
                            "height": h,
                            "naturalWidth": natural_w,
                            "naturalHeight": natural_h,
                        });
                    }
                } else if state.tool == Tool::Recognize {
                    ink::append(drag, &pointer_samples, &[]);
                } else if state.tool == Tool::Laser {
                    drag.points.push(current);
                    state.laser_trail.push((current, Instant::now()));
                    ui.ctx().request_repaint();
                } else if state.tool == Tool::Eraser {
                    let unerase = alt;
                    let previous = drag.points.last().copied().unwrap_or(start);
                    apply_eraser_hit(
                        &mut drag.eraser_ids,
                        &elements,
                        previous,
                        current,
                        state.zoom,
                        unerase,
                    );
                    drag.points.clear();
                    drag.points.push(current);
                } else if state.tool == Tool::Select
                    && let Some(control) = drag.linear_segment.clone()
                {
                    elements = drag.baseline.clone();
                    if let Some(element) = elements
                        .iter_mut()
                        .find(|element| element["id"].as_str() == Some(control.0.as_str()))
                    {
                        normalize_elbow_points(element);
                        let delta = rotate_delta(current - start, -element_angle(element));
                        move_elbow_segment(element, control.1, delta);
                        sync_container_texts(ui.ctx(), &mut elements, &drag.original);
                    }
                } else if state.tool == Tool::Select
                    && let Some(control) = drag.linear_point.clone()
                {
                    elements = drag.baseline.clone();
                    if let Some(index) = elements
                        .iter()
                        .position(|element| element["id"].as_str() == Some(control.0.as_str()))
                    {
                        let element = &elements[index];
                        let endpoint = control.1 == 0
                            || element["points"]
                                .as_array()
                                .is_some_and(|p| p.len() == control.1 + 1);
                        let at = if endpoint
                            && element["type"] == "arrow"
                            && !shift_locked
                            && state.arrow_binding
                        {
                            arrow_tip(&elements, current, state.zoom, state.snap_midpoints)
                        } else {
                            current
                        };
                        if state.selected_points.len() > 1 {
                            let delta = rotate_delta(at - start, -element_angle(element));
                            let mut points = linear_absolute_points(element);
                            for i in &state.selected_points {
                                if let Some(p) = points.get_mut(*i) {
                                    *p += delta;
                                }
                            }
                            if element["polygon"] == true && points.len() >= 4 {
                                let last = points.len() - 1;
                                if state.selected_points.contains(&last) {
                                    points[0] = points[last];
                                } else {
                                    points[last] = points[0];
                                }
                            }
                            write_linear_points(&mut elements[index], points);
                        } else {
                            move_linear_control(&mut elements[index], control.1, at, shift_locked);
                        }
                        sync_container_texts(ui.ctx(), &mut elements, &drag.original);
                    }
                } else if state.tool == Tool::Select
                    && let Some(rotate) = &drag.rotate
                {
                    elements = drag.baseline.clone();
                    let mut delta = normalized_angle(
                        pointer_angle(rotate.center, current) - rotate.start_angle,
                    );
                    if shift_locked {
                        let initial = if state.selected.len() == 1 {
                            elements
                                .iter()
                                .find(|e| selected(e, &state.selected))
                                .map_or(0.0, element_angle)
                        } else {
                            0.0
                        };
                        delta = constraints::snap_angle(initial + delta) - initial;
                    }
                    for e in elements.iter_mut().filter(|e| selected(e, &state.selected)) {
                        let center = rotation_center(e);
                        let moved = rotate_point(center, rotate.center, delta);
                        let shift = moved - center;
                        e["angle"] = json!(normalized_angle(element_angle(e) + delta));
                        e["x"] = json!(number(e, "x") + shift.x);
                        e["y"] = json!(number(e, "y") + shift.y);
                    }
                    xbinding::refresh_bound_arrows(&mut elements, &state.selected);
                    sync_container_texts(ui.ctx(), &mut elements, &drag.baseline);
                } else if state.tool == Tool::Select
                    && let Some(handle) = drag.resize
                    && let Some(from) = drag.selection_bounds
                {
                    let to = resized_bounds(from, handle, current - start, alt, shift_locked);
                    elements = drag.baseline.clone();
                    for e in elements.iter_mut().filter(|e| selected(e, &state.selected)) {
                        resize_element(e, from, to);
                    }
                    xbinding::refresh_bound_arrows(&mut elements, &state.selected);
                    sync_container_texts(ui.ctx(), &mut elements, &drag.baseline);
                } else if state.tool == Tool::Select
                    && (index.is_some() || drag.selection_bounds.is_some_and(|r| r.contains(start)))
                {
                    elements = drag.baseline.clone();
                    let ctrl = modifiers.ctrl;
                    let object_snap = (state.snap_objects && !ctrl)
                        || (!state.snap_objects && ctrl && !state.grid);
                    let (movement, guides) = snapped_selection_movement(
                        &drag.baseline,
                        &state.selected,
                        current - drag.move_origin,
                        state.grid,
                        object_snap,
                        state.zoom,
                        shift_locked,
                    );
                    state.guides = guides;
                    let moved =
                        xelements::selection_with_frame_children(&elements, &state.selected);
                    for e in elements.iter_mut().filter(|e| selected(e, &moved)) {
                        e["x"] = json!(number(e, "x") + movement.x);
                        e["y"] = json!(number(e, "y") + movement.y);
                    }
                    xbinding::translate_bound_arrows(
                        &mut elements,
                        &moved,
                        xgeometry::Point::new(movement.x, movement.y),
                        &moved,
                    );
                    xbinding::refresh_bound_arrows(&mut elements, &moved);
                    sync_container_texts(ui.ctx(), &mut elements, &drag.baseline);
                } else if matches!(state.tool, Tool::Select | Tool::Lasso) {
                    let hits = if state.tool == Tool::Lasso {
                        ink::append(drag, &pointer_samples, &[]);
                        ink::lasso(&elements, &drag.points)
                    } else {
                        marquee_select(&elements, Rect::from_two_pos(start, current))
                    };
                    let mut ids = Vec::new();
                    for (index, _) in elements
                        .iter()
                        .enumerate()
                        .filter(|(_, element)| selected(element, &hits))
                    {
                        for id in
                            group_member_selection(&elements, index, state.editing_group.as_deref())
                        {
                            if !ids.contains(&id) {
                                ids.push(id);
                            }
                        }
                    }
                    state.selected = ids;
                } else if matches!(
                    state.tool,
                    Tool::Rect
                        | Tool::Diamond
                        | Tool::Ellipse
                        | Tool::Arrow
                        | Tool::Line
                        | Tool::Freedraw
                        | Tool::Frame
                ) {
                    if state.tool == Tool::Freedraw {
                        ink::append(drag, &pointer_samples, &forces);
                    }
                    let previous_draft = elements
                        .last()
                        .filter(|e| !drag.baseline.iter().any(|old| old["id"] == e["id"]))
                        .map(|e| (e["id"].clone(), e["seed"].clone()));
                    elements = drag.baseline.clone();
                    let kind = match state.tool {
                        Tool::Rect => "rectangle",
                        Tool::Diamond => "diamond",
                        Tool::Ellipse => "ellipse",
                        Tool::Arrow => "arrow",
                        Tool::Line => "line",
                        Tool::Frame => "frame",
                        _ => "freedraw",
                    };
                    let linear = matches!(state.tool, Tool::Arrow | Tool::Line | Tool::Freedraw);
                    let shape = constraints::shape(start, current, shift_locked, alt);
                    let origin = if linear { start } else { shape.min };
                    let mut e = new_element(kind, origin, style_stroke, style_width);
                    if let Some((id, seed)) = previous_draft {
                        e["id"] = id;
                        e["seed"] = seed;
                    }
                    apply_style_controls(
                        &mut e,
                        &style_controls,
                        style_stroke,
                        if kind == "frame" { None } else { style_fill },
                    );
                    if linear {
                        let points = if state.tool == Tool::Freedraw {
                            drag.points.clone()
                        } else if lock_segment {
                            vec![start, constraints::linear(start, current, None)]
                        } else {
                            let end = if state.arrow_binding && state.tool == Tool::Arrow {
                                arrow_tip(&elements, current, state.zoom, state.snap_midpoints)
                            } else {
                                current
                            };
                            vec![start, end]
                        };
                        write_linear_points(&mut e, points);
                        if !drag.pressures.is_empty() {
                            e["pressures"] = json!(drag.pressures);
                            e["simulatePressure"] = json!(false);
                        }
                    } else {
                        e["width"] = json!(shape.width());
                        e["height"] = json!(shape.height());
                    }
                    let id = e["id"].as_str().unwrap_or_default().to_owned();
                    elements.push(e);
                    state.selected = vec![id];
                }
            }
        }
    }
    if response.drag_stopped()
        && let Some(mut drag) = state.drag.take()
    {
        state.guides.clear();
        if state.tool == Tool::Recognize && !drag.pan {
            let style = StyleControls::from_state(state);
            let stroke = active_stroke(state, &colors);
            let fill = active_fill(state, &fills);
            let shape = ink::recognize(&drag.points, &style, stroke, fill).unwrap_or_else(|| {
                let mut e = new_element("freedraw", drag.start, stroke, style.width);
                apply_style_controls(&mut e, &style, stroke, fill);
                write_linear_points(&mut e, drag.points.clone());
                e
            });
            elements.push(shape);
            state.selected.clear();
        }
        if state.tool == Tool::Lasso && !state.tool_locked {
            state.tool = Tool::Select;
        }
        if state.tool == Tool::Freedraw {
            for e in elements.iter_mut().filter(|e| selected(e, &state.selected)) {
                e["lastCommittedPoint"] = e["points"]
                    .as_array()
                    .and_then(|p| p.last())
                    .cloned()
                    .unwrap_or(Value::Null);
            }
        }
        if state.tool == Tool::Eraser && !drag.eraser_ids.is_empty() {
            let removal = deletion_ids(&elements, &drag.eraser_ids);
            elements.retain(|element| !selected(element, &removal));
            xbinding::drop_bindings_to(&mut elements, &removal);
            drag.eraser_ids.clear();
        }
        if elements != drag.original {
            if state.tool == Tool::Select && drag.linear_point.is_none() {
                let moved = xelements::selection_with_frame_children(&elements, &state.selected);
                if state.arrow_binding {
                    xbinding::bind_selected_arrows(
                        &mut elements,
                        &moved,
                        8.0 / state.zoom.max(0.1),
                    );
                }
            }
            if state.tool == Tool::Arrow
                && state.arrow_binding
                && let Some(arrow_id) = state.selected.first().cloned()
            {
                xbinding::bind_arrow_endpoints(
                    &mut elements,
                    &arrow_id,
                    (8.0 / state.zoom.max(0.1)).max(8.0),
                );
            }
            if let Some((arrow_id, point_index)) = &drag.linear_point
                && elements
                    .iter()
                    .find(|element| element["id"].as_str() == Some(arrow_id.as_str()))
                    .and_then(|element| element["points"].as_array())
                    .is_some_and(|points| {
                        *point_index == 0
                            || *point_index + 1 == points.len()
                            || state
                                .selected_points
                                .iter()
                                .any(|i| *i == 0 || *i + 1 == points.len())
                    })
            {
                if state.arrow_binding {
                    xbinding::bind_arrow_endpoints(
                        &mut elements,
                        arrow_id,
                        (8.0 / state.zoom.max(0.1)).max(8.0),
                    );
                } else {
                    if *point_index == 0 || state.selected_points.contains(&0) {
                        xbinding::detach_endpoint(&mut elements, arrow_id, true);
                    }
                    if let Some(last) = elements
                        .iter()
                        .find(|e| e["id"] == arrow_id.as_str())
                        .and_then(|e| e["points"].as_array())
                        .and_then(|p| p.len().checked_sub(1))
                        && (*point_index == last || state.selected_points.contains(&last))
                    {
                        xbinding::detach_endpoint(&mut elements, arrow_id, false);
                    }
                }
                sync_container_texts(ui.ctx(), &mut elements, &drag.original);
            }
            remember(
                state,
                Snapshot {
                    elements: drag.original,
                    files: drawing.data.get("files").cloned(),
                    app_state: drawing.data.get("appState").cloned(),
                },
            );
            changed = true;
            if !state.tool_locked
                && !matches!(state.tool, Tool::Select | Tool::Freedraw | Tool::Recognize)
            {
                state.tool = Tool::Select;
            }
            if state.tool == Tool::Freedraw || (state.tool_locked && state.tool != Tool::Select) {
                state.selected.clear();
            }
        }
    }
    let mut linear_click_consumed = false;
    let mut extension = None;
    if editing_action_available(state)
        && state.tool == Tool::Select
        && state.point_edit.is_some()
        && state.drag.is_none()
        && let Some(p) = pointer.or_else(|| response.hover_pos())
    {
        let at = canvas_pos(p, rect, state);
        if let Some((id, index)) = hit_linear_control(&elements, state, at)
            && state.point_edit.as_ref() == Some(&id)
        {
            if response.clicked() {
                if shift_locked {
                    if state.selected_points.contains(&index) {
                        state.selected_points.retain(|i| *i != index);
                    } else {
                        state.selected_points.push(index);
                    }
                } else {
                    state.selected_points = vec![index];
                }
                linear_click_consumed = true;
            }
        } else if alt
            && let Some(line) = interaction::extend_line(&elements, state, at, shift_locked)
        {
            if response.clicked() {
                let before = elements.clone();
                let end = line["points"].as_array().unwrap().len() - 1;
                interaction::replace_line(&mut elements, state, line, vec![end], true);
                sync_container_texts(ui.ctx(), &mut elements, &before);
                remember(state, snapshot(&before, &drawing));
                changed = true;
                linear_click_consumed = true;
            } else {
                extension = Some(line);
            }
        } else if response.clicked() {
            state.selected_points.clear();
        }
    }
    if editing_action_available(state)
        && response.clicked()
        && state.tool == Tool::Select
        && state.point_edit.is_none()
        && alt
        && let Some(p) = pointer
    {
        let at = canvas_pos(p, rect, state);
        if let Some((id, segment)) = hit_segment_handle(&elements, state, at, false) {
            let before = elements.clone();
            if let Some(element) = elements
                .iter_mut()
                .find(|element| element["id"].as_str() == Some(id.as_str()))
                && let Some(index) = insert_linear_midpoint(element, segment)
            {
                state.point_edit = Some(id.clone());
                state.selected_points = vec![index];
                state.selected = vec![id];
                sync_container_texts(ui.ctx(), &mut elements, &before);
                remember(state, snapshot(&before, &drawing));
                changed = true;
                linear_click_consumed = true;
            }
        }
    }
    if state.view_mode
        && (response.clicked() || response.drag_stopped())
        && !state.selected.is_empty()
    {
        state.selected.clear();
    }
    if !state.view_mode
        && !linear_click_consumed
        && !library_click_consumed
        && (response.clicked() || response.double_clicked())
        && let Some(p) = pointer
    {
        let p = canvas_pos(p, rect, state);
        if let Some((crop_id, _, _)) = state.crop_edit.clone()
            && !response.double_clicked()
        {
            // The containment test shares the drag's inverse-rotated frame, so
            // clicking inside a rotated crop stays in the editor.
            let inside = elements
                .iter()
                .find(|element| element["id"].as_str() == Some(crop_id.as_str()))
                .map(|element| {
                    let bounds = unrotated_bounds(element);
                    let local = rotate_point(p, bounds.center(), -element_angle(element));
                    bounds.contains(local)
                })
                .unwrap_or(false);
            if !inside {
                state.crop_edit = None;
            }
        }
        if state.tool == Tool::Select
            && response.double_clicked()
            && let Some(index) = frame_actions::title_at(&elements, p, state.zoom)
        {
            let frame = &elements[index];
            state.frame_title = Some((
                frame["id"].as_str().unwrap_or_default().into(),
                frame["name"].as_str().unwrap_or("Frame").into(),
                true,
            ));
        } else if state.text_position.is_some() {
            let stroke = active_stroke(state, &colors);
            if finish_text(ui.ctx(), &mut elements, &drawing, state, stroke) {
                changed = true;
            }
            if !elements
                .iter()
                .any(|e| visible(e) && hit_in_frame(&elements, e, p, state.zoom))
            {
                state.selected.clear();
                state.point_edit = None;
                state.selected_points.clear();
                state.editing_group = None;
            }
        } else {
            let index = elements.iter().rposition(|e| {
                interaction::selectable_at(&elements, e, state, p)
                    || (response.double_clicked()
                        && xelements::shape(e)
                        && visible(e)
                        && hit_in_frame(&elements, e, p, state.zoom)
                        && p.distance(label_bounds(e).center()) < 30.0)
            });
            match state.tool {
                Tool::Select => {
                    if let Some(index) = index {
                        if state.editing_group.as_deref().is_some_and(|group| {
                            !elements[index]["groupIds"]
                                .as_array()
                                .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(group)))
                        }) {
                            state.editing_group = None;
                        }
                        let members = group_member_selection(
                            &elements,
                            index,
                            state.editing_group.as_deref(),
                        );
                        let id = elements[index]["id"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned();
                        if shift_locked {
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
                        if double_click && !alt {
                            let element_type = elements[index]["type"].as_str().unwrap_or("");
                            state.point_edit = None;
                            state.selected_points.clear();
                            let groups = elements[index]["groupIds"]
                                .as_array()
                                .cloned()
                                .unwrap_or_default();
                            let outer = state
                                .editing_group
                                .as_deref()
                                .and_then(|group| {
                                    groups
                                        .iter()
                                        .position(|value| value.as_str() == Some(group))
                                })
                                .unwrap_or(groups.len());
                            if outer > 0 {
                                state.editing_group = groups[outer - 1].as_str().map(str::to_owned);
                                state.selected = group_member_selection(
                                    &elements,
                                    index,
                                    state.editing_group.as_deref(),
                                );
                            } else if state.selected.len() == 1
                                && (element_type == "line"
                                    || (element_type == "arrow"
                                        && modifiers.command
                                        && xelements::arrow_type(&elements[index])
                                            != xelements::ArrowType::Elbow))
                            {
                                state.point_edit = Some(id.clone());
                                state.selected_points = hit_linear_control(&elements, state, p)
                                    .map(|(_, index)| index)
                                    .into_iter()
                                    .collect();
                            } else if matches!(
                                element_type,
                                "text"
                                    | "rectangle"
                                    | "diamond"
                                    | "ellipse"
                                    | "stickynote"
                                    | "arrow"
                            ) {
                                interaction::edit_text(&elements, state, Some(&elements[index]), p);
                            } else if element_type == "image" && state.crop_edit.is_none() {
                                let natural = elements[index]["fileId"]
                                    .as_str()
                                    .and_then(|file_id| drawing.data["files"].get(file_id))
                                    .and_then(|file| file["dataURL"].as_str())
                                    .and_then(rustidian::assets::data_image_uri)
                                    .and_then(|uri| rustidian::assets::data_image(&uri))
                                    .and_then(|(bytes, _)| image::load_from_memory(&bytes).ok())
                                    .map(|decoded| {
                                        (decoded.width() as f32, decoded.height() as f32)
                                    });
                                if let Some((natural_width, natural_height)) = natural {
                                    state.crop_edit =
                                        Some((id.to_owned(), natural_width, natural_height));
                                    state.selected = vec![id.to_owned()];
                                }
                            }
                        }
                    } else {
                        state.selected.clear();
                        state.point_edit = None;
                        state.selected_points.clear();
                        state.editing_group = None;
                        state.last_click = None;
                        if response.double_clicked() && !alt {
                            interaction::edit_text(&elements, state, None, p);
                        }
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
                        xbinding::drop_bindings_to(&mut elements, &removal);
                        remember(state, snapshot(&before, &drawing));
                        changed = true;
                    }
                }
                Tool::Freedraw => {
                    remember(state, snapshot(&elements, &drawing));
                    let mut element =
                        new_element("freedraw", p, active_stroke(state, &colors), state.width);
                    apply_style_controls(
                        &mut element,
                        &StyleControls::from_state(state),
                        active_stroke(state, &colors),
                        None,
                    );
                    element["width"] = json!(0.0001);
                    element["height"] = json!(0.0001);
                    element["points"] = json!([[0.0, 0.0], [0.0001, 0.0001]]);
                    element["lastCommittedPoint"] = json!([0.0001, 0.0001]);
                    state.selected.clear();
                    elements.push(element);
                    changed = true;
                }
                Tool::Bucket => {
                    let color = active_fill(state, &fills).unwrap_or(fills[1]);
                    changed |= ink::bucket(&mut elements, &drawing, state, p, color);
                }
                Tool::Sticky => {
                    labels::sticky(&mut elements, &drawing, state, p);
                    changed = true;
                }
                Tool::Text => {
                    let target = interaction::text_target(&elements, state, p, modifiers.command);
                    interaction::edit_text(&elements, state, target, p);
                    if state.text_id.is_some() {
                        state.text_click = Some(p);
                    }
                }
                Tool::Arrow | Tool::Line => {
                    let arrow = state.tool == Tool::Arrow;
                    let p = if lock_segment
                        && let Some(last) =
                            state.linear_draft.as_ref().and_then(|d| d.points.last())
                    {
                        constraints::linear(*last, p, None)
                    } else if arrow && state.arrow_binding && state.linear_draft.is_some() {
                        arrow_tip(&elements, p, state.zoom, state.snap_midpoints)
                    } else {
                        p
                    };
                    if response.double_clicked() {
                        if let Some(draft) = state.linear_draft.as_mut() {
                            push_linear_draft_point(draft, p, state.zoom);
                        }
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
                                color: active_stroke(state, &colors),
                                seed: fastrand::u32(..),
                            });
                        } else if let Some(draft) = state.linear_draft.as_mut() {
                            push_linear_draft_point(draft, p, state.zoom);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let mut contours = contours::Batch::default();
    let outer_clip = ui.clip_rect();
    ui.shrink_clip_rect(rect);
    let erasing = state
        .drag
        .as_ref()
        .filter(|drag| !drag.eraser_ids.is_empty())
        .map(|drag| deletion_ids(&elements, &drag.eraser_ids));
    let clips = PaintClips::new(&elements);
    for element in &elements {
        let faded = erasing
            .as_ref()
            .filter(|ids| selected(element, ids))
            .map(|_| {
                let mut preview = element.clone();
                preview["opacity"] = json!(opacity_factor(element) * 20.0);
                preview
            });
        let element = extension
            .as_ref()
            .filter(|line| line["id"] == element["id"])
            .or(faded.as_ref())
            .unwrap_or(element);
        if state.text_id.is_some() && state.text_id.as_deref() == element["id"].as_str() {
            continue;
        }
        let screen_rect = |r: Rect| {
            Rect::from_min_max(
                screen_pos(r.min, rect, state),
                screen_pos(r.max, rect, state),
            )
        };
        let frame = clips.frame(element).map(screen_rect);
        let label = clips.arrow_label(element);
        let canvas_clip = rect.intersect(ui.clip_rect());
        let mut paint_clipped = |clip: Rect| {
            if clip.is_positive() {
                ui.scope(|ui| {
                    ui.set_clip_rect(clip);
                    paint_element(
                        ui,
                        rect,
                        state,
                        element,
                        &drawing.data["files"],
                        &mut contours,
                    );
                });
            }
        };
        if let Some(label) = label {
            // Clip only this arrow, leaving underlying shapes and grid visible.
            let outer = frame.unwrap_or(rect).intersect(canvas_clip);
            let gap = screen_rect(bounds(label))
                .expand(xexport::ARROW_LABEL_PADDING * state.zoom)
                .intersect(outer);
            if gap.is_positive() {
                for (left, top, right, bottom) in [
                    (outer.left(), outer.top(), outer.right(), gap.top()),
                    (outer.left(), gap.bottom(), outer.right(), outer.bottom()),
                    (outer.left(), gap.top(), gap.left(), gap.bottom()),
                    (gap.right(), gap.top(), outer.right(), gap.bottom()),
                ] {
                    paint_clipped(Rect::from_min_max(
                        egui::pos2(left, top),
                        egui::pos2(right, bottom),
                    ));
                }
            } else {
                paint_clipped(outer);
            }
        } else if let Some(frame) = frame {
            paint_clipped(frame.intersect(canvas_clip));
        } else {
            paint_element(
                ui,
                rect,
                state,
                element,
                &drawing.data["files"],
                &mut contours,
            );
        }
    }
    if state.tool == Tool::Recognize
        && let Some(drag) = &state.drag
        && !drag.pan
    {
        painter.add(egui::Shape::line(
            drag.points
                .iter()
                .map(|p| screen_pos(*p, rect, state))
                .collect(),
            Stroke::new(state.width * state.zoom, active_stroke(state, &colors)),
        ));
    }
    if state.tool == Tool::Lasso
        && let Some(drag) = &state.drag
        && drag.points.len() >= 2
    {
        let line = Stroke::new(1.5, Color32::from_rgb(105, 96, 226));
        // The first drag sample can be a two-point path. The preview also
        // returns to its first coordinate before mouse-up. Neither case
        // should send a degenerate closed stroke to the renderer.
        for pair in drag.points.windows(2) {
            painter.line_segment(
                [
                    screen_pos(pair[0], rect, state),
                    screen_pos(pair[1], rect, state),
                ],
                line,
            );
        }
        let last = drag.points[drag.points.len() - 1];
        if drag.points.len() > 2 && last.distance(drag.start) > 0.01 {
            painter.line_segment(
                [
                    screen_pos(last, rect, state),
                    screen_pos(drag.start, rect, state),
                ],
                line,
            );
        }
    }
    if let Some(flow) = &state.flow {
        for element in &flow.elements {
            paint_element(
                ui,
                rect,
                state,
                element,
                &drawing.data["files"],
                &mut contours,
            );
        }
    }
    contours.finish();
    ui.set_clip_rect(outer_clip);
    state
        .laser_trail
        .retain(|(_, when)| when.elapsed().as_secs_f32() < 1.1);
    if state.laser_trail.len() > 1 {
        ui.ctx().request_repaint();
        for segment in state.laser_trail.windows(2) {
            let age = segment[1].1.elapsed().as_secs_f32();
            let alpha = ((1.1 - age) / 1.1 * 220.0).clamp(0.0, 220.0) as u8;
            painter.line_segment(
                [
                    screen_pos(segment[0].0, rect, state),
                    screen_pos(segment[1].0, rect, state),
                ],
                Stroke::new(
                    4.0 * state.zoom,
                    Color32::from_rgba_unmultiplied(240, 62, 62, alpha),
                ),
            );
        }
    }
    if let Some(draft) = &state.linear_draft {
        let mut points = draft.points.clone();
        if let Some(p) = pointer.or_else(|| response.hover_pos()) {
            let mut p = canvas_pos(p, rect, state);
            if lock_segment && let Some(last) = points.last() {
                p = constraints::linear(*last, p, None);
            } else if draft.arrow && state.arrow_binding {
                p = arrow_tip(&elements, p, state.zoom, state.snap_midpoints);
            }
            if points
                .last()
                .is_none_or(|last| last.distance(p) > 1.0 / state.zoom)
            {
                points.push(p);
            }
        }
        if points.len() >= 2 {
            let element = linear_draft_element(draft, points, state, state.width);
            paint(ui, rect, state, &element, &drawing.data["files"]);
        }
    }
    for (start, end) in &state.guides {
        painter.line_segment(
            [
                screen_pos(*start, rect, state),
                screen_pos(*end, rect, state),
            ],
            Stroke::new(1.0, Color32::from_rgb(105, 101, 219)),
        );
    }
    for element in elements.iter().filter(|element| {
        state.text_position.is_none()
            && state.selected.len() == 1
            && element["locked"] != true
            && matches!(element["type"].as_str(), Some("line" | "arrow"))
            && visible(element)
            && selected(element, &state.selected)
    }) {
        let id = element["id"].as_str().unwrap_or_default();
        let editing = state.point_edit.as_deref() == Some(id);
        let points = linear_absolute_points(element);
        let arrow_type = xelements::arrow_type(element);
        let accent = Color32::from_rgb(105, 101, 219);
        for (index, point) in points.iter().enumerate() {
            if !point_handle(element, editing, index, points.len()) {
                continue;
            }
            let screen = screen_pos(transformed_point(element, *point), rect, state);
            let chosen = editing && state.selected_points.contains(&index);
            painter.circle_filled(
                screen,
                if editing { 10.0 } else { 5.0 },
                if chosen { accent } else { Color32::WHITE },
            );
            painter.circle_stroke(
                screen,
                if editing { 10.0 } else { 5.0 },
                Stroke::new(1.4, accent),
            );
        }
        {
            let midpoint_source = if arrow_type == xelements::ArrowType::Elbow {
                linear_render_points(&points, element)
            } else {
                points.clone()
            };
            let model = model_points(&midpoint_source);
            for segment in 0..model.len().saturating_sub(1) {
                if let Some(mid) = segment_handle(element, &model, segment, state) {
                    let screen = screen_pos(mid, rect, state);
                    painter.circle_filled(screen, 4.0, accent);
                    painter.circle_stroke(screen, 4.0, Stroke::new(1.0, Color32::WHITE));
                }
            }
        }
    }
    if let Some(group) = state.editing_group.as_deref() {
        let members: Vec<String> = elements
            .iter()
            .filter(|e| {
                visible(e)
                    && e["groupIds"]
                        .as_array()
                        .is_some_and(|groups| groups.iter().any(|id| id.as_str() == Some(group)))
            })
            .filter_map(|e| e["id"].as_str().map(str::to_owned))
            .collect();
        if let Some(bounds) = selection_bounds(&elements, &members) {
            let outline = Rect::from_two_pos(
                screen_pos(bounds.min, rect, state),
                screen_pos(bounds.max, rect, state),
            )
            .expand(4.0);
            dash_polyline(
                &painter,
                &[
                    outline.left_top(),
                    outline.right_top(),
                    outline.right_bottom(),
                    outline.left_bottom(),
                    outline.left_top(),
                ],
                Stroke::new(1.0, Color32::from_gray(128)),
                6.0,
                4.0,
            );
        }
    }
    if state.crop_edit.is_none()
        && state.tool != Tool::Freedraw
        && state.text_position.is_none()
        && let Some(r) = transform_box(&elements, state)
    {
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
        for hp in handles(r).into_iter().step_by(2) {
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
    if let Some((crop_id, natural_w, natural_h)) = state.crop_edit.clone()
        && let Some(element) = elements
            .iter()
            .find(|element| element["id"].as_str() == Some(crop_id.as_str()))
        && let Some(data_url) = element["fileId"]
            .as_str()
            .and_then(|id| drawing.data["files"].get(id))
            .and_then(|file| file["dataURL"].as_str())
        && let Some(data_url) = rustidian::assets::data_image_uri(data_url)
    {
        let crop = element["crop"].as_object();
        let cx = crop.and_then(|crop| crop["x"].as_f64()).unwrap_or(0.0) as f32;
        let cy = crop.and_then(|crop| crop["y"].as_f64()).unwrap_or(0.0) as f32;
        let cw = crop
            .and_then(|crop| crop["width"].as_f64())
            .unwrap_or(natural_w as f64) as f32;
        let ch = crop
            .and_then(|crop| crop["height"].as_f64())
            .unwrap_or(natural_h as f64) as f32;
        let scale = (number(element, "width").max(1.0) / cw.max(1.0)).max(0.001);
        let origin = egui::pos2(number(element, "x"), number(element, "y"));
        // Canvas-space rect of the whole uncropped image: the crop window is
        // the element rect, so the full image extends backwards by the crop offset.
        let full_min = origin - egui::vec2(cx * scale, cy * scale);
        let full_canvas =
            Rect::from_min_size(full_min, egui::vec2(natural_w * scale, natural_h * scale));
        let full_screen = Rect::from_two_pos(
            screen_pos(full_canvas.min, rect, state),
            screen_pos(full_canvas.max, rect, state),
        );
        let element_screen = Rect::from_two_pos(
            screen_pos(unrotated_bounds(element).min, rect, state),
            screen_pos(unrotated_bounds(element).max, rect, state),
        );
        let full_uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let angle = element_angle(element);
        let center_screen = screen_pos(unrotated_bounds(element).center(), rect, state);
        // The parts of the image outside the crop sit dimmed underneath; the
        // crop window itself is repainted opaque so it stays crisp. Both layers
        // rotate around the element center, exactly how upstream crops rotated
        // images in place instead of straightening them.
        let full_pivot = egui::vec2(
            (center_screen.x - full_screen.min.x) / full_screen.width().max(1.0),
            (center_screen.y - full_screen.min.y) / full_screen.height().max(1.0),
        );
        egui::Image::new(data_url.as_str())
            .uv(full_uv)
            .tint(Color32::WHITE.gamma_multiply(0.3))
            .rotate(angle, full_pivot)
            .paint_at(ui, full_screen);
        let crop_uv = Rect::from_min_max(
            egui::pos2(
                (cx / natural_w).clamp(0.0, 1.0),
                (cy / natural_h).clamp(0.0, 1.0),
            ),
            egui::pos2(
                ((cx + cw) / natural_w).clamp(0.0, 1.0),
                ((cy + ch) / natural_h).clamp(0.0, 1.0),
            ),
        );
        egui::Image::new(data_url.as_str())
            .uv(crop_uv)
            .rotate(angle, Vec2::splat(0.5))
            .paint_at(ui, element_screen);
        let accent = Color32::from_rgb(105, 101, 219);
        // The crop frame and its handles follow the rotation: corner brackets
        // of fixed screen size, the upstream crop chrome.
        let bounds = unrotated_bounds(element);
        let corners = [
            bounds.min,
            egui::pos2(bounds.max.x, bounds.min.y),
            bounds.max,
            egui::pos2(bounds.min.x, bounds.max.y),
        ];
        let rotated: Vec<Pos2> = corners
            .iter()
            .map(|c| screen_pos(rotate_point(*c, bounds.center(), angle), rect, state))
            .collect();
        painter.line(
            vec![rotated[0], rotated[1], rotated[2], rotated[3], rotated[0]],
            Stroke::new(1.5, accent),
        );
        let bracket = 20.0_f32;
        let width = 3.0_f32;
        for (i, corner) in rotated.iter().enumerate() {
            // Each bracket reaches along the frame edges toward its neighbors.
            let next = rotated[(i + 1) % 4];
            let prev = rotated[(i + 3) % 4];
            let along_next =
                (next - *corner).normalized() * bracket.min((next - *corner).length() / 2.0);
            let along_prev =
                (prev - *corner).normalized() * bracket.min((prev - *corner).length() / 2.0);
            painter.line_segment([*corner, *corner + along_next], Stroke::new(width, accent));
            painter.line_segment([*corner, *corner + along_prev], Stroke::new(width, accent));
        }
    }
    if let Some(drag) = &state.drag
        && !drag.pan
        && drag.index.is_none()
        && drag.selection_bounds.is_none()
        && drag.linear_point.is_none()
        && drag.linear_segment.is_none()
        && state.tool == Tool::Select
        && state.crop_edit.is_none()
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
        } else if state.tool == Tool::Text {
            egui::CursorIcon::Text
        } else if state.tool == Tool::Select {
            let p = ui
                .input(|i| i.pointer.hover_pos())
                .map(|p| canvas_pos(p, rect, state));
            let handle = p.and_then(|p| {
                transform_box(&elements, state)
                    .and_then(|r| selection_resize_handle(r, p, state.zoom))
            });
            match handle {
                _ if p.is_some_and(|p| {
                    hit_linear_control(&elements, state, p).is_some()
                        || hit_segment_handle(&elements, state, p, false).is_some()
                        || hit_segment_handle(&elements, state, p, true).is_some()
                }) =>
                {
                    egui::CursorIcon::PointingHand
                }
                Some(0 | 4) => egui::CursorIcon::ResizeNwSe,
                Some(2 | 6) => egui::CursorIcon::ResizeNeSw,
                Some(1 | 5) => egui::CursorIcon::ResizeVertical,
                Some(3 | 7) => egui::CursorIcon::ResizeHorizontal,
                _ if p.is_some_and(|p| {
                    transform_box(&elements, state).is_some_and(|r| r.contains(p))
                        || elements
                            .iter()
                            .rev()
                            .any(|e| interaction::selectable_at(&elements, e, state, p))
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
        let existing = state.text_id.as_deref().and_then(|id| {
            elements
                .iter()
                .find(|element| element["id"].as_str() == Some(id))
        });
        let container_id = state
            .text_container
            .as_deref()
            .or_else(|| existing.and_then(|element| element["containerId"].as_str()));
        let container = container_id.and_then(|id| {
            elements
                .iter()
                .find(|element| element["id"].as_str() == Some(id))
        });
        let font = text_font(
            existing
                .unwrap_or(&json!({"fontFamily": state.font_family, "fontSize": state.font_size})),
            state.zoom,
        );
        let font_size = font.size;
        let text_color = existing.map_or_else(
            || active_stroke(state, &colors),
            |element| element_stroke(element, state.zoom, active_stroke(state, &colors)).color,
        );
        let default_width = existing
            .filter(|e| e["autoResize"] == false)
            .map(|e| number(e, "width") * state.zoom)
            .unwrap_or(rect.width());
        let max_width = container.map_or(default_width.max(8.0), |element| {
            (bound_text_area(
                element["type"].as_str().unwrap_or("rectangle"),
                unrotated_bounds(element),
                font_size / state.zoom,
            )
            .width()
                * state.zoom)
                .max(8.0)
        });
        let alignment =
            existing
                .and_then(|e| e["textAlign"].as_str())
                .unwrap_or(if container.is_some() {
                    "center"
                } else {
                    "left"
                });
        let line_height = font_size
            * existing
                .and_then(|e| e["lineHeight"].as_f64())
                .unwrap_or_else(|| xfonts::line_height(state.font_family)) as f32;
        let mut layouter = |ui: &egui::Ui, buffer: &dyn egui::TextBuffer, _width: f32| {
            let mut job = egui::text::LayoutJob::simple(
                buffer.as_str().to_owned(),
                font.clone(),
                text_color,
                max_width,
            );
            job.halign = match alignment {
                "center" => egui::Align::Center,
                "right" => egui::Align::Max,
                _ => egui::Align::Min,
            };
            job.first_row_min_height = line_height;
            for section in &mut job.sections {
                section.format.line_height = Some(line_height);
            }
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let galley = layouter(ui, &state.text, max_width);
        let width = (galley.size().x + 2.0).max(8.0).min(max_width);
        let height = galley.size().y.max(line_height);
        let pos = if let Some(element) = existing {
            // Keep the same anchor as the painted text when the measured font
            // differs from the dimensions stored by the exporting application.
            let spare = unrotated_bounds(element).size() * state.zoom - galley.size();
            let x = match alignment {
                "center" => spare.x * 0.5,
                "right" => spare.x,
                _ => 0.0,
            };
            let y = match element["verticalAlign"].as_str() {
                Some("middle") => spare.y * 0.5,
                Some("bottom") => spare.y,
                None if container.is_some() => spare.y * 0.5,
                _ => 0.0,
            };
            screen_pos(p, rect, state) + egui::vec2(x, y)
        } else if let Some(element) = container {
            screen_pos(label_bounds(element).center(), rect, state)
                - egui::vec2(width, height) * 0.5
        } else {
            screen_pos(p, rect, state)
        };
        let accept_text = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
        let response = ui.put(
            Rect::from_min_size(pos, egui::vec2(width, height)),
            egui::TextEdit::multiline(&mut state.text)
                .id_salt("drawing-text")
                .desired_rows(1)
                .frame(egui::Frame::NONE)
                .margin(0)
                .font(font.clone())
                .text_color(text_color)
                .desired_width(width)
                .layouter(&mut layouter),
        );
        crate::ui_probe::record(ui.ctx(), "drawing-text-editor", response.rect);
        if !was_editing_text {
            response.request_focus();
            if let Some(mut edit) = egui::TextEdit::load_state(ui.ctx(), response.id) {
                let range = if let Some(at) = state.text_click.take() {
                    let offset = screen_pos(at, rect, state) - pos + galley.rect.min.to_vec2();
                    egui::text::CCursorRange::one(galley.cursor_from_pos(offset))
                } else {
                    egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(state.text.chars().count()),
                    )
                };
                edit.cursor.set_char_range(Some(range));
                edit.store(ui.ctx(), response.id);
            }
        }
        let stroke = active_stroke(state, &colors);
        if response.lost_focus()
            && !ui.input(|i| i.key_pressed(Key::Escape))
            && finish_text(ui.ctx(), &mut elements, &drawing, state, stroke)
        {
            changed = true;
        }
        if (accept_text || ui.input(|i| i.key_pressed(Key::Escape)))
            && finish_text(ui.ctx(), &mut elements, &drawing, state, stroke)
        {
            changed = true;
        }
    }
    let mut close_link_editor = false;
    let mut save_link_editor = false;
    let mut remove_link = false;
    if let Some(link_id) = state.link_edit.clone() {
        let target = elements
            .iter()
            .find(|element| element["id"].as_str() == Some(link_id.as_str()))
            .map(bounds);
        if let Some(target_bounds) = target {
            let anchor = screen_pos(
                egui::pos2(
                    (target_bounds.min.x + target_bounds.max.x) / 2.0,
                    target_bounds.max.y,
                ),
                rect,
                state,
            );
            egui::Area::new(ui.scope_id().with("drawing-link-editor"))
                .order(egui::Order::Foreground)
                .pivot(egui::Align2::CENTER_TOP)
                .fixed_pos(anchor + egui::vec2(0.0, space::S))
                .show(ui.ctx(), |ui| {
                    chrome::compact(ui);
                    egui::Frame::popup(ui.style())
                        .inner_margin(space::margin(space::XS, space::XS))
                        .show(ui, |ui| {
                            ui.set_width(380.0);
                            ui.horizontal(|ui| {
                                let response = ui.add(
                                    egui::TextEdit::singleline(&mut state.link_text)
                                        .id_salt("drawing-link")
                                        .hint_text("Type or paste your link here")
                                        .desired_width(230.0),
                                );
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    "drawing-link-input",
                                    response.rect,
                                );
                                if response.lost_focus()
                                    && ui.input(|input| input.key_pressed(Key::Enter))
                                {
                                    save_link_editor = true;
                                }
                                if ui.button("Save").clicked() {
                                    save_link_editor = true;
                                }
                                if ui.button("Remove").clicked() {
                                    remove_link = true;
                                }
                                if ui.button("Close").clicked() {
                                    save_link_editor = true;
                                }
                            });
                        });
                });
        } else {
            close_link_editor = true;
        }
        if save_link_editor || remove_link {
            let before = elements.clone();
            if let Some(element) = elements
                .iter_mut()
                .find(|element| element["id"].as_str() == Some(link_id.as_str()))
            {
                let link = state.link_text.trim().to_owned();
                element["link"] = if remove_link || link.is_empty() {
                    Value::Null
                } else {
                    json!(link)
                };
                remember(state, snapshot(&before, &drawing));
                changed = true;
            }
            close_link_editor = true;
        }
        if close_link_editor {
            state.link_edit = None;
            state.link_text.clear();
        }
    }
    egui::Area::new(ui.scope_id().with("drawing-controls"))
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(rect.left_bottom() + egui::vec2(space::M, -space::M))
        .show(ui.ctx(), |ui| {
            chrome::compact(ui);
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
                            let zoom_out = zoom_button(ui, false);
                            crate::ui_probe::record(ui.ctx(), "drawing-zoom-out", zoom_out.rect);
                            if zoom_out.clicked() {
                                step_zoom_at_center(state, rect.size(), -1.0);
                            }
                            let reset_zoom = zoom_percentage(ui, state.zoom);
                            crate::ui_probe::record(
                                ui.ctx(),
                                "drawing-zoom-reset",
                                reset_zoom.rect,
                            );
                            if reset_zoom.clicked() {
                                reset_zoom_at_center(state, rect.size());
                            }
                            let zoom_in = zoom_button(ui, true);
                            crate::ui_probe::record(ui.ctx(), "drawing-zoom-in", zoom_in.rect);
                            if zoom_in.clicked() {
                                step_zoom_at_center(state, rect.size(), 1.0);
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
                                elements = previous.restore(&mut drawing);
                                history_restored = true;
                                changed = true;
                            }
                            if history_button(ui, true)
                                && let Some(next) = state.redo.pop()
                            {
                                state.undo.push(snapshot(&elements, &drawing));
                                elements = next.restore(&mut drawing);
                                history_restored = true;
                                changed = true;
                            }
                        });
                    });
            });
        });
    if !state.zen_mode {
        let help_pos = rect.right_bottom() + egui::vec2(-space::M, -space::M);
        egui::Area::new(ui.scope_id().with("drawing-help-button"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_BOTTOM)
            .fixed_pos(help_pos)
            .show(ui.ctx(), |ui| {
                chrome::canvas_control(ui, |ui| {
                    let button = ui.add_sized(
                        [space::CONTROL, space::CONTROL],
                        egui::Button::new("?").frame_when_inactive(false),
                    );
                    crate::ui_probe::record(ui.ctx(), "drawing-help", button.rect);
                    if button.clicked() {
                        state.help_open = !state.help_open;
                    }
                });
            });
        if state.help_open {
            egui::Area::new(ui.scope_id().with("drawing-help-popup"))
                .order(egui::Order::Foreground)
                .pivot(egui::Align2::RIGHT_BOTTOM)
                .fixed_pos(help_pos - egui::vec2(0.0, space::CONTROL + space::XS))
                .show(ui.ctx(), |ui| {
                    chrome::compact(ui);
                    egui::Frame::popup(ui.style())
                        .inner_margin(space::margin(space::M, space::M))
                        .show(ui, |ui| {
                            ui.set_width(330.0);
                            ui.label(egui::RichText::new("Shortcuts").strong());
                            ui.add_space(space::XS);
                            for line in [
                                "V/1 select · H hand · R rectangle · D diamond · O ellipse",
                                "A arrow · L line · P/X draw · T text · 9 image · E/0 eraser",
                                "F frame · K laser · Ctrl+Z/Ctrl+Y undo/redo",
                                "Ctrl+A select all · Ctrl+D duplicate · Ctrl+G/Ctrl+Shift+G group",
                                "Shift+H flip horizontally · Shift+V flip vertically",
                                "Ctrl+Delete clear canvas · Delete remove selection",
                                "Drag line or arrow midpoints and elbow segments to reshape them",
                                "Double-click a line to edit points; Ctrl+double-click an arrow",
                                "Ctrl+Alt+C/V copy and paste styles · Shift constrains movement",
                                "Ctrl+wheel zoom · Shift+1 zoom to fit · Ctrl+0 reset zoom",
                            ] {
                                ui.label(line);
                            }
                            if ui.button("Close").clicked() {
                                state.help_open = false;
                            }
                        });
                });
        }
    }
    if state.confirm_clear {
        let mut cancel_clear = false;
        let mut clear_confirmed = false;
        let mut confirm_has_focus = false;
        let focus_confirm = state.confirm_clear_focus;
        let dialog = egui::Modal::new(ui.scope_id().with("drawing-clear-confirm"))
            .frame(crate::theme::dialog_frame(ui.ctx()));
        let modal = dialog.show(ui.ctx(), |ui| {
            crate::theme::dialog_style(ui);
            ui.set_width(470.0);
            ui.label(egui::RichText::new("Clear canvas").size(20.0).strong());
            ui.separator();
            ui.label("This will clear the whole canvas. Are you sure?");
            let (confirm, cancel) = crate::theme::dialog_actions(ui, "Confirm", true);
            if focus_confirm && !confirm.has_focus() {
                confirm.request_focus();
            }
            confirm_has_focus = confirm.has_focus();
            let activation_key = ui.input_mut(|input| {
                input.consume_key(egui::Modifiers::NONE, Key::Enter)
                    || input.consume_key(egui::Modifiers::NONE, Key::Space)
            });
            crate::ui_probe::record(ui.ctx(), "drawing-clear-confirm", confirm.rect);
            if confirm.has_focus() {
                crate::ui_probe::record(ui.ctx(), "drawing-clear-confirm-focused", confirm.rect);
            }
            crate::ui_probe::record(ui.ctx(), "drawing-clear-cancel", cancel.rect);
            clear_confirmed = confirm.clicked() || (activation_key && confirm.has_focus());
            cancel_clear = cancel.clicked() || (activation_key && cancel.has_focus());
        });
        crate::ui_probe::record(ui.ctx(), "drawing-clear-dialog", modal.response.rect);
        if confirm_has_focus {
            state.confirm_clear_focus = false;
        }
        if clear_confirmed {
            state.confirm_clear = false;
            state.confirm_clear_focus = false;
            let before = snapshot(&elements, &drawing);
            if clear_canvas(&mut elements, &mut drawing, state) {
                remember(state, before);
                changed = true;
            }
        } else if cancel_clear || modal.should_close() {
            state.confirm_clear = false;
            state.confirm_clear_focus = false;
            state.menu_open = false;
        }
    }
    if let Some(entry) = &state.library.pending
        && response.hovered()
        && let Some(pointer) = ui.input(|i| i.pointer.hover_pos())
        && let Some(parts) = entry["elements"].as_array()
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        if let Some(source) = parts.iter().map(bounds).reduce(|a, b| a.union(b)) {
            let offset = canvas_pos(pointer, rect, state) - source.center();
            for element in parts {
                let mut preview = element.clone();
                preview["x"] = json!(number(element, "x") + offset.x);
                preview["y"] = json!(number(element, "y") + offset.y);
                preview["opacity"] = json!(element["opacity"].as_f64().unwrap_or(100.0) * 0.6);
                paint(ui, rect, state, &preview, &entry["files"]);
            }
        }
    }
    changed |= frame_actions::title_editor(ui, rect, &mut elements, &drawing, state);
    changed |= commands::show(ui, rect, state, &mut elements, &drawing);
    changed |= diagrams::show(ui, &mut elements, &mut drawing, state);
    files::show(ui, &elements, &drawing, state, document, root);
    minimap::show(ui, rect, state, &elements);
    library_panel::show(ui, rect, state, &elements, &drawing, document, root);
    if history_restored {
        state.selected_points.clear();
        state.selected.retain(|id| {
            elements
                .iter()
                .any(|e| visible(e) && e["id"] == id.as_str())
        });
        // The selected IDs can stay unchanged while Undo restores other styles.
        // Reload the controls from that restored selection on the next frame.
        state.style_selection.clear();
    }
    if state
        .point_edit
        .as_ref()
        .is_some_and(|id| state.selected.len() != 1 || &state.selected[0] != id)
    {
        state.point_edit = None;
        state.selected_points.clear();
    }
    if changed && !history_restored && !state.frame_membership_explicit {
        xelements::refresh_frame_membership(&mut elements, &scene_before);
    }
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
    fn bound_text_selects_its_container_after_edit_and_on_hit() {
        let drawing = Drawing::parse(r#"{"elements":[],"files":{}}"#).unwrap();
        let mut elements = vec![
            json!({"id":"shape","type":"rectangle","x":10,"y":20,"width":100,"height":80,"angle":0,"groupIds":[]}),
        ];
        let mut state = ExcalidrawViewState {
            text_position: Some(egui::pos2(60.0, 60.0)),
            text_container: Some("shape".into()),
            text: "bound label".into(),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        theme::set_fonts(&ctx, &Default::default());
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        assert!(finish_text(
            &ctx,
            &mut elements,
            &drawing,
            &mut state,
            Color32::BLACK
        ));
        assert_eq!(state.selected, vec!["shape"]);
        let text_index = elements
            .iter()
            .position(|element| element["type"] == "text")
            .unwrap();
        assert_eq!(
            group_member_selection(&elements, text_index, None),
            vec!["shape"]
        );

        let mut copied = drag_copy_baseline(&elements, &state.selected).unwrap();
        for element in copied
            .iter_mut()
            .filter(|element| selected(element, &state.selected))
        {
            element["x"] = json!(number(element, "x") + 70.0);
            element["y"] = json!(number(element, "y") + 50.0);
        }
        sync_container_texts(&ctx, &mut copied, &elements);
        let original = copied
            .iter()
            .find(|element| element["id"] == "shape")
            .unwrap();
        let duplicate = copied
            .iter()
            .find(|element| element["type"] == "rectangle" && element["id"] != "shape")
            .unwrap();
        assert_eq!(number(original, "x"), 80.0);
        assert_eq!(number(original, "y"), 70.0);
        assert_eq!(number(duplicate, "x"), 10.0);
        assert_eq!(number(duplicate, "y"), 20.0);
    }

    #[test]
    fn changing_one_style_preserves_mixed_element_styles_and_neutral_colors() {
        let originals = vec![
            json!({"id":"a","type":"rectangle","strokeColor":"#ffffff","backgroundColor":"#ff0000","strokeWidth":1,"strokeStyle":"dashed","opacity":100}),
            json!({"id":"b","type":"rectangle","strokeColor":"#0000ff","backgroundColor":"#00ff00","strokeWidth":4,"strokeStyle":"solid","opacity":100}),
            json!({"id":"c","type":"arrow","strokeColor":"#000","strokeWidth":2,"endArrowhead":"triangle","opacity":100}),
        ];
        assert_eq!(color(&originals[0], Color32::BLACK), Color32::WHITE);
        assert_eq!(color(&originals[2], Color32::WHITE), Color32::BLACK);
        let mut state = ExcalidrawViewState::default();
        let before = StyleControls::from_state(&state);
        state.opacity = 50.0;
        let after = StyleControls::from_state(&state);
        for original in originals {
            let mut element = original.clone();
            apply_style_changes(&mut element, &before, &after, Color32::WHITE, None);
            let mut expected = original;
            expected["opacity"] = json!(50.0);
            assert_eq!(element, expected);
        }
    }

    #[test]
    fn resize_preserves_the_requested_center_and_aspect_ratio() {
        let from = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(100.0, 50.0));
        let centered = resized_bounds(from, 0, egui::vec2(10.0, 5.0), true, false);
        assert_eq!(centered.min, egui::pos2(10.0, 5.0));
        assert_eq!(centered.max, egui::pos2(90.0, 45.0));
        let proportional = resized_bounds(from, 4, egui::vec2(40.0, 0.0), false, true);
        assert_eq!(proportional.min, from.min);
        assert_eq!(proportional.max, egui::pos2(140.0, 70.0));
        let both = resized_bounds(from, 4, egui::vec2(10.0, 0.0), true, true);
        assert_eq!(both.center(), from.center());
        assert!((both.width() / both.height() - 2.0).abs() < 0.001);
    }

    #[test]
    fn paint_clips_follow_visible_frames_and_arrow_labels_in_document_order() {
        let mut elements = vec![
            json!({"type":"arrow","id":"a","frameId":"f"}),
            json!({"type":"text","containerId":"a","isDeleted":true}),
            json!({"type":"text","containerId":"a","x":20}),
            json!({"type":"text","containerId":"a","x":40}),
            json!({"type":"frame","id":"f","isDeleted":true}),
            json!({"type":"magicframe","id":"f","width":120,"height":60}),
            json!({"type":"frame","id":"f","width":180,"height":80}),
        ];
        let clips = PaintClips::new(&elements);
        assert_eq!(clips.frame(&elements[0]), Some(bounds(&elements[5])));
        assert_eq!(clips.arrow_label(&elements[0]), Some(&elements[2]));
        assert_eq!(
            clips.arrow_label(&json!({"type":"rectangle","id":"a"})),
            None
        );
        assert_eq!(clips.arrow_label(&json!({"type":"arrow","id":"b"})), None);

        elements[2]["isDeleted"] = json!(true);
        elements[5]["x"] = json!(30);
        let clips = PaintClips::new(&elements);
        assert_eq!(clips.frame(&elements[0]), Some(bounds(&elements[5])));
        assert_eq!(clips.arrow_label(&elements[0]), Some(&elements[3]));
        assert_eq!(clips.frame(&json!({"frameId":"missing"})), None);
    }

    #[test]
    fn frame_children_hit_and_select_only_inside_the_visible_clip() {
        let frame = json!({"id":"frame","type":"frame","x":0,"y":0,"width":100,"height":100});
        let child = json!({"id":"child","type":"rectangle","x":80,"y":20,"width":60,"height":20,"frameId":"frame"});
        let elements = vec![frame, child];
        assert!(hit_in_frame(
            &elements,
            &elements[1],
            egui::pos2(90.0, 30.0),
            1.0
        ));
        assert!(!hit_in_frame(
            &elements,
            &elements[1],
            egui::pos2(120.0, 30.0),
            1.0
        ));
        let area = Rect::from_min_max(egui::pos2(75.0, 15.0), egui::pos2(105.0, 45.0));
        assert!(marquee_select(&elements, area).contains(&"child".into()));
    }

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
    fn reset_zoom_preserves_the_scene_position_at_the_viewport_center() {
        let mut state = ExcalidrawViewState {
            zoom: 2.0,
            pan: egui::vec2(-120.0, 75.0),
            ..Default::default()
        };
        let viewport = egui::vec2(900.0, 600.0);
        let center = viewport / 2.0;
        let before = (center - state.pan) / state.zoom;
        reset_zoom_at_center(&mut state, viewport);
        assert_eq!(state.zoom, 1.0);
        let after = center - state.pan;
        assert!((before - after).length() < 0.001);

        let pan = state.pan;
        reset_zoom_at_center(&mut state, viewport);
        assert_eq!(state.pan, pan);
    }

    #[test]
    fn stepped_zoom_matches_excalidraw_increments_and_bounds() {
        let mut state = ExcalidrawViewState {
            zoom: 1.0,
            pan: egui::vec2(100.0, 60.0),
            ..Default::default()
        };
        let viewport = egui::vec2(900.0, 600.0);
        step_zoom_at_center(&mut state, viewport, 1.0);
        assert!((state.zoom - 1.1).abs() < 0.0001, "{}", state.zoom);
        step_zoom_at_center(&mut state, viewport, 1.0);
        assert!((state.zoom - 1.2).abs() < 0.0001, "{}", state.zoom);
        step_zoom_at_center(&mut state, viewport, -1.0);
        assert!((state.zoom - 1.1).abs() < 0.0001, "{}", state.zoom);

        state.zoom = 29.95;
        step_zoom_at_center(&mut state, viewport, 1.0);
        assert_eq!(state.zoom, 30.0);
        state.zoom = 0.14;
        step_zoom_at_center(&mut state, viewport, -1.0);
        assert_eq!(state.zoom, 0.1);
        assert!((normalized_zoom(1.2345679) - 1.234568).abs() < 0.000001);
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
    fn zoom_fit_floors_to_excalidraw_steps_and_uses_upstream_bounds() {
        let elements = vec![json!({"x": 10, "y": 20, "width": 105, "height": 10})];
        let (zoom, _) = zoom_to_fit(&elements, egui::vec2(400.0, 300.0)).unwrap();
        assert!((zoom - 3.0).abs() < 0.001, "{zoom}");

        let tiny = vec![json!({"x": 10, "y": 20, "width": 1, "height": 1})];
        let (zoom, _) = zoom_to_fit(&tiny, egui::vec2(400.0, 300.0)).unwrap();
        assert_eq!(zoom, 30.0);
    }

    #[test]
    fn grid_and_object_snap_modes_are_mutually_exclusive() {
        let mut state = ExcalidrawViewState::default();
        set_object_snap_mode(&mut state, true);
        assert!(state.snap_objects);
        assert!(!state.grid);
        set_grid_mode(&mut state, true);
        assert!(state.grid);
        assert!(!state.snap_objects);
        set_object_snap_mode(&mut state, true);
        assert!(state.snap_objects);
        assert!(!state.grid);
        set_object_snap_mode(&mut state, false);
        assert!(!state.snap_objects);
        assert!(!state.grid);
    }

    #[test]
    fn linear_draft_double_click_endpoint_is_added_once() {
        let mut draft = LinearDraft {
            arrow: true,
            points: vec![egui::pos2(0.0, 0.0), egui::pos2(0.0, 138.0)],
            color: Color32::BLACK,
            seed: 1,
        };
        push_linear_draft_point(&mut draft, egui::pos2(270.0, 288.0), 1.0);
        assert_eq!(draft.points.len(), 3);
        push_linear_draft_point(&mut draft, egui::pos2(270.0, 288.0), 1.0);
        assert_eq!(draft.points.len(), 3);
    }

    #[test]
    fn hyperlink_action_requires_normal_mode_and_one_selection() {
        let mut state = ExcalidrawViewState::default();
        assert!(!hyperlink_action_available(&state));
        state.selected.push("shape".into());
        assert!(hyperlink_action_available(&state));
        state.selected.push("other".into());
        assert!(!hyperlink_action_available(&state));
        state.selected.pop();
        state.view_mode = true;
        assert!(!hyperlink_action_available(&state));
    }

    #[test]
    fn editing_actions_are_unavailable_in_view_mode() {
        let mut state = ExcalidrawViewState::default();
        assert!(editing_action_available(&state));
        state.view_mode = true;
        assert!(!editing_action_available(&state));
    }

    #[test]
    fn alt_eraser_hit_unmarks_pending_elements() {
        let elements = vec![
            json!({"id":"a", "x":0, "y":0, "width":10, "height":10}),
            json!({"id":"b", "x":50, "y":0, "width":10, "height":10}),
        ];
        let mut pending = Vec::new();
        apply_eraser_hit(
            &mut pending,
            &elements,
            egui::pos2(2.0, 2.0),
            egui::pos2(2.0, 2.0),
            1.0,
            false,
        );
        apply_eraser_hit(
            &mut pending,
            &elements,
            egui::pos2(52.0, 2.0),
            egui::pos2(52.0, 2.0),
            1.0,
            false,
        );
        assert_eq!(pending.len(), 2);
        apply_eraser_hit(
            &mut pending,
            &elements,
            egui::pos2(2.0, 2.0),
            egui::pos2(2.0, 2.0),
            1.0,
            true,
        );
        assert!(
            !pending.iter().any(|id| id == "a"),
            "Alt+drag must un-mark the element"
        );
        assert!(
            pending.iter().any(|id| id == "b"),
            "elements outside the Alt+drag path stay marked"
        );
    }

    #[test]
    fn eraser_hit_tests_the_whole_drag_segment() {
        let elements = vec![json!({"id":"a", "x":10, "y":0, "width":10, "height":10})];
        let mut pending = Vec::new();
        apply_eraser_hit(
            &mut pending,
            &elements,
            egui::pos2(0.0, 5.0),
            egui::pos2(40.0, 5.0),
            1.0,
            false,
        );
        assert!(
            pending.iter().any(|id| id == "a"),
            "a fast eraser stroke must not jump over a crossed element"
        );
    }

    #[test]
    fn eraser_targets_expand_to_group_members() {
        let elements = vec![
            json!({"id":"a", "x":0, "y":0, "width":10, "height":10, "groupIds":["g"]}),
            json!({"id":"b", "x":50, "y":0, "width":10, "height":10, "groupIds":["g"]}),
            json!({"id":"c", "x":100, "y":100, "width":10, "height":10}),
        ];
        let ids = eraser_target_ids(&elements, egui::pos2(2.0, 2.0), 1.0);
        assert!(ids.iter().any(|id| id == "a"));
        assert!(
            ids.iter().any(|id| id == "b"),
            "group members must erase atomically"
        );
        assert!(!ids.iter().any(|id| id == "c"));
    }

    #[test]
    fn duplicates_insert_after_each_original_in_z_order() {
        let mut elements = vec![
            json!({"id":"a", "x":0, "y":0, "type":"rectangle"}),
            json!({"id":"b", "x":50, "y":0, "type":"rectangle"}),
        ];
        insert_duplicates_after_originals(
            &mut elements,
            vec!["a".to_owned(), "b".to_owned()],
            vec![
                json!({"id":"a2", "x":10, "y":10, "type":"rectangle"}),
                json!({"id":"b2", "x":60, "y":10, "type":"rectangle"}),
            ],
        );
        let order: Vec<&str> = elements
            .iter()
            .filter_map(|element| element["id"].as_str())
            .collect();
        assert_eq!(order, ["a", "a2", "b", "b2"]);
    }

    #[test]
    fn grouped_duplicates_insert_after_the_last_group_member() {
        let mut elements = vec![
            json!({"id":"a", "x":0, "y":0, "groupIds":["g"]}),
            json!({"id":"b", "x":50, "y":0}),
            json!({"id":"c", "x":100, "y":0, "groupIds":["g"]}),
        ];
        insert_duplicates_after_originals(
            &mut elements,
            vec!["a".to_owned(), "c".to_owned()],
            vec![
                json!({"id":"a2", "x":10, "y":10, "groupIds":["g2"]}),
                json!({"id":"c2", "x":110, "y":10, "groupIds":["g2"]}),
            ],
        );
        let order: Vec<&str> = elements
            .iter()
            .filter_map(|element| element["id"].as_str())
            .collect();
        assert_eq!(order, ["a", "b", "c", "a2", "c2"]);
    }

    #[test]
    fn drag_copy_leaves_remapped_copies_in_place_and_originals_on_top() {
        let elements = vec![
            json!({"id":"shape", "type":"rectangle", "x":10, "y":20,
                   "boundElements":[{"id":"text", "type":"text"}]}),
            json!({"id":"text", "type":"text", "containerId":"shape", "x":12, "y":22}),
            json!({"id":"other", "type":"rectangle", "x":80, "y":90}),
        ];
        let result = drag_copy_baseline(&elements, &["shape".to_owned()]).unwrap();
        assert_eq!(result.len(), 5);
        let copied_shape = result[0]["id"].as_str().unwrap();
        let copied_text = result[1]["id"].as_str().unwrap();
        assert_ne!(copied_shape, "shape");
        assert_ne!(copied_text, "text");
        assert_eq!(result[1]["containerId"], copied_shape);
        assert_eq!(result[0]["boundElements"][0]["id"], copied_text);
        assert_eq!(result[0]["x"], 10);
        assert_eq!(result[0]["y"], 20);
        assert_eq!(result[2]["id"], "other");
        assert_eq!(result[3]["id"], "shape");
        assert_eq!(result[4]["id"], "text");
        assert!(drag_copy_baseline(&elements, &["missing".to_owned()]).is_none());
    }

    #[test]
    fn copying_a_frame_copies_its_children_and_remaps_frame_ids() {
        let elements = vec![
            json!({"id":"frame","type":"frame","x":0,"y":0,"width":100,"height":100}),
            json!({"id":"child","type":"rectangle","x":10,"y":10,"width":20,"height":20,"frameId":"frame","extra":"keep"}),
        ];
        let result = drag_copy_baseline(&elements, &["frame".into()]).unwrap();
        assert_eq!(result.len(), 4);
        let copied_frame = result[0]["id"].as_str().unwrap();
        assert_ne!(copied_frame, "frame");
        assert_eq!(result[1]["frameId"], copied_frame);
        assert_eq!(result[1]["extra"], "keep");
        assert_eq!(result[2]["id"], "frame");
        assert_eq!(result[3]["frameId"], "frame");
    }

    #[test]
    fn bulk_selection_excludes_locked_and_container_bound_text() {
        let shape = json!({"id": "shape", "type": "rectangle", "isDeleted": false});
        let locked = json!({"id": "locked", "type": "rectangle", "locked": true});
        let bound_text = json!({"id": "label", "type": "text", "containerId": "shape"});
        let plain_text = json!({"id": "note", "type": "text", "containerId": null});
        let deleted = json!({"id": "gone", "type": "rectangle", "isDeleted": true});
        assert!(bulk_selectable(&shape));
        assert!(!bulk_selectable(&locked));
        assert!(!bulk_selectable(&bound_text));
        assert!(bulk_selectable(&plain_text));
        assert!(!bulk_selectable(&deleted));
    }

    #[test]
    fn element_flip_action_is_unavailable_in_view_mode() {
        let mut state = ExcalidrawViewState::default();
        let mut elements = [json!({"id":"a"})];
        assert!(!element_flip_action_available(&state, &elements));
        state.selected.push("a".into());
        assert!(element_flip_action_available(&state, &elements));
        elements[0]["locked"] = json!(true);
        assert!(!element_flip_action_available(&state, &elements));
        elements[0]["locked"] = json!(false);
        state.view_mode = true;
        assert!(!element_flip_action_available(&state, &elements));
    }

    #[test]
    fn element_lock_action_requires_normal_mode_and_a_selection() {
        let mut state = ExcalidrawViewState::default();
        assert!(!element_lock_action_available(&state));
        state.selected.push("shape".into());
        assert!(element_lock_action_available(&state));
        state.view_mode = true;
        assert!(!element_lock_action_available(&state));
    }

    #[test]
    fn object_snap_action_is_unavailable_in_view_mode() {
        let mut state = ExcalidrawViewState::default();
        assert!(object_snap_action_available(&state));
        state.view_mode = true;
        assert!(!object_snap_action_available(&state));
    }

    #[test]
    fn zoom_fit_shortcut_uses_physical_digit_for_shifted_punctuation() {
        let mut input = egui::InputState::default();
        input.events.push(egui::Event::Key {
            key: Key::Exclamationmark,
            physical_key: Some(Key::Num1),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::SHIFT,
        });
        assert!(shifted_physical_key_pressed(&input, Key::Num1));
        assert!(!shifted_physical_key_pressed(&input, Key::Num2));
    }

    #[test]
    fn view_mode_allows_only_zoom_to_fit_all_shortcut() {
        assert!(zoom_fit_shortcut_enabled(1, true));
        assert!(!zoom_fit_shortcut_enabled(2, true));
        assert!(!zoom_fit_shortcut_enabled(3, true));
        assert!(zoom_fit_shortcut_enabled(1, false));
        assert!(zoom_fit_shortcut_enabled(2, false));
        assert!(zoom_fit_shortcut_enabled(3, false));
    }

    #[test]
    fn capped_zoom_fit_centers_without_zooming_beyond_one_hundred_percent() {
        let elements = vec![json!({"x": 10, "y": 20, "width": 100, "height": 50})];
        let (zoom, pan) = zoom_to_fit_capped(&elements, egui::vec2(400.0, 300.0)).unwrap();
        assert_eq!(zoom, 1.0);
        assert!((pan + egui::vec2(60.0, 45.0) - egui::vec2(200.0, 150.0)).length() < 0.001);
    }

    #[test]
    fn marquee_requires_full_containment_and_ignores_deleted_elements() {
        let elements = vec![
            json!({"id":"a", "x":0, "y":0, "width":10, "height":10}),
            json!({"id":"b", "x":30, "y":30, "width":5, "height":5}),
            json!({"id":"c", "x":0, "y":0, "width":5, "height":5, "isDeleted":true}),
        ];
        assert!(
            marquee_select(
                &elements,
                Rect::from_min_max(egui::pos2(9.0, 9.0), egui::pos2(12.0, 12.0))
            )
            .is_empty(),
            "a partially overlapping marquee must not select an element"
        );
        assert_eq!(
            marquee_select(
                &elements,
                Rect::from_min_max(egui::pos2(-1.0, -1.0), egui::pos2(36.0, 36.0))
            ),
            vec!["a", "b"],
            "a marquee containing whole elements selects them"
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
    fn shift_move_cannot_snap_the_perpendicular_axis() {
        let elements = [
            json!({"id":"a","type":"rectangle","x":7,"y":13,"width":50,"height":40}),
            json!({"id":"b","type":"rectangle","x":86,"y":15,"width":50,"height":40}),
        ];
        for (grid, snap) in [(true, false), (false, true)] {
            let (delta, guides) = snapped_selection_movement(
                &elements,
                &["a".into()],
                egui::vec2(80.0, 60.0),
                grid,
                snap,
                1.0,
                true,
            );
            assert_eq!(delta.y, 0.0);
            assert!(delta.x > 60.0);
            assert!(guides.iter().all(|(a, b)| a.x == b.x));
        }
    }

    #[test]
    fn rotated_vertex_drag_preserves_the_other_endpoint() {
        let mut line = json!({"id":"l","type":"line","x":0,"y":0,"width":100,"height":0,
            "angle":std::f32::consts::FRAC_PI_2,"points":[[0,0],[100,0]]});
        let state = ExcalidrawViewState {
            selected: vec!["l".into()],
            zoom: 1.0,
            ..Default::default()
        };
        let start = egui::pos2(50.0, -50.0);
        let target = egui::pos2(70.0, 90.0);
        assert_eq!(
            hit_linear_control(std::slice::from_ref(&line), &state, start),
            Some(("l".into(), 0))
        );
        move_linear_control(&mut line, 1, target, false);
        let points = linear_absolute_points(&line);
        assert!(transformed_point(&line, points[0]).distance(start) < 0.001);
        assert!(transformed_point(&line, points[1]).distance(target) < 0.001);
    }

    #[test]
    fn arrow_label_and_handles_follow_the_path_and_zoom() {
        let arrow = json!({"id":"a","type":"arrow","x":10,"y":20,"points":[[0,0],[60,80],[250,0]]});
        let mut state = ExcalidrawViewState {
            selected: vec!["a".into()],
            zoom: 1.0,
            ..Default::default()
        };
        let center = label_bounds(&arrow).center();
        let start = egui::pos2(70.0, 100.0);
        let end = egui::pos2(260.0, 20.0);
        assert!((100.0 + start.distance(center) - center.distance(end)).abs() < 0.001);
        let elements = [arrow];
        let mid = egui::pos2(40.0, 60.0);
        assert_eq!(hit_segment_handle(&elements, &state, mid, false), None);
        state.point_edit = Some("a".into());
        assert_eq!(
            hit_segment_handle(&elements, &state, mid, false),
            Some(("a".into(), 0))
        );
        state.zoom = 0.25;
        assert_eq!(hit_segment_handle(&elements, &state, mid, false), None);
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
    fn frame_cut_carries_children_and_labels_and_restores_missing_files_key() {
        let mut drawing = Drawing::parse(r#"{"elements":[],"extra":42}"#).unwrap();
        let original = vec![
            json!({"id":"frame","type":"frame"}),
            json!({"id":"box","type":"rectangle","frameId":"frame"}),
            json!({"id":"text","type":"text","containerId":"box"}),
            json!({"id":"other","type":"text","custom":7}),
        ];
        let mut elements = original.clone();
        let mut state = ExcalidrawViewState {
            selected: vec!["frame".into()],
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            assert!(copy_selection(
                ui.ctx(),
                &mut elements,
                &drawing,
                &mut state,
                true
            ));
        });
        output.textures_delta.clear();
        let copied = output
            .platform_output
            .commands
            .iter()
            .find_map(|command| {
                if let egui::OutputCommand::CopyText(text) = command {
                    parse_clipboard(text)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(copied.0, original[..3]);
        assert_eq!(elements, original[3..]);
        assert_eq!(state.undo.len(), 1);
        drawing.data["files"] = json!({"new":{}});
        assert_eq!(state.undo.pop().unwrap().restore(&mut drawing), original);
        assert!(drawing.data.get("files").is_none());
        assert_eq!(drawing.data["extra"], 42);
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
        let first = rough_open_path(&line, 42, 0, 1.0, &json!({"roughness":1}));
        assert_eq!(
            first,
            rough_open_path(&line, 42, 0, 1.0, &json!({"roughness":1}))
        );
        assert_ne!(
            first,
            rough_open_path(&line, 42, 1, 1.0, &json!({"roughness":1}))
        );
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
        let closed = rough_closed_path(&square, 42, 0, 1.0, &json!({"roughness":1}));
        assert_eq!(closed.first(), closed.last());
        assert!(closed.len() > square.len());
    }

    #[test]
    fn explicit_drawing_strokes_preserve_their_serialized_colors() {
        assert_eq!(
            color(&json!({"strokeColor":"#212529"}), Color32::WHITE),
            Color32::from_rgb(33, 37, 41)
        );
        assert_eq!(
            color(&json!({"strokeColor":"#ffffff"}), Color32::BLACK),
            Color32::WHITE
        );
        assert_eq!(
            color(&json!({"strokeColor":"#e03131"}), Color32::WHITE),
            Color32::from_rgb(224, 49, 49)
        );
        assert_eq!(color(&json!({}), Color32::WHITE), Color32::WHITE);
    }

    #[test]
    fn text_measurement_uses_visible_glyphs_and_wraps_at_real_width() {
        let ctx = egui::Context::default();
        let _ = theme::set_fonts(&ctx, &Default::default());
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        for family in [1, 2, 3, 5, 6, 7, 8, 9, 10] {
            let mut narrow = json!({"text":"iiiiii", "fontFamily":family, "fontSize":20});
            let mut wide = json!({"text":"WWWWWW", "fontFamily":family, "fontSize":20});
            update_text_metrics(&ctx, &mut narrow);
            update_text_metrics(&ctx, &mut wide);
            if !matches!(family, 3 | 8) {
                assert!(
                    number(&wide, "width") > number(&narrow, "width") * 1.4,
                    "family {family}"
                );
            }
            let label = "Wide words wrap without losing the label";
            let wrapped = wrap_text_for_width(&ctx, &wide, label, 120.0);
            assert_eq!(
                wrapped.split_whitespace().collect::<Vec<_>>(),
                label.split_whitespace().collect::<Vec<_>>()
            );
            assert!(wrapped.contains('\n'));
            for line in wrapped.lines() {
                assert!(text_layout(&ctx, &wide, line, f32::INFINITY).size().x <= 121.0);
            }
        }
    }

    #[test]
    fn inserting_reusable_items_remaps_bindings_and_preserves_conflicting_images() {
        let mut drawing =
            Drawing::parse(r#"{"elements":[],"files":{"image":{"id":"image","dataURL":"old"}}}"#)
                .unwrap();
        let mut elements = vec![
            json!({"id":"existing-image","type":"image","fileId":"image","x":0,"y":0,"width":20,"height":20}),
        ];
        let mut state = ExcalidrawViewState::default();
        let fragment = vec![
            json!({"id":"box","type":"rectangle","x":0,"y":0,"width":100,"height":50,"boundElements":[{"id":"label","type":"text"}],"groupIds":["g"]}),
            json!({"id":"label","type":"text","text":"API","containerId":"box","x":10,"y":10,"width":40,"height":20,"groupIds":["g"]}),
            json!({"id":"pic","type":"image","fileId":"image","x":120,"y":0,"width":20,"height":20}),
        ];
        let files = json!({"image":{"id":"image","dataURL":"new"}});
        for center in [egui::pos2(300.0, 200.0), egui::pos2(500.0, 400.0)] {
            assert!(insert_clipboard_elements(
                &mut elements,
                &mut drawing,
                &mut state,
                fragment.clone(),
                files.clone(),
                center
            ));
        }
        assert_eq!(elements.len(), 7);
        assert_eq!(drawing.data["files"]["image"]["dataURL"], "old");
        assert_ne!(elements[3]["fileId"], "image");
        assert_eq!(
            drawing.data["files"][elements[3]["fileId"].as_str().unwrap()]["dataURL"],
            "new"
        );
        assert_eq!(elements[2]["containerId"], elements[1]["id"]);
        assert_eq!(elements[5]["containerId"], elements[4]["id"]);
        assert_ne!(elements[1]["id"], elements[4]["id"]);
        assert_ne!(elements[1]["groupIds"], elements[4]["groupIds"]);
        assert_eq!(state.undo.len(), 2);
    }

    #[test]
    fn excalidraw_default_text_uses_the_handwritten_font() {
        let hand = text_font(&json!({"fontSize":20, "fontFamily":5}), 1.0);
        assert_eq!(
            hand.family,
            egui::FontFamily::Name("Rustidian Sketch".into())
        );
        assert_eq!(
            text_font(&json!({"fontSize":20, "fontFamily":6}), 1.0).family,
            egui::FontFamily::Name("Rustidian Rounded".into())
        );
        assert_eq!(
            text_font(&json!({"fontSize":20, "fontFamily":8}), 1.0).family,
            egui::FontFamily::Name("Rustidian Sketch Mono".into())
        );
    }

    #[test]
    fn clear_canvas_soft_deletes_elements_and_removes_embedded_files() {
        let mut elements = vec![
            json!({"id":"shape", "type":"rectangle", "isDeleted":false}),
            json!({"id":"old", "type":"line", "isDeleted":true}),
        ];
        let mut drawing = Drawing::parse(
            r#"{"elements":[],"files":{"image":{"id":"image","mimeType":"image/png"}}}"#,
        )
        .unwrap();
        let mut state = ExcalidrawViewState {
            tool: Tool::Image,
            selected: vec!["shape".into()],
            ..Default::default()
        };
        assert!(clear_canvas(&mut elements, &mut drawing, &mut state));
        assert!(
            elements
                .iter()
                .all(|element| element["isDeleted"].as_bool() == Some(true))
        );
        assert_eq!(drawing.data["files"], json!({}));
        assert!(state.selected.is_empty());
        assert!(matches!(state.tool, Tool::Select));

        let mut state = ExcalidrawViewState {
            color: 2,
            fill: 3,
            width: 4.0,
            stroke_style: 1,
            fill_style: 0,
            roughness: 2,
            edges_round: false,
            arrow_type: xelements::ArrowType::Elbow,
            font_family: 8,
            font_size: 32.0,
            text_align: "right".into(),
            opacity: 40.0,
            snap_objects: true,
            zen_mode: true,
            canvas_dark: true,
            canvas_background: 2,
            confirm_clear: true,
            confirm_clear_focus: true,
            zoom: 2.0,
            pan: egui::vec2(100.0, 80.0),
            drag: Some(Drag {
                start: Pos2::ZERO,
                move_origin: Pos2::ZERO,
                original: Vec::new(),
                baseline: Vec::new(),
                copied: false,
                index: None,
                points: Vec::new(),
                pan: true,
                resize: None,
                rotate: None,
                selection_bounds: None,
                linear_point: None,
                linear_segment: None,
                crop_handle: None,
                pressures: Vec::new(),
                eraser_ids: Vec::new(),
            }),
            grid: true,
            tool_locked: true,
            text: "editing".into(),
            ..Default::default()
        };
        assert!(clear_canvas(&mut elements, &mut drawing, &mut state));
        assert_eq!(state.color, 0);
        assert_eq!(state.fill, 0);
        assert_eq!(state.width, 2.0);
        assert_eq!(state.stroke_style, 0);
        assert_eq!(state.fill_style, 2);
        assert_eq!(state.roughness, 1);
        assert!(state.edges_round);
        assert_eq!(state.arrow_type, xelements::ArrowType::Curved);
        assert_eq!(state.font_family, 5);
        assert_eq!(state.font_size, 20.0);
        assert_eq!(state.text_align, "left");
        assert_eq!(state.opacity, 100.0);
        assert!(!state.snap_objects);
        assert!(!state.zen_mode);
        assert!(!state.canvas_dark);
        assert_eq!(state.canvas_background, 0);
        assert!(!state.confirm_clear);
        assert!(!state.confirm_clear_focus);
        assert_eq!(state.zoom, 1.0);
        assert_eq!(state.pan, Vec2::ZERO);
        assert!(state.drag.is_none());
        assert!(state.text.is_empty());
        assert!(state.grid);
        assert!(state.tool_locked);
    }

    #[test]
    fn non_linear_selection_does_not_reset_the_arrow_type_control() {
        let mut state = ExcalidrawViewState::default();
        let colors = [Color32::BLACK];
        let fills = [Color32::WHITE];
        load_style_from_element(
            &mut state,
            &json!({"type":"image", "strokeWidth":2, "opacity":100}),
            &colors,
            &fills,
        );
        assert_eq!(state.arrow_type, xelements::ArrowType::Curved);
    }

    #[test]
    fn elbow_segments_normalize_the_visible_route_and_move_as_a_whole() {
        let mut element = json!({
            "type":"arrow",
            "x":100.0,
            "y":100.0,
            "points":[[0.0,0.0],[200.0,100.0]],
            "elbowed":true,
            "roundness":null
        });
        normalize_elbow_points(&mut element);
        assert_eq!(
            element["points"],
            json!([[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [200.0, 100.0]])
        );

        move_elbow_segment(&mut element, 1, egui::vec2(40.0, 80.0));
        assert_eq!(
            element["points"],
            json!([[0.0, 0.0], [140.0, 0.0], [140.0, 100.0], [200.0, 100.0]])
        );
        let absolute = linear_absolute_points(&element);
        assert!(xgeometry::orthogonal(&model_points(&absolute)));

        move_elbow_segment(&mut element, 0, egui::vec2(40.0, 30.0));
        assert_eq!(
            element["points"],
            json!([[0.0, 0.0], [140.0, 0.0], [140.0, 70.0], [200.0, 70.0]])
        );
        assert_eq!(element["y"], json!(130.0));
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

#[test]
fn measure_paint_lookups() {
    for count in [100, 500, 1000] {
        let mut elements = Vec::new();
        for i in 0..count {
            elements.push(json!({"type":"arrow","id":i.to_string(),"frameId":"f"}));
        }
        for i in 0..count {
            elements.push(json!({"type":"text","containerId":i.to_string(),"x":i}));
        }
        elements.push(json!({"type":"frame","id":"f","width":120,"height":120}));
        let mut samples = Vec::new();
        for _ in 0..3 {
            let start = Instant::now();
            let original: Vec<_> = elements
                .iter()
                .map(|element| {
                    let frame = frame_clip(&elements, element);
                    let label = if element["type"] == "arrow" && element["id"].is_string() {
                        elements.iter().find(|e| {
                            visible(e) && e["type"] == "text" && e["containerId"] == element["id"]
                        })
                    } else {
                        None
                    };
                    (frame, label)
                })
                .collect();
            let old = start.elapsed();
            let start = Instant::now();
            let clips = PaintClips::new(&elements);
            let indexed: Vec<_> = elements
                .iter()
                .map(|element| (clips.frame(element), clips.arrow_label(element)))
                .collect();
            let new = start.elapsed();
            assert_eq!(original, indexed);
            samples.push((old, new));
        }
        eprintln!("Paint lookups for {count} framed arrows and {count} labels: {samples:?}");
    }
}
