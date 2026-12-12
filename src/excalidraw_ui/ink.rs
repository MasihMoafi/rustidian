//! Closed strokes and tablet samples share the canvas coordinate system.
use super::*;

pub(super) fn contains(points: &[Pos2], point: Pos2) -> bool {
    let Some(mut a) = points.last().copied() else {
        return false;
    };
    let mut inside = false;
    for &b in points {
        if (a.y > point.y) != (b.y > point.y)
            && point.x < (b.x - a.x) * (point.y - a.y) / (b.y - a.y) + a.x
        {
            inside = !inside;
        }
        a = b;
    }
    inside
}

pub(super) fn background(
    painter: &egui::Painter,
    e: &Value,
    points: &[Pos2],
    fill: Option<Color32>,
) {
    let Some(color) = fill else {
        return;
    };
    if !xelements::closed_path(e) {
        return;
    }
    match e["fillStyle"].as_str() {
        Some("hachure" | "cross-hatch") => {
            paint_hatch_fill(painter, points, color, e["fillStyle"] == "cross-hatch")
        }
        _ => paint_freehand(
            painter,
            points,
            color,
            &format!("{}-background", e["id"].as_str().unwrap_or("draft")),
        ),
    }
}

// A pressure event accompanies a pointer event. Match positions rather than
// assuming which one the platform puts first. Leave mouse-only strokes simulated.
pub(super) fn append(drag: &mut Drag, samples: &[Pos2], forces: &[(Pos2, f32)]) {
    for &point in samples {
        let pressure = forces
            .iter()
            .rev()
            .find(|(pos, _)| pos.distance(point) < 0.01)
            .map(|(_, force)| *force);
        if let Some(value) = pressure
            && drag.pressures.is_empty()
        {
            drag.pressures.resize(drag.points.len(), value);
        }
        if drag
            .points
            .last()
            .is_some_and(|last| last.distance(point) <= 0.01)
        {
            if let (Some(last), Some(value)) = (drag.pressures.last_mut(), pressure) {
                *last = value;
            }
            continue;
        }
        drag.points.push(point);
        if let Some(value) = pressure.or_else(|| drag.pressures.last().copied()) {
            drag.pressures.push(value);
        }
    }
}

pub(super) fn lasso(elements: &[Value], points: &[Pos2]) -> Vec<String> {
    if points.len() < 3 {
        return vec![];
    }
    let area = Rect::from_points(points);
    elements
        .iter()
        .filter(|e| bulk_selectable(e))
        .filter_map(|e| {
            let b = frame_clip(elements, e).map_or(bounds(e), |clip| bounds(e).intersect(clip));
            if !area.contains_rect(b) || b.width() < 0. || b.height() < 0. {
                return None;
            }
            let inside = if xelements::linear(e) {
                linear_absolute_points(e)
                    .iter()
                    .all(|p| contains(points, transformed_point(e, *p)))
            } else {
                [
                    b.left_top(),
                    b.left_bottom(),
                    b.right_bottom(),
                    b.right_top(),
                ]
                .iter()
                .all(|p| contains(points, *p))
            };
            if inside {
                e["id"].as_str().map(str::to_owned)
            } else {
                None
            }
        })
        .collect()
}

// The bucket creates a separate filled polygon below the stroked shape.
// Keeping the original intact allows the fill to be moved or erased alone.
fn contour(e: &Value) -> Vec<Pos2> {
    let rect = unrotated_bounds(e);
    let center = rect.center();
    let mut path = match e["type"].as_str() {
        Some("rectangle" | "stickynote") => {
            let r = if e["roundness"].is_null() {
                0.
            } else {
                (rect.width().min(rect.height()) * 0.25).min(32.)
            };
            let mut corners = Vec::new();
            for (p, from, to) in [
                (rect.right_top(), -Vec2::X, Vec2::Y),
                (rect.right_bottom(), -Vec2::Y, -Vec2::X),
                (rect.left_bottom(), Vec2::X, -Vec2::Y),
                (rect.left_top(), Vec2::Y, Vec2::X),
            ] {
                if r == 0. {
                    corners.push(p);
                    continue;
                }
                for i in 0..=4 {
                    let t = i as f32 / 4.;
                    corners.push(p + r * (from * (1. - t).powi(2) + to * t * t));
                }
            }
            corners.rotate_right(1);
            corners
        }
        Some("ellipse") => (0..64)
            .map(|i| {
                let (s, c) = (i as f32 * std::f32::consts::TAU / 64.).sin_cos();
                center + rect.size() * egui::vec2(c, s) * 0.5
            })
            .collect(),
        Some("diamond") => vec![
            rect.center_top(),
            rect.right_center(),
            rect.center_bottom(),
            rect.left_center(),
        ],
        _ if xelements::closed_path(e) => linear_render_points(&linear_absolute_points(e), e),
        _ => vec![],
    };
    if !path.is_empty() && path.first() != path.last() {
        path.push(path[0]);
    }
    for p in &mut path {
        *p = transformed_point(e, *p);
    }
    path
}

