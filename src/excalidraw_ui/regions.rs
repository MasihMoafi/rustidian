//! Split visible strokes at crossings and walk the boundary of the clicked face.
//! The arrangement is temporary. Only the resulting ordinary line is serialized.
use super::*;
use std::collections::{HashMap, HashSet};

fn cross(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

fn cut(a: Pos2, b: Pos2, c: Pos2, d: Pos2) -> Option<(f32, f32)> {
    let v = b - a;
    let w = d - c;
    let denom = cross(v, w);
    if denom.abs() < 1e-6 {
        return None;
    }
    let t = cross(c - a, w) / denom;
    let u = cross(c - a, v) / denom;
    let inside = -1e-6..=1.000001;
    (inside.contains(&t) && inside.contains(&u)).then_some((t.clamp(0., 1.), u.clamp(0., 1.)))
}

// A concave lasso can exclude part of an edge even with both ends inside.
pub(super) fn encloses(lasso: &[Pos2], outline: &[Pos2]) -> bool {
    if outline.is_empty() || !outline.iter().all(|p| ink::contains(lasso, *p)) {
        return false;
    }
    let mut previous = lasso[lasso.len() - 1];
    for &p in lasso {
        if outline
            .windows(2)
            .any(|s| cut(s[0], s[1], previous, p).is_some_and(|(t, u)| t > 0. && t < 1. && u < 1.))
        {
            return false;
        }
        previous = p;
    }
    true
}

struct Segment {
    a: Pos2,
    b: Pos2,
    owner: usize,
    cuts: Vec<(f32, Pos2)>,
}
#[derive(Default)]
struct Network {
    nodes: HashMap<(i64, i64), usize>,
    positions: Vec<Pos2>,
    neighbors: Vec<Vec<usize>>,
    owners: HashMap<(usize, usize), usize>,
}
impl Network {
    fn vertex(&mut self, p: Pos2) -> usize {
        let key = ((p.x * 1024.).round() as i64, (p.y * 1024.).round() as i64);
        *self.nodes.entry(key).or_insert_with(|| {
            self.neighbors.push(Vec::new());
            self.positions.push(p);
            self.positions.len() - 1
        })
    }

    fn add(&mut self, s: &mut Segment) {
        s.cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut a = self.vertex(s.a);
        for &(_, p) in &s.cuts {
            let b = self.vertex(p);
            if a != b && !self.owners.contains_key(&(a, b)) {
                self.neighbors[a].push(b);
                self.neighbors[b].push(a);
                self.owners.insert((a, b), s.owner);
                self.owners.insert((b, a), s.owner);
            }
            a = b;
        }
    }

    fn face(mut self, click: Pos2) -> Option<(usize, Vec<Pos2>)> {
        for (i, next) in self.neighbors.iter_mut().enumerate() {
            let angle = |j: usize| (self.positions[j] - self.positions[i]).angle();
            next.sort_by(|a, b| angle(*a).total_cmp(&angle(*b)));
        }
        let mut visited = HashSet::new();
        let mut best = None;
        let mut smallest = f32::INFINITY;
        for (start, edges) in self.neighbors.iter().enumerate() {
            for &next in edges {
                let (mut a, mut b) = (start, next);
                if visited.contains(&(a, b)) {
                    continue;
                }
                let mut owner = usize::MAX;
                let mut path = vec![self.positions[start]];
                let mut area = 0.;
                // Visit each oriented edge once. Choosing the previous neighbor
                // in angular order keeps a finite face on the right in screen space.
                while visited.insert((a, b)) {
                    owner = owner.min(self.owners[&(a, b)]);
                    area += cross(self.positions[a] - click, self.positions[b] - click);
                    if path.len() > 1 && path[path.len() - 2] == self.positions[b] {
                        path.pop();
                    } else {
                        path.push(self.positions[b]);
                    }
                    let list = &self.neighbors[b];
                    let index = list.iter().position(|v| *v == a)?;
                    (a, b) = (b, list[(index + list.len() - 1) % list.len()]);
                }
                if path.len() >= 4 && area > 0.01 && area < smallest && ink::contains(&path, click)
                {
                    smallest = area;
                    best = Some((owner, path));
                }
            }
        }
        best
    }
}

pub(super) fn find(elements: &[Value], click: Pos2) -> Option<(usize, Vec<Pos2>)> {
    let mut segments = Vec::new();
    for (owner, e) in elements.iter().enumerate() {
        if !visible(e)
            || e["locked"] == true
            || (e["polygon"] == true && e["strokeColor"] == "transparent")
            || frame_clip(elements, e).is_some_and(|clip| !clip.contains(click))
        {
            continue;
        }
        let path = ink::outline(e);
        for s in path.windows(2) {
            let (a, b) = (s[0], s[1]);
            if a.is_finite() && b.is_finite() && a.distance_sq(b) > 1e-6 {
                if segments.len() >= 32768 {
                    return None;
                }
                segments.push(Segment {
                    a,
                    b,
                    owner,
                    cuts: vec![(1., b)],
                });
            }
        }
    }
    // Sweep in x to avoid intersecting every pair on a large board. Preserve
    // drawing order in segments so ordinary outlines keep their first vertex.
    let mut order: Vec<_> = (0..segments.len()).collect();
    let left = |s: &Segment| s.a.x.min(s.b.x);
    order.sort_by(|a, b| left(&segments[*a]).total_cmp(&left(&segments[*b])));
    let mut budget = 2_000_000usize;
    let mut crossings = 0;
    for (n, &i) in order.iter().enumerate() {
        let (a, b) = (segments[i].a, segments[i].b);
        for &j in &order[n + 1..] {
            let s = &segments[j];
            if left(s) > a.x.max(b.x) {
                break;
            }
            budget = budget.checked_sub(1)?;
            if s.a.y.min(s.b.y) > a.y.max(b.y) || s.a.y.max(s.b.y) < a.y.min(b.y) {
                continue;
            }
            if let Some((t, u)) = cut(a, b, s.a, s.b) {
                let p = a.lerp(b, t);
                if t > 0. && t < 1. {
                    segments[i].cuts.push((t, p));
                }
                if u > 0. && u < 1. {
                    segments[j].cuts.push((u, p));
                }
                crossings += 1;
                if crossings > 131072 {
                    return None;
                }
            }
        }
    }
    let mut graph = Network::default();
    for segment in &mut segments {
        graph.add(segment);
    }
    graph.face(click)
}

// A hatch can enter and leave a concave region several times. Intersect each
// diagonal with all edges, including just one endpoint at a shared vertex.
pub(super) fn hatch(painter: &egui::Painter, points: &[Pos2], color: Color32, both: bool) {
    if points.len() < 3 {
        return;
    }
    let area = Rect::from_points(points).intersect(painter.clip_rect());
    if !area.is_finite() || !area.is_positive() {
        return;
    }
    let mut hits = Vec::new();
    for sign in [1., -1.].into_iter().take(if both { 2 } else { 1 }) {
        let project = |p: Pos2| p.x + sign * p.y;
        let lo = project(area.left_top()).min(project(area.left_bottom()));
        let hi = project(area.right_top()).max(project(area.right_bottom()));
        let count = ((hi - lo) / 9.).ceil().min(4096.) as usize;
        for i in 0..count {
            let at = ((lo / 9.).ceil() + i as f32) * 9.;
            hits.clear();
            let mut a = points[points.len() - 1];
            for &b in points {
                let (u, v) = (project(a), project(b));
                if (u > at) != (v > at) {
                    hits.push(a.lerp(b, (at - u) / (v - u)));
                }
                a = b;
            }
            hits.sort_by(|a, b| a.x.total_cmp(&b.x));
            for pair in hits.chunks_exact(2) {
                painter.line_segment([pair[0], pair[1]], Stroke::new(1., color));
            }
        }
    }
}
