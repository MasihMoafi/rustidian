//! Scene-space constraints shared by pointer previews and committed gestures.
//! Reference: Excalidraw 4372494, element/src/{sizeHelpers,dragElements}.ts.
use super::*;

const STEP: f32 = std::f32::consts::PI / 12.0;

pub(super) fn snap_angle(angle: f32) -> f32 {
    (angle / STEP + 0.5).floor() * STEP
}

pub(super) fn shape(start: Pos2, end: Pos2, square: bool, centered: bool) -> Rect {
    let delta = end - start;
    let corner = if square {
        let side = delta.x.abs().max(delta.y.abs());
        egui::vec2(side.copysign(delta.x), side.copysign(delta.y))
    } else {
        delta
    };
    let opposite = if centered { start - corner } else { start };
    Rect::from_two_pos(opposite, start + corner)
}

// Project onto the chosen ray. Keeping the pointer's x coordinate would make
// the endpoint jump at steep angles. A dragged vertex can retain its old slope.
pub(super) fn linear(pivot: Pos2, pointer: Pos2, original: Option<Pos2>) -> Pos2 {
    let angle = pointer_angle(pivot, pointer);
    let mut locked = snap_angle(angle);
    if let Some(old) = original.filter(|old| *old != pivot) {
        let prior = pointer_angle(pivot, old);
        let distance = normalized_angle(angle - prior);
        if distance.abs() < STEP / 6.0 {
            locked = prior;
        } else if (angle / STEP).floor() == (prior / STEP).floor() {
            locked = if distance > 0.0 {
                (prior / STEP).ceil() * STEP
            } else {
                (prior / STEP).floor() * STEP
            };
        }
    }
    let direction = egui::vec2(locked.cos(), locked.sin());
    pivot + direction * (pointer - pivot).dot(direction)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn shape_drag_tracks_the_longer_axis_in_both_directions() {
        let start = pos2(100.0, 100.0);
        let end = pos2(70.0, 180.0);
        let square = shape(start, end, true, false);
        assert_eq!(square.min, pos2(20.0, 100.0));
        assert_eq!(square.max, pos2(100.0, 180.0));
        let centered = shape(start, end, true, true);
        assert_eq!(centered.center(), start);
        assert_eq!(centered.size(), Vec2::splat(160.0));
        assert_eq!(
            shape(start, end, false, false),
            Rect::from_two_pos(start, end)
        );
    }

    #[test]
    fn connector_projects_from_the_last_vertex_and_preserves_a_custom_slope() {
        let pivot = pos2(20.0, 30.0);
        let pointer = pos2(120.0, 110.0);
        assert!(linear(pivot, pointer, None).distance(pos2(110.0, 120.0)) < 0.001);
        assert!(linear(pivot, pos2(18.0, -70.0), None).distance(pos2(20.0, -70.0)) < 0.001);
        assert!(linear(pivot, pointer, Some(pos2(70.0, 70.0))).distance(pointer) < 0.001);
        assert_eq!(linear(pivot, pivot, None), pivot);
    }
}