pub(super) fn bucket(
    elements: &mut Vec<Value>,
    drawing: &Drawing,
    state: &mut ExcalidrawViewState,
    p: Pos2,
    color: Color32,
) -> bool {
    let Some((index, path)) = elements
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, e)| {
            visible(e)
                && e["locked"] != true
                && bounds(e).contains(p)
                && frame_clip(elements, e).is_none_or(|clip| clip.contains(p))
        })
        .find_map(|(i, e)| {
            let path = contour(e);
            contains(&path, p).then_some((i, path))
        })
    else {
        return false;
    };
    let before = snapshot(elements, drawing);
    let mut fill = new_element("line", path[0], Color32::TRANSPARENT, 1.);
    fill["strokeColor"] = json!("transparent");
    fill["polygon"] = json!(true);
    fill["roughness"] = json!(0);
    fill["roundness"] = Value::Null;
    fill["backgroundColor"] = json!(color_hex(color));
    fill["fillStyle"] = json!(["hachure", "cross-hatch", "solid"][state.fill_style.min(2)]);
    fill["opacity"] = json!(state.opacity);
    fill["frameId"] = elements[index]["frameId"].clone();
    write_linear_points(&mut fill, path);
    if index > 0
        && elements[index - 1]["polygon"] == true
        && elements[index - 1]["points"] == fill["points"]
        && point(&elements[index - 1]) == point(&fill)
    {
        for key in ["backgroundColor", "fillStyle", "opacity"] {
            elements[index - 1][key] = fill[key].take();
        }
    } else {
        elements.insert(index, fill);
    }
    if before.elements == *elements {
        return false;
    }
    remember(state, before);
    true
}

// Compare the stroke to a box, diamond and ellipse in normalized coordinates.
// For open paths, a reversal near the tip distinguishes an arrow from a line.
pub(super) fn recognize(
    points: &[Pos2],
    style: &StyleControls,
    stroke: Color32,
    fill: Option<Color32>,
) -> Option<Value> {
    let (&start, &end) = (points.first()?, points.last()?);
    let b = Rect::from_points(points);
    let diagonal = b.size().length();
    if diagonal < 4. {
        return None;
    }
    let mut line_end = end;
    let closed = points.len() >= 5
        && start.distance(end) < diagonal * 0.28
        && b.width().min(b.height()) > diagonal * 0.08;
    let kind = if closed {
        let mut errors = [0.; 3];
        for &p in points {
            let v = ((p - b.center()) / b.size() * 2.).abs();
            let ds = [v.x.max(v.y) - 1., v.x + v.y - 1., v.length() - 1.];
            for (sum, d) in errors.iter_mut().zip(ds) {
                *sum += d * d;
            }
        }
        let (index, score) = errors
            .iter()
            .enumerate()
            .min_by(|a, b| a.1.total_cmp(b.1))?;
        if *score / points.len() as f32 > 0.08 {
            return None;
        }
        ["rectangle", "diamond", "ellipse"][index]
    } else {
        let (i, &tip) = points
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.distance(start).total_cmp(&b.1.distance(start)))?;
        let dir = (tip - start).normalized();
        let width = points[..i]
            .iter()
            .map(|p| (*p - start).dot(dir.rot90()).abs())
            .fold(0., f32::max);
        if width > diagonal * 0.15 {
            return None;
        }
        if i + 1 < points.len()
            && tip.distance(end) > diagonal * 0.06
            && tip.distance(end) < diagonal * 0.5
        {
            line_end = tip;
            "arrow"
        } else {
            "line"
        }
    };
    let mut shape = new_element(kind, b.min, stroke, style.width);
    apply_style_controls(&mut shape, style, stroke, fill);
    if closed {
        shape["width"] = json!(b.width());
        shape["height"] = json!(b.height());
    } else {
        write_linear_points(&mut shape, vec![start, line_end]);
    }
    Some(shape)
}
