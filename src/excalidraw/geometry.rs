#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn distance(self, other: Self) -> f32 {
        (other - self).length()
    }

    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    pub fn length_sq(self) -> f32 {
        self.x * self.x + self.y * self.y
    }

    pub fn midpoint(self, other: Self) -> Self {
        (self + other) * 0.5
    }
}

impl std::ops::Add for Point {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl std::ops::Sub for Point {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl std::ops::Mul<f32> for Point {
    type Output = Self;

    fn mul(self, rhs: f32) -> Self {
        Self::new(self.x * rhs, self.y * rhs)
    }
}

impl std::ops::Div<f32> for Point {
    type Output = Self;

    fn div(self, rhs: f32) -> Self {
        Self::new(self.x / rhs, self.y / rhs)
    }
}

impl std::ops::AddAssign for Point {
    fn add_assign(&mut self, rhs: Self) {
        self.x += rhs.x;
        self.y += rhs.y;
    }
}

pub fn catmull_rom_point(p0: Point, p1: Point, p2: Point, p3: Point, t: f32) -> Point {
    let t2 = t * t;
    let t3 = t2 * t;
    Point::new(
        0.5 * ((2.0 * p1.x)
            + (-p0.x + p2.x) * t
            + (2.0 * p0.x - 5.0 * p1.x + 4.0 * p2.x - p3.x) * t2
            + (-p0.x + 3.0 * p1.x - 3.0 * p2.x + p3.x) * t3),
        0.5 * ((2.0 * p1.y)
            + (-p0.y + p2.y) * t
            + (2.0 * p0.y - 5.0 * p1.y + 4.0 * p2.y - p3.y) * t2
            + (-p0.y + 3.0 * p1.y - 3.0 * p2.y + p3.y) * t3),
    )
}

pub fn catmull_rom(points: &[Point], subdivisions: usize) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let subdivisions = subdivisions.max(2);
    let mut curved = Vec::with_capacity(points.len() * subdivisions);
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
        for step in 1..=subdivisions {
            curved.push(catmull_rom_point(
                p0,
                p1,
                p2,
                p3,
                step as f32 / subdivisions as f32,
            ));
        }
    }
    curved
}

