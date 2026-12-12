//! Native adaptation of perfect-freehand's stroke outline algorithm.
//! Source: steveruizok/perfect-freehand, 176e00f2399f4969e1b0965c5921d96a3e50ce9f.
//! Copyright (c) 2021 Stephen Ruiz Ltd; MIT, see vendor/LICENSE-perfect-freehand.
//! Uses Excalidraw's size, thinning, smoothing and streamline settings.
use super::geometry::Point;
use serde_json::Value;
use std::fmt::Write;

#[derive(Clone, Copy)]
struct Sample {
    point: Point,
    vector: Point,
    pressure: f32,
    distance: f32,
    length: f32,
}

fn unit(p: Point) -> Point {
    p / p.length().max(f32::EPSILON)
}
fn perpendicular(p: Point) -> Point {
    Point::new(p.y, -p.x)
}
fn lerp(a: Point, b: Point, t: f32) -> Point {
    a + (b - a) * t
}
fn dot(a: Point, b: Point) -> f32 {
    a.x * b.x + a.y * b.y
}
fn rotate(p: Point, center: Point, angle: f32) -> Point {
    let d = p - center;
    let (s, c) = angle.sin_cos();
    center + Point::new(d.x * c - d.y * s, d.x * s + d.y * c)
}
fn pressure(previous: f32, distance: f32, size: f32) -> f32 {
    let speed = (distance / size).min(1.0);
    (previous + (1.0 - speed - previous) * speed * 0.275).min(1.0)
}
fn radius(size: f32, pressure: f32) -> f32 {
    (size * (std::f32::consts::FRAC_PI_2 * (0.5 - 0.6 * (0.5 - pressure))).sin()).max(0.01)
}

