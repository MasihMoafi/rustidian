//! Excalidraw's constant-width laser-pointer outline, with pressure pinned to one.
//! Adapted from packages/laser-pointer/src/state.ts at
//! 4372494df0805507ec302026cdc69ae76b9304dc; MIT, vendor/LICENSE-excalidraw.
use super::{Point, lerp, rotate, unit};
use serde_json::Value;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

fn angle(center: Point, from: Point, to: Point) -> f32 {
    let a = to - center;
    let b = from - center;
    let radians = a.y.atan2(a.x) - b.y.atan2(b.x);
    radians.sin().atan2(radians.cos())
}

fn arc(center: Point, vector: Point, start: f32, end: f32, steps: usize) -> Vec<Point> {
    (0..=steps)
        .map(|i| {
            center
                + rotate(
                    vector,
                    Point::default(),
                    lerp_scalar(start, end, i as f32 / steps as f32),
                )
        })
        .collect()
}

fn lerp_scalar(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub(super) fn outline(element: &Value) -> Vec<Point> {
    let size = element["strokeWidth"].as_f64().unwrap_or(1.0).max(0.01) as f32 * 1.4;
    let streamline = element["strokeOptions"]["streamline"]
        .as_f64()
        .unwrap_or(0.5)
        .clamp(0.0, 1.0) as f32;
    let mut points: Vec<Point> = Vec::new();
    let mut previous_input = None;
    for value in element["points"].as_array().into_iter().flatten() {
        let (Some(x), Some(y)) = (value[0].as_f64(), value[1].as_f64()) else {
            continue;
        };
        let point = Point::new(x as f32, y as f32);
        if !point.x.is_finite() || !point.y.is_finite() || previous_input == Some(point) {
            continue;
        }
        previous_input = Some(point);
        points.push(
            points
                .last()
                .map_or(point, |previous| lerp(*previous, point, 1.0 - streamline)),
        );
    }
    match points.as_slice() {
        [] => return Vec::new(),
        [point] => {
            if size < 0.5 {
                return Vec::new();
            }
            let mut circle = arc(*point, Point::new(size, 0.0), 0.0, TAU, 32);
            circle.push(*point + Point::new(size, 0.0));
            return circle;
        }
        [first, second] => {
            if size < 0.5 {
                return Vec::new();
            }
            let start = angle(*first, *first + Point::new(0.0, -100.0), *second);
            let mut outline = arc(*first, Point::new(size, 0.0), start, start + PI, 16);
            outline.extend(arc(
                *second,
                Point::new(size, 0.0),
                start + PI,
                start + TAU,
                16,
            ));
            outline.push(outline[0]);
            return outline;
        }
        _ => {}
    }
    let mut forward = Vec::new();
    let mut backward = Vec::new();
    let mut speed = 0.0;
    for trio in points.windows(3) {
        let (previous, current, next) = (trio[0], trio[1], trio[2]);
        speed += (current.distance(previous) - speed) * 0.2;
        let incoming = unit(previous - current);
        let outgoing = unit(next - current);
        let incoming_left = rotate(incoming, Point::default(), FRAC_PI_2);
        let incoming_right = incoming_left * -1.0;
        let outgoing_left = rotate(outgoing, Point::default(), FRAC_PI_2);
        let outgoing_right = outgoing_left * -1.0;
        let front = incoming_left + outgoing_right;
        let back = incoming_right + outgoing_left;
        let front_point = current
            + if front.length_sq() == 0.0 {
                incoming
            } else {
                unit(front)
            } * size;
        let back_point = current
            + if back.length_sq() == 0.0 {
                outgoing
            } else {
                unit(back)
            } * size;
        let corner_angle = angle(current, previous, next);
        let threshold = 75.0_f32.to_radians() * if speed > 35.0 { 0.5 } else { 1.0 };
        if corner_angle.abs() < threshold {
            let turn = (PI - corner_angle)
                .sin()
                .atan2((PI - corner_angle).cos())
                .abs();
            if turn <= f32::EPSILON {
                continue;
            }
            if corner_angle < 0.0 {
                backward.extend([current + incoming_right * size, back_point]);
                forward.extend(arc(current, incoming_left * size, 0.0, turn, 4));
                backward.extend(arc(current, incoming_left * size, turn, 0.0, 4));
                backward.extend([back_point, current + outgoing_left * size]);
            } else {
                forward.extend([current + incoming_left * size, front_point]);
                backward.extend(arc(current, incoming_left * -size, 0.0, -turn, 4));
                forward.extend(arc(current, incoming_left * -size, -turn, 0.0, 4));
                forward.extend([front_point, current + outgoing_right * size]);
            }
        } else {
            forward.push(front_point);
            backward.push(back_point);
        }
    }
    let first = points[0];
    let last = *points.last().unwrap();
    let first_direction = unit(points[1] - first);
    let last_direction = unit(points[points.len() - 2] - last);
    let first_perpendicular = rotate(first_direction, Point::default(), -FRAC_PI_2);
    let last_perpendicular = rotate(last_direction, Point::default(), FRAC_PI_2);
    let mut start = if size > 0.1 {
        let mut cap = arc(first, first_perpendicular * size, 0.0, -PI, 16);
        cap.reverse();
        cap.insert(0, first - first_perpendicular * size);
        cap
    } else {
        vec![first]
    };
    let closing = start[0];
    start.extend(forward);
    start.extend(
        arc(last, last_perpendicular * -size, 0.0, -3.0 * PI, 48)
            .into_iter()
            .rev(),
    );
    start.extend(backward.into_iter().rev());
    start.push(closing);
    start
}
