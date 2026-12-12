use super::elements::{
    bindable_container, bounds, id, linear_points, number, visible, write_linear_points,
};
use super::geometry::{Box2, Point};
use serde_json::{Value, json};

fn cross(a: Point, b: Point) -> f32 {
    a.x * b.y - a.y * b.x
}

fn rotate_delta(delta: Point, angle: f32) -> Point {
    if angle.abs() < f32::EPSILON {
        return delta;
    }
    let (sin, cos) = angle.sin_cos();
    Point::new(delta.x * cos - delta.y * sin, delta.x * sin + delta.y * cos)
}

fn rotate_point(point: Point, center: Point, angle: f32) -> Point {
    center + rotate_delta(point - center, angle)
}

fn world_linear_points(element: &Value) -> Vec<Point> {
    let center = Point::new(
        number(element, "x") + number(element, "width") * 0.5,
        number(element, "y") + number(element, "height") * 0.5,
    );
    linear_points(element)
        .into_iter()
        .map(|point| rotate_point(point, center, number(element, "angle")))
        .collect()
}

fn write_world_linear_points(element: &mut Value, points: &[Point]) {
    let Some(origin) = points.first().copied() else {
        return;
    };
    let rotation = number(element, "angle");
    if rotation.abs() < f32::EPSILON {
        write_linear_points(element, points.to_vec());
        return;
    }
    let mut min = Point::default();
    let mut max = Point::default();
    for point in points {
        let delta = rotate_delta(*point - origin, -rotation);
        min.x = min.x.min(delta.x);
        min.y = min.y.min(delta.y);
        max.x = max.x.max(delta.x);
        max.y = max.y.max(delta.y);
    }
    let center = origin + rotate_delta((max - min) * 0.5, rotation);
    let local: Vec<Point> = points
        .iter()
        .map(|point| rotate_point(*point, center, -rotation))
        .collect();
    write_linear_points(element, local);
}

fn angle(element: &Value) -> f32 {
    number(element, "angle")
}

fn unrotated_polygon(element: &Value) -> Vec<Point> {
    let b = bounds(element);
    match element["type"].as_str() {
        Some("diamond") => vec![
            Point::new(b.center().x, b.min.y),
            Point::new(b.max.x, b.center().y),
            Point::new(b.center().x, b.max.y),
            Point::new(b.min.x, b.center().y),
        ],
        Some("ellipse") => (0..48)
            .map(|index| {
                let t = index as f32 * std::f32::consts::TAU / 48.0;
                Point::new(
                    b.center().x + t.cos() * b.width() * 0.5,
                    b.center().y + t.sin() * b.height() * 0.5,
                )
            })
            .collect(),
        _ => vec![
            b.min,
            Point::new(b.max.x, b.min.y),
            b.max,
            Point::new(b.min.x, b.max.y),
        ],
    }
}

pub fn outline(element: &Value) -> Vec<Point> {
    let b = bounds(element);
    let center = b.center();
    let rotation = angle(element);
    unrotated_polygon(element)
        .into_iter()
        .map(|point| rotate_point(point, center, rotation))
        .collect()
}

fn ray_edge_intersection(
    center: Point,
    direction: Point,
    a: Point,
    b: Point,
) -> Option<(f32, f32)> {
    let edge = b - a;
    let denominator = cross(direction, edge);
    if denominator.abs() <= f32::EPSILON {
        return None;
    }
    let offset = a - center;
    let along_ray = cross(offset, edge) / denominator;
    let along_edge = cross(offset, direction) / denominator;
    (along_ray > f32::EPSILON && (0.0..=1.0).contains(&along_edge))
        .then_some((along_ray, along_edge))
}

