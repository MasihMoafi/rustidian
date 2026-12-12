//! Click or drag in the overview to move the viewport without editing the scene.
use super::*;

pub(super) fn show(ui: &egui::Ui, rect: Rect, state: &mut ExcalidrawViewState, elements: &[Value]) {
    if !state.minimap || rect.height() < 500.0 || rect.width() < 280.0 || state.zen_mode {
        return;
    }
    let viewport = Rect::from_min_max(
        canvas_pos(rect.min, rect, state),
        canvas_pos(rect.max, rect, state),
    );
    let scene = elements
        .iter()
        .filter(|e| visible(e))
        .map(bounds)
        .fold(viewport, Rect::union);
    let id = ui.scope_id().with("drawing-minimap");
    egui::Area::new(id)
        .order(egui::Order::Foreground)
        .pivot(egui::Align2::LEFT_BOTTOM)
        .fixed_pos(rect.left_bottom() + egui::vec2(space::M, -64.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style())
                .inner_margin(5)
                .show(ui, |ui| {
                    let (tile, response) =
                        ui.allocate_exact_size(egui::vec2(190.0, 130.0), Sense::click_and_drag());
                    crate::ui_probe::record(ui.ctx(), "drawing-minimap", tile);
                    let key = id.with("drag-region");
                    let region = ui.data_mut(|data| {
                        if response.is_pointer_button_down_on() {
                            *data.get_temp_mut_or_insert_with(key, || scene)
                        } else {
                            let region = data.get_temp::<Rect>(key);
                            data.remove::<Rect>(key);
                            region.unwrap_or(scene)
                        }
                    });
                    let scale = ((tile.width() - 8.0) / region.width())
                        .min((tile.height() - 8.0) / region.height());
                    let project = |p: Pos2| tile.center() + (p - region.center()) * scale;
                    let painter = ui.painter_at(tile);
                    let ink = ui.visuals().text_color().gamma_multiply(0.7);
                    for e in elements.iter().filter(|e| visible(e)) {
                        if matches!(e["type"].as_str(), Some("arrow" | "line")) {
                            let points = linear_render_points(&linear_absolute_points(e), e);
                            painter.line(
                                points
                                    .into_iter()
                                    .map(|p| project(transformed_point(e, p)))
                                    .collect(),
                                Stroke::new(1.0, ink),
                            );
                        } else {
                            let b = bounds(e);
                            let r = Rect::from_center_size(
                                project(b.center()),
                                (b.size() * scale).max(Vec2::splat(1.0)),
                            );
                            if e["type"] == "text" || e["type"] == "freedraw" {
                                painter.rect_filled(r, 1, ink.gamma_multiply(0.5));
                            } else {
                                painter.rect_stroke(
                                    r,
                                    1,
                                    Stroke::new(1.0, ink),
                                    egui::StrokeKind::Inside,
                                );
                            }
                        }
                    }
                    let view = Rect::from_min_max(project(viewport.min), project(viewport.max));
                    let accent = Color32::from_rgb(105, 101, 219);
                    painter.rect_filled(view, 2, accent.gamma_multiply(0.12));
                    painter.rect_stroke(
                        view,
                        2,
                        Stroke::new(1.5, accent),
                        egui::StrokeKind::Inside,
                    );
                    if (response.clicked() || response.dragged())
                        && let Some(p) = response.interact_pointer_pos()
                    {
                        let center = region.center() + (tile.clamp(p) - tile.center()) / scale;
                        state.pan = rect.size() * 0.5 - center.to_vec2() * state.zoom;
                        ui.ctx().request_repaint();
                    }
                });
        });
}
