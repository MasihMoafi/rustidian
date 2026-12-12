use super::geometry::{Box2, Point};
use serde_json::{Value, json};

pub const FILL_STYLES: [&str; 3] = ["hachure", "cross-hatch", "solid"];
pub const ARROWHEADS: [&str; 13] = [
    "arrow",
    "bar",
    "dot",
    "triangle",
    "triangle_outline",
    "circle",
    "circle_outline",
    "diamond",
    "diamond_outline",
    "crowfoot_one",
    "crowfoot_many",
    "crowfoot_one_or_many",
    "none",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowType {
    Sharp,
    Curved,
    Elbow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Distribute {
    Horizontally,
    Vertically,
}

pub fn number(element: &Value, key: &str) -> f32 {
    element[key].as_f64().unwrap_or(0.0) as f32
}

pub fn visible(element: &Value) -> bool {
    !element["isDeleted"].as_bool().unwrap_or(false)
}

pub fn id(element: &Value) -> Option<&str> {
    element["id"].as_str()
}

pub fn selected(element: &Value, ids: &[String]) -> bool {
    visible(element) && id(element).is_some_and(|id| ids.iter().any(|item| item == id))
}

pub fn linear(element: &Value) -> bool {
    matches!(
        element["type"].as_str(),
        Some("line" | "arrow" | "freedraw")
    )
}

pub fn closed_path(element: &Value) -> bool {
    if !matches!(element["type"].as_str(), Some("line" | "freedraw")) {
        return false;
    }
    let Some(points) = element["points"].as_array().filter(|p| p.len() >= 3) else {
        return false;
    };
    let (a, b) = (&points[0], &points[points.len() - 1]);
    let (Some(ax), Some(ay), Some(bx), Some(by)) =
        (a[0].as_f64(), a[1].as_f64(), b[0].as_f64(), b[1].as_f64())
    else {
        return false;
    };
    (ax - bx).hypot(ay - by) <= 8.
}

pub fn note_date(element: &Value) -> Option<String> {
    let time = element["created"].as_i64()?;
    Some(
        chrono::DateTime::from_timestamp_millis(time)?
            .format("%-d %b")
            .to_string(),
    )
}

pub fn shape(element: &Value) -> bool {
    matches!(
        element["type"].as_str(),
        Some("rectangle" | "diamond" | "ellipse" | "stickynote")
    )
}

pub fn bindable_container(element: &Value) -> bool {
    matches!(
        element["type"].as_str(),
        Some("rectangle" | "diamond" | "ellipse" | "stickynote" | "text" | "image" | "frame")
    ) && (element["type"].as_str() != Some("text") || element["containerId"].is_null())
}

pub fn linear_points(element: &Value) -> Vec<Point> {
    let origin = Point::new(number(element, "x"), number(element, "y"));
    if let Some(points) = element["points"]
        .as_array()
        .filter(|points| !points.is_empty())
    {
        return points
            .iter()
            .filter_map(|point| {
                Some(Point::new(
                    origin.x + point[0].as_f64()? as f32,
                    origin.y + point[1].as_f64()? as f32,
                ))
            })
            .collect();
    }
    if linear(element) {
        vec![
            origin,
            origin + Point::new(number(element, "width"), number(element, "height")),
        ]
    } else {
        Vec::new()
    }
}

pub fn write_linear_points(element: &mut Value, mut points: Vec<Point>) {
    if points.is_empty() {
        return;
    }
    let first = points[0];
    let mut min = first;
    let mut max = first;
    for point in &points {
        min.x = min.x.min(point.x);
        min.y = min.y.min(point.y);
        max.x = max.x.max(point.x);
        max.y = max.y.max(point.y);
    }
    element["x"] = json!(first.x);
    element["y"] = json!(first.y);
    element["width"] = json!(max.x - min.x);
    element["height"] = json!(max.y - min.y);
    for point in &mut points {
        point.x -= first.x;
        point.y -= first.y;
    }
    element["points"] = json!(
        points
            .iter()
            .map(|point| vec![point.x, point.y])
            .collect::<Vec<_>>()
    );
}

pub fn bounds(element: &Value) -> Box2 {
    if linear(element) {
        let points = linear_points(element);
        if let Some(first) = points.first().copied() {
            let mut min = first;
            let mut max = first;
            for point in &points {
                min.x = min.x.min(point.x);
                min.y = min.y.min(point.y);
                max.x = max.x.max(point.x);
                max.y = max.y.max(point.y);
            }
            return Box2 { min, max };
        }
    }
    let origin = Point::new(number(element, "x"), number(element, "y"));
    Box2::new(
        origin,
        origin + Point::new(number(element, "width"), number(element, "height")),
    )
}

pub fn selection_bounds(elements: &[Value], ids: &[String]) -> Option<Box2> {
    elements
        .iter()
        .filter(|element| selected(element, ids))
        .map(bounds)
        .reduce(Box2::union)
}

pub fn align_elements(elements: &mut [Value], ids: &[String], align: Align) -> bool {
    let boxes: Vec<Box2> = elements
        .iter()
        .filter(|element| selected(element, ids))
        .map(bounds)
        .collect();
    if boxes.len() < 2 {
        return false;
    }
    let left = boxes.iter().map(|b| b.min.x).fold(f32::INFINITY, f32::min);
    let right = boxes
        .iter()
        .map(|b| b.max.x)
        .fold(f32::NEG_INFINITY, f32::max);
    let top = boxes.iter().map(|b| b.min.y).fold(f32::INFINITY, f32::min);
    let bottom = boxes
        .iter()
        .map(|b| b.max.y)
        .fold(f32::NEG_INFINITY, f32::max);
    let center_x = (left + right) * 0.5;
    let center_y = (top + bottom) * 0.5;
    let mut changed = false;
    for element in elements.iter_mut().filter(|element| selected(element, ids)) {
        let b = bounds(element);
        let delta = match align {
            Align::Left => Point::new(left - b.min.x, 0.0),
            Align::Center => Point::new(center_x - b.center().x, 0.0),
            Align::Right => Point::new(right - b.max.x, 0.0),
            Align::Top => Point::new(0.0, top - b.min.y),
            Align::Middle => Point::new(0.0, center_y - b.center().y),
            Align::Bottom => Point::new(0.0, bottom - b.max.y),
        };
        if delta.length_sq() > f32::EPSILON {
            element["x"] = json!(number(element, "x") + delta.x);
            element["y"] = json!(number(element, "y") + delta.y);
            changed = true;
        }
    }
    changed
}

pub fn distribute_elements(elements: &mut [Value], ids: &[String], mode: Distribute) -> bool {
    let (key, axis): (&str, fn(Point) -> f32) = match mode {
        Distribute::Horizontally => ("x", |p| p.x),
        Distribute::Vertically => ("y", |p| p.y),
    };
    let mut entries: Vec<_> = elements
        .iter_mut()
        .filter(|element| selected(element, ids))
        .map(|element| {
            let b = bounds(element);
            (axis(b.center()), axis(b.max) - axis(b.min), element)
        })
        .collect();
    if entries.len() < 3 {
        return false;
    }
    entries.sort_by(|a, b| a.0.total_cmp(&b.0));
    let end = entries.len() - 1;
    let first = entries[0].0;
    let last = entries[end].0;
    let span = last - first + (entries[0].1 + entries[end].1) * 0.5;
    let occupied = entries.iter().map(|entry| entry.1).sum::<f32>();
    let gap = (span - occupied) / end as f32;
    let mut cursor = first + entries[0].1 * 0.5 + gap;
    let mut changed = false;
    for (i, (center, size, element)) in entries[1..end].iter_mut().enumerate() {
        // Equal edge gaps match the live app for unequal objects. When the
        // objects cannot fit, keep the center-spacing fallback for overlaps.
        let target = if gap < 0. {
            first + (last - first) * (i + 1) as f32 / end as f32
        } else {
            cursor + *size * 0.5
        };
        cursor += *size + gap;
        let delta = target - *center;
        if delta.abs() > f32::EPSILON {
            element[key] = json!(number(element, key) + delta);
            changed = true;
        }
    }
    changed
}

pub fn normalized_arrowhead(value: Option<&str>) -> Option<&'static str> {
    match value {
        None | Some("") | Some("none") | Some("null") => None,
        Some("line") | Some("bar") => Some("bar"),
        Some(kind) => ARROWHEADS
            .iter()
            .copied()
            .find(|known| *known == kind)
            .filter(|kind| *kind != "none")
            .or(Some("arrow")),
    }
}

pub fn set_fill_style(element: &mut Value, style: &str) {
    let style = FILL_STYLES
        .iter()
        .copied()
        .find(|known| *known == style)
        .unwrap_or("solid");
    element["fillStyle"] = json!(style);
}

pub fn set_roughness(element: &mut Value, roughness: i64) {
    element["roughness"] = json!(roughness.clamp(0, 2));
}

pub fn set_edges(element: &mut Value, round: bool) {
    if !round {
        element["roundness"] = Value::Null;
    } else if matches!(element["type"].as_str(), Some("line" | "arrow")) {
        element["roundness"] = json!({"type": 2});
    } else {
        element["roundness"] = json!({"type": 3});
    }
}

pub fn set_arrow_type(element: &mut Value, arrow_type: ArrowType) {
    match arrow_type {
        ArrowType::Sharp => {
            element["roundness"] = Value::Null;
            element["elbowed"] = json!(false);
        }
        ArrowType::Curved => {
            element["roundness"] = json!({"type": 2});
            element["elbowed"] = json!(false);
        }
        ArrowType::Elbow => {
            element["roundness"] = Value::Null;
            element["elbowed"] = json!(true);
        }
    }
}

pub fn arrow_type(element: &Value) -> ArrowType {
    if element["elbowed"].as_bool().unwrap_or(false) {
        ArrowType::Elbow
    } else if element["roundness"].is_null() {
        ArrowType::Sharp
    } else {
        ArrowType::Curved
    }
}

pub const STYLE_KEYS: [&str; 16] = [
    "strokeColor",
    "backgroundColor",
    "fillStyle",
    "strokeWidth",
    "strokeStyle",
    "strokeOptions",
    "roughness",
    "roundness",
    "opacity",
    "fontSize",
    "fontFamily",
    "textAlign",
    "startArrowhead",
    "endArrowhead",
    "elbowed",
    "scale",
];

pub fn copy_style(element: &Value) -> Value {
    let mut style = serde_json::Map::new();
    for key in STYLE_KEYS {
        if !element[key].is_null() || matches!(key, "roundness" | "startArrowhead" | "endArrowhead")
        {
            style.insert(key.to_owned(), element[key].clone());
        }
    }
    Value::Object(style)
}

pub fn apply_style(element: &mut Value, style: &Value) -> bool {
    let mut changed = false;
    for key in STYLE_KEYS {
        if (!style[key].is_null() || matches!(key, "roundness" | "startArrowhead" | "endArrowhead"))
            && style.get(key).is_some()
            && element[key] != style[key]
        {
            element[key] = style[key].clone();
            changed = true;
        }
    }
    changed
}

pub fn set_locked(elements: &mut [Value], ids: &[String], locked: bool) -> bool {
    let mut changed = false;
    for element in elements.iter_mut().filter(|element| selected(element, ids)) {
        if element["locked"].as_bool().unwrap_or(false) != locked {
            element["locked"] = json!(locked);
            changed = true;
        }
    }
    changed
}

pub fn should_lock(elements: &[Value], ids: &[String]) -> bool {
    elements
        .iter()
        .filter(|element| selected(element, ids))
        .all(|element| !element["locked"].as_bool().unwrap_or(false))
}

fn swap_arrow_ends(element: &mut Value) {
    if element["type"].as_str() != Some("arrow") {
        return;
    }
    let start = element["startArrowhead"].clone();
    element["startArrowhead"] = element["endArrowhead"].clone();
    element["endArrowhead"] = start;
    let start_binding = element["startBinding"].clone();
    element["startBinding"] = element["endBinding"].clone();
    element["endBinding"] = start_binding;
}

pub fn flip_elements(elements: &mut [Value], ids: &[String], horizontal: bool) -> bool {
    let Some(selection) = selection_bounds(elements, ids) else {
        return false;
    };
    let mirror_min = if horizontal {
        selection.min.x
    } else {
        selection.min.y
    };
    let mirror_max = if horizontal {
        selection.max.x
    } else {
        selection.max.y
    };
    let mut changed = false;
    for element in elements.iter_mut().filter(|element| selected(element, ids)) {
        let width = number(element, "width").abs();
        let height = number(element, "height").abs();
        if horizontal {
            element["x"] = json!(mirror_min + mirror_max - (number(element, "x") + width));
        } else {
            element["y"] = json!(mirror_min + mirror_max - (number(element, "y") + height));
        }
        if linear(element)
            && let Some(points) = element["points"].as_array_mut()
        {
            for point in points {
                if horizontal {
                    if let Some(x) = point[0].as_f64() {
                        point[0] = json!(width as f64 - x);
                    }
                } else if let Some(y) = point[1].as_f64() {
                    point[1] = json!(height as f64 - y);
                }
            }
        }
        if element["type"].as_str() == Some("image") {
            let index = if horizontal { 0 } else { 1 };
            let scale = element["scale"][index].as_f64().unwrap_or(1.0);
            element["scale"][index] = json!(-scale);
        }
        if number(element, "angle").abs() > f32::EPSILON {
            element["angle"] = json!(-number(element, "angle"));
        }
        swap_arrow_ends(element);
        changed = true;
    }
    changed
}

pub fn frame_at(elements: &[Value], point: Point) -> Option<String> {
    elements
        .iter()
        .filter(|element| {
            visible(element)
                && matches!(element["type"].as_str(), Some("frame" | "magicframe"))
                && bounds(element).contains(point)
        })
        .filter_map(|element| id(element).map(str::to_owned))
        .next_back()
}

pub fn refresh_frame_membership(elements: &mut [Value], previous: &[Value]) -> bool {
    let old: std::collections::HashMap<&str, &Value> = previous
        .iter()
        .filter_map(|element| Some((id(element)?, element)))
        .collect();
    let next: Vec<Option<Value>> = elements
        .iter()
        .map(|element| {
            if !visible(element) || matches!(element["type"].as_str(), Some("frame" | "magicframe"))
            {
                return None;
            }
            let element_id = id(element)?;
            let before = old.get(element_id).copied();
            let center = bounds(element).center();
            let still_in_owner = before
                .and_then(|item| item["frameId"].as_str())
                .is_some_and(|owner| {
                    element["frameId"].as_str() == Some(owner)
                        && elements.iter().any(|frame| {
                            visible(frame)
                                && matches!(frame["type"].as_str(), Some("frame" | "magicframe"))
                                && id(frame) == Some(owner)
                                && bounds(frame).contains(center)
                        })
                });
            if still_in_owner {
                return None;
            }
            let old_owner = before.and_then(|item| frame_at(previous, bounds(item).center()));
            let new_owner = frame_at(elements, center);
            // Preserve imported memberships when this edit did not change containment.
            (before.is_none() || old_owner != new_owner)
                .then(|| new_owner.map_or(Value::Null, |frame_id| json!(frame_id)))
        })
        .collect();
    let mut changed = false;
    for (element, owner) in elements.iter_mut().zip(next) {
        if let Some(owner) = owner
            && element["frameId"] != owner
        {
            element["frameId"] = owner;
            changed = true;
        }
    }
    changed
}

pub fn selection_with_frame_children(elements: &[Value], ids: &[String]) -> Vec<String> {
    let mut out = ids.to_vec();
    for element in elements.iter().filter(|element| visible(element)) {
        let Some(frame_id) = element["frameId"].as_str() else {
            continue;
        };
        if ids.iter().any(|id| id == frame_id)
            && let Some(element_id) = id(element)
            && !out.iter().any(|existing| existing == element_id)
        {
            out.push(element_id.to_owned());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(id: &str, x: f32, y: f32, width: f32, height: f32) -> Value {
        json!({"id":id,"type":"rectangle","x":x,"y":y,"width":width,"height":height,"isDeleted":false})
    }

    #[test]
    fn fill_styles_roughness_edges_and_arrow_types_persist_schema_values() {
        let mut element = rect("shape", 0.0, 0.0, 10.0, 10.0);
        set_fill_style(&mut element, "cross-hatch");
        set_roughness(&mut element, 2);
        set_edges(&mut element, true);
        assert_eq!(element["fillStyle"], "cross-hatch");
        assert_eq!(element["roughness"], 2);
        assert_eq!(element["roundness"]["type"], 3);
        set_edges(&mut element, false);
        assert!(element["roundness"].is_null());

        let mut arrow = json!({"type":"arrow","points":[[0,0],[10,10]]});
        set_arrow_type(&mut arrow, ArrowType::Curved);
        assert_eq!(arrow["roundness"]["type"], 2);
        assert_eq!(arrow["elbowed"], false);
        set_arrow_type(&mut arrow, ArrowType::Elbow);
        assert!(arrow["roundness"].is_null());
        assert_eq!(arrow["elbowed"], true);
        assert_eq!(arrow_type(&arrow), ArrowType::Elbow);
        set_arrow_type(&mut arrow, ArrowType::Sharp);
        assert_eq!(arrow_type(&arrow), ArrowType::Sharp);
    }

    #[test]
    fn distribute_unequal_boxes_like_the_live_layout_capture() {
        let original = [
            rect("middle", 522., 361., 60., 50.),
            rect("end", 822., 530., 130., 100.),
            rect("start", 334., 190., 110., 80.),
            rect("outside", 460., 290., 35., 30.),
        ];
        let ids = ["start".into(), "middle".into(), "end".into()];
        for (mode, key, expected) in [
            (Distribute::Horizontally, "x", 603.),
            (Distribute::Vertically, "y", 375.),
        ] {
            let mut elements = original.clone();
            assert!(distribute_elements(&mut elements, &ids, mode));
            let mut updated = original.clone();
            updated[0][key] = json!(expected);
            assert_eq!(elements, updated);
            assert!(!distribute_elements(&mut elements, &ids, mode));
        }
    }

    #[test]
    fn align_and_distribute_use_selection_bounds() {
        let mut elements = vec![
            rect("a", 0.0, 0.0, 10.0, 10.0),
            rect("b", 30.0, 20.0, 20.0, 10.0),
            rect("c", 90.0, 50.0, 10.0, 20.0),
        ];
        let ids = vec!["a".into(), "b".into(), "c".into()];
        assert!(align_elements(&mut elements, &ids, Align::Left));
        assert_eq!(number(&elements[0], "x"), 0.0);
        assert_eq!(number(&elements[1], "x"), 0.0);
        assert_eq!(number(&elements[2], "x"), 0.0);
        assert!(distribute_elements(
            &mut elements,
            &ids,
            Distribute::Vertically
        ));
        assert_eq!(number(&elements[1], "y"), 25.);
        assert!(!distribute_elements(
            &mut elements,
            &["a".into(), "b".into()],
            Distribute::Horizontally
        ));
    }

    #[test]
    fn copy_and_paste_style_carries_excalidraw_paint_text_and_arrow_fields() {
        let source = json!({
            "strokeColor":"#e03131","backgroundColor":"#ffc9c9","fillStyle":"hachure",
            "strokeWidth":4,"strokeStyle":"dotted","roughness":2,"roundness":{"type":2},
            "opacity":45,"fontSize":28,"fontFamily":3,"textAlign":"center",
            "startArrowhead":"dot","endArrowhead":"triangle","elbowed":true,"scale":[1,-1],
            "link":"https://example.invalid","x":99
        });
        let style = copy_style(&source);
        let mut target = rect("target", 0.0, 0.0, 10.0, 10.0);
        assert!(apply_style(&mut target, &style));
        assert_eq!(target["strokeColor"], "#e03131");
        assert_eq!(target["fillStyle"], "hachure");
        assert_eq!(target["strokeWidth"], 4);
        assert_eq!(target["fontFamily"], 3);
        assert_eq!(target["endArrowhead"], "triangle");
        assert_eq!(target["elbowed"], true);
        assert!(target.get("link").is_none());
        assert_eq!(number(&target, "x"), 0.0);
    }

    #[test]
    fn mixed_lock_selection_unlocks_instead_of_locking_the_rest() {
        let mut elements = vec![
            rect("locked", 0.0, 0.0, 10.0, 10.0),
            rect("unlocked", 20.0, 0.0, 10.0, 10.0),
        ];
        elements[0]["locked"] = json!(true);
        let ids = vec!["locked".into(), "unlocked".into()];
        assert!(!should_lock(&elements, &ids));
        assert!(set_locked(&mut elements, &ids, false));
        assert_eq!(elements[0]["locked"], false);
        assert!(!elements[1]["locked"].as_bool().unwrap_or(false));
        assert!(should_lock(&elements, &ids));
    }

    #[test]
    fn flipping_mirrors_linear_points_swaps_arrow_ends_and_flips_images() {
        let mut elements = vec![
            json!({"id":"arrow","type":"arrow","x":0,"y":0,"width":100,"height":50,"points":[[0,0],[100,50]],"startArrowhead":"dot","endArrowhead":"arrow","startBinding":{"elementId":"a"},"endBinding":{"elementId":"b"}}),
            json!({"id":"image","type":"image","x":120,"y":0,"width":20,"height":20,"scale":[1,1]}),
        ];
        let ids = vec!["arrow".into(), "image".into()];
        assert!(flip_elements(&mut elements, &ids, true));
        assert_eq!(number(&elements[0], "x"), 40.0);
        assert_eq!(elements[0]["points"][1][0], 0.0);
        assert_eq!(elements[0]["startArrowhead"], "arrow");
        assert_eq!(elements[0]["endArrowhead"], "dot");
        assert_eq!(elements[0]["startBinding"]["elementId"], "b");
        assert_eq!(elements[1]["scale"][0], -1.0);
    }

    #[test]
    fn frame_membership_follows_element_centers_and_frame_children_expand_selection() {
        let mut elements = vec![
            json!({"id":"frame","type":"frame","x":0,"y":0,"width":100,"height":100}),
            json!({"id":"inside","type":"rectangle","x":10,"y":10,"width":20,"height":20,"frameId":null}),
            json!({"id":"outside","type":"rectangle","x":200,"y":10,"width":20,"height":20,"frameId":"frame"}),
        ];
        assert!(refresh_frame_membership(&mut elements, &[]));
        assert_eq!(elements[1]["frameId"], "frame");
        assert!(elements[2]["frameId"].is_null());
        assert_eq!(
            selection_with_frame_children(&elements, &["frame".into()]),
            vec!["frame", "inside"]
        );
    }

    #[test]
    fn membership_changes_only_when_containment_changes() {
        let before = vec![
            json!({"id":"frame","type":"frame","x":0,"y":0,"width":100,"height":100}),
            json!({"id":"imported","type":"rectangle","x":10,"y":10,"width":10,"height":10,"frameId":"legacy","extra":"keep"}),
            json!({"id":"moved","type":"rectangle","x":200,"y":10,"width":10,"height":10,"frameId":null}),
        ];
        let mut after = before.clone();
        after[2]["x"] = json!(20);
        after.push(json!({"id":"new","type":"rectangle","x":30,"y":10,"width":10,"height":10,"frameId":null}));
        assert!(refresh_frame_membership(&mut after, &before));
        assert_eq!(after[1]["frameId"], "legacy");
        assert_eq!(after[1]["extra"], "keep");
        assert_eq!(after[2]["frameId"], "frame");
        assert_eq!(after[3]["frameId"], "frame");
        let before_exit = after.clone();
        after[2]["x"] = json!(200);
        assert!(refresh_frame_membership(&mut after, &before_exit));
        assert!(after[2]["frameId"].is_null());
    }

    #[test]
    fn overlapping_new_frame_does_not_steal_existing_children() {
        let before = vec![
            json!({"id":"frame","type":"frame","x":0,"y":0,"width":100,"height":100}),
            json!({"id":"child","type":"rectangle","x":20,"y":20,"width":10,"height":10,"frameId":"frame"}),
        ];
        let mut after = before.clone();
        after.push(json!({"id":"copy","type":"frame","x":10,"y":10,"width":100,"height":100}));
        after.push(json!({"id":"copy-child","type":"rectangle","x":30,"y":30,"width":10,"height":10,"frameId":"copy"}));
        refresh_frame_membership(&mut after, &before);
        assert_eq!(after[1]["frameId"], "frame");
        assert_eq!(after[3]["frameId"], "copy");
    }

    #[test]
    fn linear_point_writing_normalizes_origin_size_and_relative_points() {
        let mut element = json!({"type":"arrow"});
        write_linear_points(
            &mut element,
            vec![
                Point::new(20.0, 30.0),
                Point::new(10.0, 50.0),
                Point::new(30.0, 20.0),
            ],
        );
        assert_eq!(number(&element, "x"), 20.0);
        assert_eq!(number(&element, "y"), 30.0);
        assert_eq!(number(&element, "width"), 20.0);
        assert_eq!(number(&element, "height"), 30.0);
        assert_eq!(element["points"][1][0], -10.0);
        assert_eq!(element["points"][2][1], -10.0);
        assert_eq!(linear_points(&element).len(), 3);
    }

    #[test]
    fn all_schema_arrowheads_are_recognized_and_none_is_empty() {
        for kind in [
            "arrow",
            "bar",
            "dot",
            "triangle",
            "triangle_outline",
            "circle",
            "circle_outline",
            "diamond",
            "diamond_outline",
            "crowfoot_one",
            "crowfoot_many",
            "crowfoot_one_or_many",
        ] {
            assert_eq!(normalized_arrowhead(Some(kind)), Some(kind));
        }
        assert_eq!(normalized_arrowhead(Some("line")), Some("bar"));
        assert_eq!(normalized_arrowhead(None), None);
        assert_eq!(normalized_arrowhead(Some("none")), None);
    }
}