fn edge_intersection(element: &Value, toward: Point) -> Option<(Point, Point)> {
    let polygon = outline(element);
    if polygon.len() < 3 {
        return None;
    }
    let center = polygon
        .iter()
        .copied()
        .reduce(|sum, point| sum + point)
        .unwrap_or_default()
        / polygon.len() as f32;
    let mut direction = toward - center;
    if direction.length_sq() <= f32::EPSILON {
        direction = Point::new(1.0, 0.0);
    }
    let mut nearest: Option<(f32, Point, Point)> = None;
    for index in 0..polygon.len() {
        let a = polygon[index];
        let b = polygon[(index + 1) % polygon.len()];
        let Some((along_ray, _)) = ray_edge_intersection(center, direction, a, b) else {
            continue;
        };
        if nearest.is_some_and(|(best, _, _)| along_ray >= best) {
            continue;
        }
        let edge = b - a;
        let mut normal = Point::new(edge.y, -edge.x);
        if normal.length_sq() <= f32::EPSILON {
            continue;
        }
        normal = normal / normal.length();
        if normal.x * direction.x + normal.y * direction.y < 0.0 {
            normal = normal * -1.0;
        }
        nearest = Some((along_ray, center + direction * along_ray, normal));
    }
    nearest.map(|(_, point, normal)| (point, normal))
}

pub fn edge_anchor(element: &Value, toward: Point, gap: f32) -> Option<Point> {
    edge_intersection(element, toward).map(|(point, normal)| point + normal * gap.max(0.0))
}

fn normalized_fixed_point(element: &Value, point: Point) -> [f32; 2] {
    let b = bounds(element);
    [
        ((point.x - b.min.x) / b.width().max(1.0)).clamp(0.0, 1.0),
        ((point.y - b.min.y) / b.height().max(1.0)).clamp(0.0, 1.0),
    ]
}

fn focus(element: &Value, point: Point, normal: Point) -> f32 {
    let b = bounds(element);
    let center = b.center();
    if normal.x.abs() > normal.y.abs() {
        ((point.y - center.y) / (b.height() * 0.5).max(1.0)).clamp(-1.0, 1.0)
    } else {
        ((point.x - center.x) / (b.width() * 0.5).max(1.0)).clamp(-1.0, 1.0)
    }
}

pub fn binding_value(target: &Value, endpoint: Point, toward: Point) -> Option<Value> {
    let (edge, normal) = edge_intersection(target, toward)?;
    let gap = endpoint.distance(edge).clamp(1.0, 64.0);
    let fixed = normalized_fixed_point(target, edge);
    Some(json!({
        "elementId": id(target)?,
        "focus": focus(target, edge, normal),
        "gap": gap,
        "fixedPoint": fixed,
    }))
}

/// Test a target in its own coordinate system. Negative margins test the
/// interior away from the stroke, positive ones include the grab tolerance.
pub fn contains_with_margin(element: &Value, point: Point, margin: f32) -> bool {
    let b = bounds(element);
    let center = b.center();
    let local = rotate_point(point, center, -angle(element));
    let area = b.expand(margin);
    if !area.contains(local) {
        return false;
    }
    let dx = (local.x - center.x).abs() / (area.width() * 0.5).max(0.001);
    let dy = (local.y - center.y).abs() / (area.height() * 0.5).max(0.001);
    match element["type"].as_str() {
        Some("ellipse") => dx * dx + dy * dy <= 1.0,
        Some("diamond") => dx + dy <= 1.0,
        _ => true,
    }
}

pub fn bindable_at(elements: &[Value], point: Point, exclude: &str, radius: f32) -> Option<String> {
    elements.iter().rev().find_map(|element| {
        let element_id = id(element)?;
        (element_id != exclude
            && visible(element)
            && bindable_container(element)
            && contains_with_margin(element, point, radius))
        .then(|| element_id.to_owned())
    })
}

fn inside_anchor(target: &Value, binding: &Value) -> Option<Point> {
    if binding["mode"] != "inside" {
        return None;
    }
    let fixed = &binding["fixedPoint"];
    let x = fixed[0].as_f64()? as f32;
    let y = fixed[1].as_f64()? as f32;
    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return None;
    }
    let b = bounds(target);
    let local = b.min + Point::new(x * b.width(), y * b.height());
    Some(rotate_point(local, b.center(), angle(target)))
}