/// Flatten a cubic only as far as needed to keep its visible error below a
/// quarter pixel. Applying this in screen coordinates also covers high zoom.
fn flatten_cubic(curve: [Point; 4], out: &mut Vec<Point>, depth: u8) {
    let [a, b, c, d] = curve;
    let chord = d - a;
    let distance_sq = |p: Point| {
        let t = if chord.length_sq() > f32::EPSILON {
            (((p.x - a.x) * chord.x + (p.y - a.y) * chord.y) / chord.length_sq()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (p - (a + chord * t)).length_sq()
    };
    if depth >= 12 || distance_sq(b).max(distance_sq(c)) <= 0.25 * 0.25 {
        out.push(d);
        return;
    }
    let ab = a.midpoint(b);
    let bc = b.midpoint(c);
    let cd = c.midpoint(d);
    let abc = ab.midpoint(bc);
    let bcd = bc.midpoint(cd);
    let middle = abc.midpoint(bcd);
    flatten_cubic([a, ab, abc, middle], out, depth + 1);
    flatten_cubic([middle, bcd, cd, d], out, depth + 1);
}

fn flatten_catmull_rom(padded: &[Point]) -> Vec<Point> {
    let mut result = vec![padded[1]];
    for p in padded.windows(4) {
        flatten_cubic(
            [
                p[1],
                p[1] + (p[2] - p[0]) / 6.0,
                p[2] + (p[1] - p[3]) / 6.0,
                p[2],
            ],
            &mut result,
            0,
        );
    }
    result
}

pub fn smooth_curve(points: &[Point]) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut padded = Vec::with_capacity(points.len() + 2);
    padded.push(points[0]);
    padded.extend_from_slice(points);
    padded.push(points[points.len() - 1]);
    flatten_catmull_rom(&padded)
}

/// RoughJS's seeded curve construction: offset the control points, then draw
/// continuous cubic spans, rather than adding noise to tessellated vertices.
/// Algorithm adapted from rough-stuff/rough (MIT, Preet Shihn); see
/// docs/licenses/roughjs.txt. Each overlay uses the next seed, as upstream does.
pub fn rough_curve(
    points: &[Point],
    roughness: f32,
    seed: u32,
    scale: f32,
    overlay: bool,
) -> Vec<Point> {
    if points.len() < 2 {
        return points.to_vec();
    }
    let mut random = seed.wrapping_add(u32::from(overlay)).max(1);
    let offset = if overlay {
        1.5 * (1.0 + roughness * 0.22)
    } else {
        1.0 + roughness * 0.2
    } * roughness
        * scale;
    let mut jitter = |point: Point| {
        let mut next = || {
            random = random.wrapping_mul(48271);
            ((random & 0x7fff_ffff) as f64 / 2147483648.0 * 2.0 - 1.0) as f32 * offset
        };
        Point::new(point.x + next(), point.y + next())
    };
    let mut padded = Vec::with_capacity(points.len() + 2);
    padded.push(jitter(points[0]));
    padded.push(jitter(points[0]));
    for point in &points[1..] {
        padded.push(jitter(*point));
    }
    padded.push(jitter(points[points.len() - 1]));
    flatten_catmull_rom(&padded)
}

/// The editor and bound labels use half the travelled distance, which can
/// differ substantially from evaluating a cubic at parameter 0.5.
pub fn segment_metrics(points: &[Point], segment: usize, curved: bool) -> Option<(Point, f32)> {
    let a = *points.get(segment)?;
    let b = *points.get(segment + 1)?;
    if !curved || points.len() < 3 {
        return Some((a.midpoint(b), a.distance(b)));
    }
    let previous = points[segment.saturating_sub(1)];
    let next = points.get(segment + 2).copied().unwrap_or(b);
    let path = flatten_catmull_rom(&[previous, a, b, next]);
    path_metrics(&path)
}

pub fn path_metrics(path: &[Point]) -> Option<(Point, f32)> {
    let last = *path.last()?;
    let length: f32 = path.windows(2).map(|p| p[0].distance(p[1])).sum();
    let mut remaining = length * 0.5;
    for pair in path.windows(2) {
        let span = pair[0].distance(pair[1]);
        if span > 0.0 && remaining <= span {
            return Some((pair[0] + (pair[1] - pair[0]) * (remaining / span), length));
        }
        remaining -= span;
    }
    Some((last, length))
}

pub fn segment_midpoint(points: &[Point], segment: usize, curved: bool) -> Option<Point> {
    segment_metrics(points, segment, curved).map(|(mid, _)| mid)
}

pub fn insert_midpoint(
    points: &[Point],
    segment: usize,
    curved: bool,
) -> Option<(Vec<Point>, usize)> {
    let point = segment_midpoint(points, segment, curved)?;
    let mut next = points.to_vec();
    next.insert(segment + 1, point);
    Some((next, segment + 1))
}

pub fn remove_intermediate_point(points: &[Point], index: usize) -> Option<Vec<Point>> {
    if index == 0 || index + 1 >= points.len() || points.len() <= 2 {
        return None;
    }
    let mut next = points.to_vec();
    next.remove(index);
    Some(next)
}

fn push_distinct(out: &mut Vec<Point>, point: Point) {
    if out
        .last()
        .is_none_or(|last| last.distance(point) > f32::EPSILON)
    {
        out.push(point);
    }
}

fn append_orthogonal_leg(out: &mut Vec<Point>, end: Point, horizontal_first: bool) {
    let Some(start) = out.last().copied() else {
        out.push(end);
        return;
    };
    if (start.x - end.x).abs() <= f32::EPSILON || (start.y - end.y).abs() <= f32::EPSILON {
        push_distinct(out, end);
        return;
    }
    let corner = if horizontal_first {
        Point::new(end.x, start.y)
    } else {
        Point::new(start.x, end.y)
    };
    push_distinct(out, corner);
    push_distinct(out, end);
}

pub fn elbow_route(points: &[Point]) -> Vec<Point> {
    if points.len() < 2 {
        return points.to_vec();
    }
    if points.len() == 2 {
        let start = points[0];
        let end = points[1];
        if (start.x - end.x).abs() <= f32::EPSILON || (start.y - end.y).abs() <= f32::EPSILON {
            return vec![start, end];
        }
        let horizontal = (end.x - start.x).abs() >= (end.y - start.y).abs();
        if horizontal {
            let middle_x = (start.x + end.x) * 0.5;
            return vec![
                start,
                Point::new(middle_x, start.y),
                Point::new(middle_x, end.y),
                end,
            ];
        }
        let middle_y = (start.y + end.y) * 0.5;
        return vec![
            start,
            Point::new(start.x, middle_y),
            Point::new(end.x, middle_y),
            end,
        ];
    }
    let mut out = vec![points[0]];
    for index in 0..points.len() - 1 {
        let start = points[index];
        let end = points[index + 1];
        let delta = end - start;
        let horizontal_first = delta.x.abs() >= delta.y.abs();
        append_orthogonal_leg(&mut out, end, horizontal_first);
    }
    out
}

pub fn rounded_orthogonal(points: &[Point], radius: f32) -> Vec<Point> {
    if points.len() < 3 || radius <= f32::EPSILON {
        return points.to_vec();
    }
    let mut out = vec![points[0]];
    for index in 1..points.len() - 1 {
        let previous = points[index - 1];
        let corner = points[index];
        let next = points[index + 1];
        let incoming = corner - previous;
        let outgoing = next - corner;
        let incoming_len = incoming.length();
        let outgoing_len = outgoing.length();
        let perpendicular = incoming_len > f32::EPSILON
            && outgoing_len > f32::EPSILON
            && (incoming.x * outgoing.x + incoming.y * outgoing.y).abs() <= f32::EPSILON;
        if !perpendicular {
            push_distinct(&mut out, corner);
            continue;
        }
        let radius = radius.min(incoming_len * 0.5).min(outgoing_len * 0.5);
        if radius <= f32::EPSILON {
            push_distinct(&mut out, corner);
            continue;
        }
        let start = corner - incoming * (radius / incoming_len);
        let end = corner + outgoing * (radius / outgoing_len);
        push_distinct(&mut out, start);
        for step in 1..=8 {
            let t = step as f32 / 8.0;
            let inverse = 1.0 - t;
            push_distinct(
                &mut out,
                start * (inverse * inverse) + corner * (2.0 * inverse * t) + end * (t * t),
            );
        }
    }
    push_distinct(&mut out, points[points.len() - 1]);
    out
}

pub fn orthogonal(points: &[Point]) -> bool {
    points.windows(2).all(|pair| {
        (pair[0].x - pair[1].x).abs() <= f32::EPSILON
            || (pair[0].y - pair[1].y).abs() <= f32::EPSILON
    })
}

pub fn end_tangents(points: &[Point]) -> Option<(f32, f32)> {
    if points.len() < 2 {
        return None;
    }
    let start = points[1] - points[0];
    let end = points[points.len() - 1] - points[points.len() - 2];
    if start.length_sq() <= f32::EPSILON || end.length_sq() <= f32::EPSILON {
        return None;
    }
    Some((start.y.atan2(start.x), end.y.atan2(end.x)))
}

pub fn snap_to_grid(point: Point, spacing: f32) -> Point {
    if spacing <= f32::EPSILON {
        return point;
    }
    Point::new(
        (point.x / spacing).round() * spacing,
        (point.y / spacing).round() * spacing,
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Box2 {
    pub min: Point,
    pub max: Point,
}

impl Box2 {
    pub fn new(min: Point, max: Point) -> Self {
        Self {
            min: Point::new(min.x.min(max.x), min.y.min(max.y)),
            max: Point::new(min.x.max(max.x), min.y.max(max.y)),
        }
    }

    pub fn width(self) -> f32 {
        self.max.x - self.min.x
    }

    pub fn height(self) -> f32 {
        self.max.y - self.min.y
    }

    pub fn center(self) -> Point {
        self.min.midpoint(self.max)
    }

    pub fn union(self, other: Self) -> Self {
        Self {
            min: Point::new(self.min.x.min(other.min.x), self.min.y.min(other.min.y)),
            max: Point::new(self.max.x.max(other.max.x), self.max.y.max(other.max.y)),
        }
    }

    pub fn contains(self, point: Point) -> bool {
        (self.min.x..=self.max.x).contains(&point.x) && (self.min.y..=self.max.y).contains(&point.y)
    }

    pub fn expand(self, amount: f32) -> Self {
        Self {
            min: Point::new(self.min.x - amount, self.min.y - amount),
            max: Point::new(self.max.x + amount, self.max.y + amount),
        }
    }
}

pub fn snap_box_offset(moving: Box2, targets: &[Box2], threshold: f32) -> (Point, Vec<Point>) {
    let moving_x = [moving.min.x, moving.center().x, moving.max.x];
    let moving_y = [moving.min.y, moving.center().y, moving.max.y];
    let mut best_x: Option<(f32, f32)> = None;
    let mut best_y: Option<(f32, f32)> = None;
    let mut guides = Vec::new();
    for target in targets {
        for target_x in [target.min.x, target.center().x, target.max.x] {
            for value in moving_x {
                let delta = target_x - value;
                if delta.abs() <= threshold
                    && best_x.is_none_or(|(best, _)| delta.abs() < best.abs())
                {
                    best_x = Some((delta, target_x));
                }
            }
        }
        for target_y in [target.min.y, target.center().y, target.max.y] {
            for value in moving_y {
                let delta = target_y - value;
                if delta.abs() <= threshold
                    && best_y.is_none_or(|(best, _)| delta.abs() < best.abs())
                {
                    best_y = Some((delta, target_y));
                }
            }
        }
    }
    if let Some((_, x)) = best_x {
        guides.push(Point::new(x, moving.min.y - 24.0));
        guides.push(Point::new(x, moving.max.y + 24.0));
    }
    if let Some((_, y)) = best_y {
        guides.push(Point::new(moving.min.x - 24.0, y));
        guides.push(Point::new(moving.max.x + 24.0, y));
    }
    (
        Point::new(
            best_x.map_or(0.0, |(delta, _)| delta),
            best_y.map_or(0.0, |(delta, _)| delta),
        ),
        guides,
    )
}

pub fn clip_segment_to_polygon(a: Point, b: Point, polygon: &[Point]) -> Option<(Point, Point)> {
    if polygon.len() < 3 {
        return None;
    }
    let direction = b - a;
    let mut enter: f32 = 0.0;
    let mut exit: f32 = 1.0;
    let center = polygon
        .iter()
        .copied()
        .reduce(|sum, point| sum + point)
        .unwrap_or_default()
        / polygon.len() as f32;
    for index in 0..polygon.len() {
        let p = polygon[index];
        let q = polygon[(index + 1) % polygon.len()];
        let edge = q - p;
        let mut normal = Point::new(edge.y, -edge.x);
        if (center - p).x * normal.x + (center - p).y * normal.y < 0.0 {
            normal = normal * -1.0;
        }
        let numerator = (p - a).x * normal.x + (p - a).y * normal.y;
        let denominator = direction.x * normal.x + direction.y * normal.y;
        if denominator.abs() <= f32::EPSILON {
            if numerator < 0.0 {
                return None;
            }
            continue;
        }
        let t = numerator / denominator;
        if denominator > 0.0 {
            enter = enter.max(t);
        } else {
            exit = exit.min(t);
        }
        if enter > exit {
            return None;
        }
    }
    Some((a + direction * enter, a + direction * exit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catmull_rom_interpolates_endpoints_and_bends_between_controls() {
        let controls = [
            Point::new(0.0, 0.0),
            Point::new(50.0, 80.0),
            Point::new(100.0, 0.0),
        ];
        let curve = catmull_rom(&controls, 8);
        assert_eq!(curve.first(), controls.first());
        assert_eq!(curve.last(), controls.last());
        assert!(curve.len() > controls.len());
        assert!(curve.iter().any(|point| point.y > 40.0));
    }

    #[test]
    fn midpoint_insertion_uses_the_visible_curve_position() {
        let controls = [
            Point::new(0.0, 0.0),
            Point::new(50.0, 80.0),
            Point::new(100.0, 0.0),
        ];
        let straight = segment_midpoint(&controls, 0, false).unwrap();
        let curved = segment_midpoint(&controls, 0, true).unwrap();
        assert_eq!(straight, Point::new(25.0, 40.0));
        assert!(curved.y > straight.y);
        let (inserted, index) = insert_midpoint(&controls, 0, true).unwrap();
        assert_eq!(index, 1);
        assert_eq!(inserted.len(), 4);
        assert_eq!(inserted[1], curved);
    }

    #[test]
    fn curve_handles_bisect_distance_even_with_unequal_collinear_spans() {
        let points = [
            Point::default(),
            Point::new(100.0, 0.0),
            Point::new(300.0, 0.0),
        ];
        let (mid, length) = segment_metrics(&points, 0, true).unwrap();
        assert_eq!(length, 100.0);
        assert_eq!(mid, Point::new(50.0, 0.0));
        assert_eq!(insert_midpoint(&points, 0, true).unwrap().0[1], mid);
        assert_eq!(segment_metrics(&[mid; 3], 1, true), Some((mid, 0.0)));
    }

    #[test]
    fn intermediate_point_removal_protects_endpoints_and_two_point_lines() {
        let points = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(20.0, 0.0),
        ];
        assert!(remove_intermediate_point(&points, 0).is_none());
        assert!(remove_intermediate_point(&points, 2).is_none());
        assert_eq!(remove_intermediate_point(&points, 1).unwrap().len(), 2);
        assert!(remove_intermediate_point(&points[..2], 1).is_none());
    }

    #[test]
    fn elbow_routes_are_orthogonal_for_two_and_many_points() {
        let two = elbow_route(&[Point::new(0.0, 0.0), Point::new(100.0, 80.0)]);
        assert!(orthogonal(&two));
        assert_eq!(two.first(), Some(&Point::new(0.0, 0.0)));
        assert_eq!(two.last(), Some(&Point::new(100.0, 80.0)));
        assert!(two.len() >= 3);
        let many = elbow_route(&[
            Point::new(0.0, 0.0),
            Point::new(80.0, 30.0),
            Point::new(20.0, 90.0),
        ]);
        assert!(orthogonal(&many));
        assert_eq!(many.first(), Some(&Point::new(0.0, 0.0)));
        assert_eq!(many.last(), Some(&Point::new(20.0, 90.0)));
    }

    #[test]
    fn rounded_orthogonal_routes_replace_only_the_corners() {
        let route = [
            Point::new(0.0, 0.0),
            Point::new(50.0, 0.0),
            Point::new(50.0, 80.0),
            Point::new(120.0, 80.0),
        ];
        let rounded = rounded_orthogonal(&route, 16.0);
        assert_eq!(rounded.first(), route.first());
        assert_eq!(rounded.last(), route.last());
        assert!(rounded.len() > route.len());
        assert!(rounded.contains(&Point::new(34.0, 0.0)));
        assert!(rounded.contains(&Point::new(50.0, 16.0)));
        assert!(rounded.contains(&Point::new(50.0, 64.0)));
        assert!(rounded.contains(&Point::new(66.0, 80.0)));
        assert!(!rounded.contains(&Point::new(50.0, 0.0)));
        assert!(!rounded.contains(&Point::new(50.0, 80.0)));

        let straight = [Point::new(0.0, 0.0), Point::new(100.0, 0.0)];
        assert_eq!(rounded_orthogonal(&straight, 16.0), straight.to_vec());
    }

    #[test]
    fn curve_end_tangents_follow_the_curve_direction() {
        let controls = [
            Point::new(0.0, 0.0),
            Point::new(50.0, 80.0),
            Point::new(100.0, 0.0),
        ];
        let curve = catmull_rom(&controls, 16);
        let (start, end) = end_tangents(&curve).unwrap();
        assert!(start > 0.5);
        assert!(end < -0.5);
    }

    #[test]
    fn grid_and_object_snapping_are_deterministic() {
        assert_eq!(
            snap_to_grid(Point::new(31.0, 29.0), 20.0),
            Point::new(40.0, 20.0)
        );
        let moving = Box2::new(Point::new(10.0, 10.0), Point::new(30.0, 30.0));
        let target = Box2::new(Point::new(32.0, 0.0), Point::new(60.0, 40.0));
        let (offset, guides) = snap_box_offset(moving, &[target], 4.0);
        assert_eq!(offset.x, 2.0);
        assert!(!guides.is_empty());
    }

    #[test]
    fn diagonal_hatch_segments_clip_against_convex_polygons() {
        let diamond = [
            Point::new(0.0, -10.0),
            Point::new(10.0, 0.0),
            Point::new(0.0, 10.0),
            Point::new(-10.0, 0.0),
        ];
        let clipped =
            clip_segment_to_polygon(Point::new(-20.0, 0.0), Point::new(20.0, 0.0), &diamond)
                .unwrap();
        assert_eq!(clipped.0, Point::new(-10.0, 0.0));
        assert_eq!(clipped.1, Point::new(10.0, 0.0));
        assert!(
            clip_segment_to_polygon(Point::new(-20.0, 20.0), Point::new(-10.0, 20.0), &diamond)
                .is_none()
        );
    }
}
