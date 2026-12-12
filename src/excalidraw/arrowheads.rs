//! Arrowhead sizing adapted from Excalidraw's MIT-licensed element/bounds.ts
//! at 4372494df0805507ec302026cdc69ae76b9304dc.
use super::{elements::linear_points, geometry::Point};
use serde_json::Value;

pub fn base_size(kind: &str) -> f32 {
    match kind {
        "arrow" => 25.0,
        "diamond" | "diamond_outline" => 12.0,
        _ => 15.0,
    }
}

pub fn angle(kind: &str, size: f32) -> f32 {
    match kind {
        "bar" => 90.0_f32.to_radians(),
        "arrow" => (20.0 + 10.0 * ((25.0 - size) / 15.0).clamp(0.0, 1.0)).to_radians(),
        _ => 25.0_f32.to_radians(),
    }
}

fn dot(a: Point, b: Point) -> f32 {
    a.x * b.x + a.y * b.y
}

pub fn size(element: &Value, kind: &str, end: bool) -> f32 {
    let mut points = linear_points(element);
    if !end {
        points.reverse();
    }
    let n = points.len();
    let base = base_size(kind);
    if n < 2 {
        return base;
    }
    let last = points[n - 1] - points[n - 2];
    let length = last.length_sq().sqrt();
    let multiplier = if matches!(kind, "diamond" | "diamond_outline") {
        0.25
    } else {
        0.5
    };
    let minimum = base.min(length * multiplier);
    if minimum >= base || n < 3 {
        return minimum;
    }
    let previous = points[n - 2] - points[n - 3];
    let previous_length = previous.length_sq().sqrt();
    if length == 0.0 || previous_length == 0.0 {
        return minimum;
    }
    let rounding = if element["elbowed"] == true {
        16.0_f32.min(length / 2.0).min(previous_length / 2.0) / 2.0
    } else {
        0.0
    };
    let length = length - rounding;
    let previous_length = previous_length - rounding;
    let turn = (dot(last, previous) / (length * previous_length))
        .clamp(-1.0, 1.0)
        .acos();
    let maximum = (length + previous_length) / 2.0;
    let curved = !element["roundness"].is_null() && element["elbowed"] != true;
    let clearance = element["strokeWidth"].as_f64().unwrap_or(1.0) as f32;
    let sides_clear = |side_angle: f32, clearance: f32| {
        if turn <= side_angle {
            f32::INFINITY
        } else {
            (length * turn.sin() - clearance) / (turn - side_angle).sin()
        }
    };
    let extra = match kind {
        "circle" | "circle_outline" | "dot" => maximum,
        _ if curved => 0.0,
        "bar" => maximum.min(length / (turn / 2.0).tan()),
        "diamond" | "diamond_outline" => length / 2.0,
        "triangle" | "triangle_outline" => maximum.min(sides_clear(angle(kind, base), 0.0)),
        "arrow" => (base / 2.0)
            .min(maximum)
            .min(sides_clear(angle(kind, base / 2.0), clearance))
            .min(sides_clear(angle(kind, 0.0), clearance)),
        _ => 0.0,
    };
    base.min(minimum.max(extra)).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn short_turns_keep_heads_clear_of_the_previous_segment() {
        let arrow = json!({"type":"arrow","x":0,"y":0,"points":[[0,0],[51,0],[51,-44],[559,-44],[559,-36]],"roundness":null,"strokeWidth":1.5});
        let actual = size(&arrow, "arrow", true);
        assert!(actual > 4.0 && actual < 8.0, "{actual}");
        let mut reverse = arrow.clone();
        reverse["points"].as_array_mut().unwrap().reverse();
        assert_eq!(size(&reverse, "arrow", false), actual);
        let mut curved = arrow.clone();
        curved["roundness"] = json!({"type":2});
        assert_eq!(size(&curved, "arrow", true), 4.0);
        assert_eq!(size(&arrow, "diamond", true), 4.0);
    }
}