/// Stroke outline in local element coordinates; imported tablet pressures survive.
pub fn outline(element: &Value) -> Vec<Point> {
    if element["strokeOptions"]["variability"].as_str() == Some("constant") {
        return constant::outline(element);
    }
    let size = element["strokeWidth"].as_f64().unwrap_or(1.0).max(0.01) as f32 * 4.25;
    let simulate = element["simulatePressure"].as_bool().unwrap_or(true);
    let streamline = element["strokeOptions"]["streamline"]
        .as_f64()
        .unwrap_or(0.5)
        .clamp(0.0, 1.0) as f32;
    let interpolation = 0.15 + (1.0 - streamline) * 0.85;
    let mut input: Vec<(Point, f32)> = element["points"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, p)| {
            let point = Point::new(p[0].as_f64()? as f32, p[1].as_f64()? as f32);
            (point.x.is_finite() && point.y.is_finite()).then(|| {
                let force =
                    element["pressures"][i]
                        .as_f64()
                        .unwrap_or(if i == 0 { 0.25 } else { 0.5 });
                (point, (force as f32).clamp(0.0, 1.0))
            })
        })
        .collect();
    if input.is_empty() {
        return Vec::new();
    }
    if input.len() == 2 {
        let last = input[1].0;
        input.truncate(1);
        for i in 1..=4 {
            input.push((lerp(input[0].0, last, i as f32 / 4.0), 0.5));
        }
    }
    if input.len() == 1 {
        input.push((input[0].0 + Point::new(1.0, 1.0), input[0].1));
    }
    let mut samples = vec![Sample {
        point: input[0].0,
        vector: Point::new(1.0, 1.0),
        pressure: input[0].1,
        distance: 0.0,
        length: 0.0,
    }];
    let mut length = 0.0;
    let mut minimum_reached = false;
    for (i, &(p, force)) in input.iter().enumerate().skip(1) {
        let previous = *samples.last().unwrap();
        let point = if i == input.len() - 1 {
            p
        } else {
            lerp(previous.point, p, interpolation)
        };
        let distance = point.distance(previous.point);
        if distance <= f32::EPSILON {
            continue;
        }
        length += distance;
        if i < input.len() - 1 && !minimum_reached {
            if length < size {
                continue;
            }
            minimum_reached = true;
        }
        samples.push(Sample {
            point,
            pressure: force,
            vector: unit(previous.point - point),
            distance,
            length,
        });
    }
    samples[0].vector = samples.get(1).map_or(Point::default(), |p| p.vector);
    let mut previous_pressure = samples[0].pressure;
    for sample in samples.iter().take(10) {
        let p = if simulate {
            pressure(previous_pressure, sample.distance, size)
        } else {
            sample.pressure
        };
        previous_pressure = (previous_pressure + p) / 2.0;
    }
    let mut previous_vector = samples[0].vector;
    let mut previous_left = samples[0].point;
    let mut previous_right = previous_left;
    let mut previous_corner = false;
    let mut left = Vec::new();
    let mut right = Vec::new();
    let mut first_radius = None;
    let mut current_radius = radius(size, samples.last().unwrap().pressure);
    let pi = std::f32::consts::PI + 0.0001;
    for (i, sample) in samples.iter().enumerate() {
        let last = i == samples.len() - 1;
        if !last && length - sample.length < 3.0 {
            continue;
        }
        let force = if simulate {
            pressure(previous_pressure, sample.distance, size)
        } else {
            sample.pressure
        };
        current_radius = radius(size, force);
        first_radius.get_or_insert(current_radius);
        let next_vector = samples.get(i + 1).unwrap_or(sample).vector;
        let next_dot = if last {
            1.0
        } else {
            dot(sample.vector, next_vector)
        };
        if (dot(sample.vector, previous_vector) < 0.0 && !previous_corner) || next_dot < 0.0 {
            let offset = perpendicular(previous_vector) * current_radius;
            for step in 0..=13 {
                let angle = pi * step as f32 / 13.0;
                previous_left = rotate(sample.point - offset, sample.point, angle);
                previous_right = rotate(sample.point + offset, sample.point, -angle);
                left.push(previous_left);
                right.push(previous_right);
            }
            if next_dot < 0.0 {
                previous_corner = true;
            }
            continue;
        }
        previous_corner = false;
        if last {
            let offset = perpendicular(sample.vector) * current_radius;
            left.push(sample.point - offset);
            right.push(sample.point + offset);
            continue;
        }
        let offset = perpendicular(lerp(next_vector, sample.vector, next_dot)) * current_radius;
        let l = sample.point - offset;
        let r = sample.point + offset;
        if i <= 1 || (l - previous_left).length_sq() > (size * 0.5).powi(2) {
            left.push(l);
            previous_left = l;
        }
        if i <= 1 || (r - previous_right).length_sq() > (size * 0.5).powi(2) {
            right.push(r);
            previous_right = r;
        }
        previous_pressure = force;
        previous_vector = sample.vector;
    }
    let first = samples[0].point;
    if samples.len() == 1 {
        let start = first
            - unit(perpendicular(Point::new(-1.0, -1.0))) * first_radius.unwrap_or(current_radius);
        return (1..=13)
            .map(|i| rotate(start, first, pi * 2.0 * i as f32 / 13.0))
            .collect();
    }
    let last = samples.last().unwrap();
    let end_start = last.point + perpendicular(last.vector * -1.0) * current_radius;
    let start_right = right.first().copied().unwrap_or(first);
    left.extend((1..29).map(|i| rotate(end_start, last.point, pi * 3.0 * i as f32 / 29.0)));
    left.extend(right.into_iter().rev());
    left.extend((1..=13).map(|i| rotate(start_right, first, pi * i as f32 / 13.0)));
    left
}

#[path = "freehand_constant.rs"]
mod constant;

/// The same closed quadratic outline used by the native renderer and SVG export.
pub fn svg_path(points: &[Point]) -> String {
    let Some(first) = points.first() else {
        return String::new();
    };
    let mut path = format!("M {:.3} {:.3} Q", first.x, first.y);
    for (i, point) in points.iter().enumerate() {
        let mid = point.midpoint(points[(i + 1) % points.len()]);
        let _ = write!(
            path,
            " {:.3} {:.3} {:.3} {:.3}",
            point.x, point.y, mid.x, mid.y
        );
    }
    let _ = write!(path, " L {:.3} {:.3} Z", first.x, first.y);
    path
}