fn updated_binding(existing: &Value, next: Option<&Value>) -> Value {
    let Some(next) = next else {
        return Value::Null;
    };
    if existing["elementId"] == next["elementId"]
        && let (Some(mut original), Some(fields)) =
            (existing.as_object().cloned(), next.as_object())
    {
        original.extend(
            fields
                .iter()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
        Value::Object(original)
    } else {
        next.clone()
    }
}

pub fn detach_endpoint(elements: &mut [Value], arrow_id: &str, start: bool) {
    let Some(arrow) = elements
        .iter_mut()
        .find(|e| e["type"] == "arrow" && id(e) == Some(arrow_id))
    else {
        return;
    };
    let (key, other) = if start {
        ("startBinding", "endBinding")
    } else {
        ("endBinding", "startBinding")
    };
    let Some(target) = arrow[key]["elementId"].as_str().map(str::to_owned) else {
        return;
    };
    arrow[key] = Value::Null;
    if arrow[other]["elementId"] == target {
        return;
    }
    if let Some(links) = elements
        .iter_mut()
        .find(|e| id(e) == Some(target.as_str()))
        .and_then(|e| e.get_mut("boundElements"))
        .and_then(Value::as_array_mut)
    {
        links.retain(|e| e["type"] != "arrow" || id(e) != Some(arrow_id));
    }
}

pub fn bind_arrow_endpoints(elements: &mut [Value], arrow_id: &str, radius: f32) -> bool {
    let Some(arrow_index) = elements.iter().position(|element| {
        visible(element) && element["type"] == "arrow" && id(element) == Some(arrow_id)
    }) else {
        return false;
    };
    let points = world_linear_points(&elements[arrow_index]);
    let (Some(start), Some(end)) = (points.first().copied(), points.last().copied()) else {
        return false;
    };
    let start_target = bindable_at(elements, start, arrow_id, radius);
    let end_target = bindable_at(elements, end, arrow_id, radius);
    let start_toward = points.get(1).copied().unwrap_or(end);
    let end_toward = points
        .get(points.len().saturating_sub(2))
        .copied()
        .unwrap_or(start);
    let binding_for = |key: &str, target_id: &Option<String>, endpoint: Point, toward: Point| {
        target_id.as_ref().and_then(|target_id| {
            elements
                .iter()
                .find(|element| id(element) == Some(target_id.as_str()))
                .and_then(|target| {
                    let arrow = &elements[arrow_index];
                    let previous = &arrow[key];
                    let retained =
                        previous["elementId"] == target_id.as_str() && previous["mode"] == "inside";
                    // An interior endpoint stays inside its target even on a
                    // two-point arrow. Do not turn old edge bindings into
                    // interior anchors just because a target moved over them.
                    let new_target = previous["elementId"] != target_id.as_str();
                    if (retained
                        || (new_target
                            && arrow["elbowed"] != true
                            && super::elements::shape(target)))
                        && contains_with_margin(
                            target,
                            endpoint,
                            if retained { 0.0 } else { -radius },
                        )
                    {
                        let b = bounds(target);
                        let local = rotate_point(endpoint, b.center(), -angle(target));
                        return Some(json!({"elementId":target_id,"mode":"inside",
                            "fixedPoint":normalized_fixed_point(target, local)}));
                    }
                    let mut binding = binding_value(target, endpoint, toward)?;
                    if retained {
                        binding["mode"] = json!("orbit");
                    }
                    Some(binding)
                })
        })
    };
    let start_binding = binding_for("startBinding", &start_target, start, start_toward);
    let end_binding = binding_for("endBinding", &end_target, end, end_toward);
    let mut changed = false;
    {
        let arrow = &mut elements[arrow_index];
        let next_start = updated_binding(&arrow["startBinding"], start_binding.as_ref());
        let next_end = updated_binding(&arrow["endBinding"], end_binding.as_ref());
        if arrow["startBinding"] != next_start {
            arrow["startBinding"] = next_start;
            changed = true;
        }
        if arrow["endBinding"] != next_end {
            arrow["endBinding"] = next_end;
            changed = true;
        }
    }
    let targets: Vec<&str> = [start_binding.as_ref(), end_binding.as_ref()]
        .into_iter()
        .flatten()
        .filter_map(|binding| binding["elementId"].as_str())
        .collect();
    for element in elements.iter_mut() {
        let is_target = id(element).is_some_and(|id| targets.contains(&id));
        let mut found = false;
        if let Some(bound) = element
            .get_mut("boundElements")
            .and_then(Value::as_array_mut)
        {
            let before = bound.len();
            bound.retain(|item| {
                if item["id"].as_str() != Some(arrow_id) || item["type"] != "arrow" {
                    return true;
                }
                let keep = is_target && !found;
                found = true;
                keep
            });
            changed |= before != bound.len();
        }
        if is_target && !found {
            if !element["boundElements"].is_array() {
                element["boundElements"] = json!([]);
            }
            if let Some(bound) = element
                .get_mut("boundElements")
                .and_then(Value::as_array_mut)
            {
                bound.push(json!({"id": arrow_id, "type": "arrow"}));
                changed = true;
            }
        }
    }
    changed
}

pub fn bind_selected_arrows(elements: &mut [Value], ids: &[String], radius: f32) {
    let arrows: Vec<String> = elements
        .iter()
        .filter(|element| visible(element) && element["type"] == "arrow")
        .filter_map(|element| id(element))
        .filter(|id| ids.iter().any(|selected| selected.as_str() == *id))
        .map(str::to_owned)
        .collect();
    for arrow in arrows {
        bind_arrow_endpoints(elements, &arrow, radius);
    }
}

pub fn translate_bound_arrows(
    elements: &mut [Value],
    moved_ids: &[String],
    delta: Point,
    skip_ids: &[String],
) -> bool {
    if delta.length_sq() <= f32::EPSILON {
        return false;
    }
    let mut changed = false;
    for element in elements.iter_mut() {
        if !visible(element)
            || element["type"] != "arrow"
            || id(element).is_some_and(|id| skip_ids.iter().any(|skip| skip == id))
        {
            continue;
        }
        let start = element["startBinding"]["elementId"]
            .as_str()
            .is_some_and(|id| moved_ids.iter().any(|moved| moved == id));
        let end = element["endBinding"]["elementId"]
            .as_str()
            .is_some_and(|id| moved_ids.iter().any(|moved| moved == id));
        if !start && !end {
            continue;
        }
        let mut points = world_linear_points(element);
        if points.len() < 2 {
            continue;
        }
        if start && end {
            for point in &mut points {
                *point += delta;
            }
        } else if start {
            points[0] += delta;
        } else {
            let last = points.len() - 1;
            points[last] += delta;
        }
        write_world_linear_points(element, &points);
        changed = true;
    }
    changed
}

pub fn refresh_bound_arrows(elements: &mut [Value], target_ids: &[String]) -> bool {
    let targets: std::collections::HashMap<String, Value> = elements
        .iter()
        .filter(|element| {
            id(element).is_some_and(|element_id| {
                target_ids.iter().any(|target_id| target_id == element_id)
            })
        })
        .filter_map(|element| Some((id(element)?.to_owned(), element.clone())))
        .collect();
    if targets.is_empty() {
        return false;
    }
    let mut changed = false;
    for element in elements.iter_mut() {
        if element["type"].as_str() != Some("arrow") {
            continue;
        }
        let bindings = [
            (
                true,
                element["startBinding"]["elementId"]
                    .as_str()
                    .map(str::to_owned),
                element["startBinding"]["gap"].as_f64().unwrap_or(4.0) as f32,
            ),
            (
                false,
                element["endBinding"]["elementId"]
                    .as_str()
                    .map(str::to_owned),
                element["endBinding"]["gap"].as_f64().unwrap_or(4.0) as f32,
            ),
        ];
        if !bindings.iter().any(|(_, target, _)| {
            target
                .as_ref()
                .is_some_and(|target| targets.contains_key(target))
        }) {
            continue;
        }
        let mut points = world_linear_points(element);
        if points.len() < 2 {
            continue;
        }
        let original = points.clone();
        for (start_endpoint, target, gap) in bindings {
            let Some(target) = target.and_then(|target| targets.get(&target)) else {
                continue;
            };
            let (point_index, toward) = if start_endpoint {
                (0, points.get(1).copied().unwrap_or(points[0]))
            } else {
                (
                    points.len() - 1,
                    points
                        .get(points.len().saturating_sub(2))
                        .copied()
                        .unwrap_or(points[points.len() - 1]),
                )
            };
            let key = if start_endpoint {
                "startBinding"
            } else {
                "endBinding"
            };
            if let Some(anchor) =
                inside_anchor(target, &element[key]).or_else(|| edge_anchor(target, toward, gap))
            {
                points[point_index] = anchor;
            }
        }
        if points != original {
            write_world_linear_points(element, &points);
            changed = true;
        }
    }
    changed
}

pub fn drop_bindings_to(elements: &mut [Value], removed_ids: &[String]) {
    for element in elements.iter_mut() {
        if let Some(bound) = element
            .get_mut("boundElements")
            .and_then(Value::as_array_mut)
        {
            bound.retain(|item| {
                !item["id"]
                    .as_str()
                    .is_some_and(|id| removed_ids.iter().any(|removed| removed == id))
            });
        }
        if element["frameId"]
            .as_str()
            .is_some_and(|id| removed_ids.iter().any(|removed| removed == id))
        {
            element["frameId"] = Value::Null;
        }
        if element["type"].as_str() == Some("arrow") {
            for key in ["startBinding", "endBinding"] {
                if element[key]["elementId"]
                    .as_str()
                    .is_some_and(|target| removed_ids.iter().any(|removed| removed == target))
                {
                    element[key] = Value::Null;
                }
            }
        }
    }
}

pub fn box_center(element: &Value) -> Point {
    bounds(element).center()
}

pub fn target_box(element: &Value) -> Box2 {
    bounds(element)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rectangle(id: &str, x: f32, y: f32) -> Value {
        json!({"id":id,"type":"rectangle","x":x,"y":y,"width":100,"height":80,"angle":0})
    }

    fn arrow(id: &str, points: &[(f32, f32)]) -> Value {
        let first = points[0];
        let relative: Vec<Vec<f32>> = points
            .iter()
            .map(|point| vec![point.0 - first.0, point.1 - first.1])
            .collect();
        json!({"id":id,"type":"arrow","x":first.0,"y":first.1,"width":100,"height":80,"points":relative,"startBinding":null,"endBinding":null})
    }

    #[test]
    fn binding_records_target_focus_gap_fixed_point_and_reverse_link() {
        let mut elements = vec![
            rectangle("shape", 0.0, 0.0),
            arrow("arrow", &[(104.0, 40.0), (200.0, 40.0)]),
        ];
        assert!(bind_arrow_endpoints(&mut elements, "arrow", 8.0));
        let binding = &elements[1]["startBinding"];
        assert_eq!(binding["elementId"], "shape");
        assert!(binding["focus"].as_f64().unwrap().abs() < 0.1);
        assert!(binding["gap"].as_f64().unwrap() >= 1.0);
        assert!(binding["fixedPoint"].is_array());
        assert!(
            elements[0]["boundElements"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["id"] == "arrow" && item["type"] == "arrow")
        );
    }

    #[test]
    fn inside_binding_preserves_the_relative_anchor_and_stationary_bends() {
        let shape = json!({"id":"box","type":"rectangle","x":420,"y":260,"width":220,"height":120});
        let mut elements = vec![
            shape,
            arrow("a", &[(520., 332.), (520., 470.), (790., 620.)]),
        ];
        assert!(bind_arrow_endpoints(&mut elements, "a", 8.0));
        assert_eq!(elements[1]["startBinding"]["mode"], "inside");
        elements[0]["x"] = json!(500);
        elements[0]["y"] = json!(320);
        assert!(refresh_bound_arrows(&mut elements, &["box".into()]));
        let points = world_linear_points(&elements[1]);
        assert!(points[0].distance(Point::new(600., 392.)) < 0.001);
        assert_eq!(points[1], Point::new(520., 470.));
        assert_eq!(points[2], Point::new(790., 620.));
        elements[0]["width"] = json!(440);
        elements[0]["angle"] = json!(std::f32::consts::PI);
        assert!(refresh_bound_arrows(&mut elements, &["box".into()]));
        assert!(world_linear_points(&elements[1])[0].distance(Point::new(740., 368.)) < 0.001);
    }

    #[test]
    fn moving_a_bound_shape_refreshes_the_arrow_endpoint_on_its_edge() {
        let mut elements = vec![
            rectangle("shape", 0.0, 0.0),
            arrow("arrow", &[(104.0, 40.0), (200.0, 40.0)]),
        ];
        assert!(bind_arrow_endpoints(&mut elements, "arrow", 8.0));
        elements[0]["x"] = json!(50.0);
        assert!(refresh_bound_arrows(&mut elements, &["shape".into()]));
        let points = linear_points(&elements[1]);
        assert!((points[0].x - 154.0).abs() < 1.0, "{points:?}");
        assert!((points[0].y - 40.0).abs() < 1.0, "{points:?}");
        assert!((points[1].x - 200.0).abs() < 1.0);
    }

    #[test]
    fn diagonal_and_elliptical_targets_anchor_on_their_outlines() {
        let diamond =
            json!({"id":"d","type":"diamond","x":0,"y":0,"width":100,"height":100,"angle":0});
        let anchor = edge_anchor(&diamond, Point::new(200.0, 50.0), 4.0).unwrap();
        assert!(anchor.x > 100.0, "{anchor:?}");
        assert!((anchor.y - 50.0).abs() < 5.0);

        let ellipse =
            json!({"id":"e","type":"ellipse","x":0,"y":0,"width":100,"height":50,"angle":0});
        let anchor = edge_anchor(&ellipse, Point::new(200.0, 25.0), 4.0).unwrap();
        assert!(anchor.x > 100.0, "{anchor:?}");
        assert!((anchor.y - 25.0).abs() < 5.0);
    }

    #[test]
    fn editing_a_line_never_creates_arrow_links_or_mutates_unrelated_elements() {
        let mut line = arrow("line", &[(104.0, 40.0), (400.0, 40.0)]);
        line["type"] = json!("line");
        let other = json!({"id":"other","type":"text","custom":42});
        let mut elements = vec![rectangle("box", 0.0, 0.0), line, other.clone()];
        let original = elements.clone();
        assert!(!bind_arrow_endpoints(&mut elements, "line", 8.0));
        assert_eq!(elements, original);
        elements[1]["type"] = json!("arrow");
        assert!(bind_arrow_endpoints(&mut elements, "line", 8.0));
        assert_eq!(elements[2], other);
        drop_bindings_to(&mut elements, &["line".into()]);
        assert_eq!(elements[2], other);
    }

    #[test]
    fn deleting_targets_drops_only_their_bindings() {
        let mut elements = vec![json!({
            "type":"arrow",
            "startBinding":{"elementId":"gone"},
            "endBinding":{"elementId":"kept"}
        })];
        drop_bindings_to(&mut elements, &["gone".into()]);
        assert!(elements[0]["startBinding"].is_null());
        assert_eq!(elements[0]["endBinding"]["elementId"], "kept");
    }

    #[test]
    fn rebinding_removes_only_the_old_reverse_link() {
        let mut old = rectangle("old", 0.0, 0.0);
        old["boundElements"] = json!([{"id":"label","type":"text"}]);
        let mut elements = vec![
            old,
            rectangle("new", 200.0, 0.0),
            arrow("arrow", &[(104.0, 40.0), (400.0, 40.0)]),
        ];
        assert!(bind_arrow_endpoints(&mut elements, "arrow", 8.0));
        write_linear_points(
            &mut elements[2],
            vec![Point::new(196.0, 40.0), Point::new(400.0, 40.0)],
        );
        assert!(bind_arrow_endpoints(&mut elements, "arrow", 8.0));
        assert_eq!(elements[2]["startBinding"]["elementId"], "new");
        assert_eq!(
            elements[0]["boundElements"],
            json!([{"id":"label","type":"text"}])
        );
        assert_eq!(
            elements[1]["boundElements"],
            json!([{"id":"arrow","type":"arrow"}])
        );
        elements[2]["startBinding"]["extension"] = json!("keep");
        assert!(!bind_arrow_endpoints(&mut elements, "arrow", 8.0));
        assert_eq!(elements[2]["startBinding"]["extension"], "keep");
    }

    #[test]
    fn deleting_arrow_and_frame_cleans_surviving_references() {
        let mut elements = vec![
            json!({"id":"shape","boundElements":[{"id":"arrow","type":"arrow"},{"id":"label","type":"text"}],"frameId":"frame","extra":"keep"}),
            json!({"id":"other","type":"arrow","startBinding":{"elementId":"frame"},"endBinding":{"elementId":"shape"}}),
        ];
        drop_bindings_to(&mut elements, &["arrow".into(), "frame".into()]);
        assert_eq!(
            elements[0]["boundElements"],
            json!([{"id":"label","type":"text"}])
        );
        assert!(elements[0]["frameId"].is_null());
        assert_eq!(elements[0]["extra"], "keep");
        assert!(elements[1]["startBinding"].is_null());
        assert_eq!(elements[1]["endBinding"]["elementId"], "shape");
    }

    #[test]
    fn resizing_and_rotating_a_shape_refreshes_its_bound_endpoint() {
        let mut elements = vec![
            rectangle("shape", 0.0, 0.0),
            arrow("arrow", &[(104.0, 40.0), (300.0, 40.0)]),
        ];
        bind_arrow_endpoints(&mut elements, "arrow", 8.0);
        elements[0]["width"] = json!(200);
        assert!(refresh_bound_arrows(&mut elements, &["shape".into()]));
        assert!((linear_points(&elements[1])[0].x - 204.0).abs() < 1.0);
        elements[0]["angle"] = json!(std::f32::consts::FRAC_PI_2);
        assert!(refresh_bound_arrows(&mut elements, &["shape".into()]));
        assert!((linear_points(&elements[1])[0].x - 144.0).abs() < 1.0);
    }

    #[test]
    fn rotated_arrow_binding_and_refresh_use_visible_world_points() {
        let shape = rectangle("shape", 0.0, 50.0);
        let mut rotated = arrow("arrow", &[(0.0, 0.0), (100.0, 0.0)]);
        rotated["width"] = json!(100);
        rotated["height"] = json!(0);
        rotated["angle"] = json!(std::f32::consts::FRAC_PI_2);
        let mut elements = vec![shape, rotated];
        assert!(bind_arrow_endpoints(&mut elements, "arrow", 8.0));
        assert_eq!(elements[1]["endBinding"]["elementId"], "shape");
        let original_start = world_linear_points(&elements[1])[0];
        elements[0]["y"] = json!(70);
        assert!(refresh_bound_arrows(&mut elements, &["shape".into()]));
        let updated = world_linear_points(&elements[1]);
        assert!(updated[0].distance(original_start) < 0.01);
        assert!((updated[1].y - 69.0).abs() < 1.0, "{updated:?}");
    }
}
