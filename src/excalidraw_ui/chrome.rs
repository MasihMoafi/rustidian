//! Drawing controls keep Excalidraw's own neutral canvas chrome rather than
//! inheriting the notebook palette; the drawing format has its own visual identity.

use crate::theme;
use eframe::egui::{self, Color32, FontFamily, FontId, Pos2, Rect, Stroke, Vec2};

pub(super) fn surface(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(35, 35, 41)
    } else {
        Color32::WHITE
    }
}

pub(super) fn border(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(72, 72, 82)
    } else {
        Color32::from_rgb(232, 232, 238)
    }
}

pub(super) fn hover_fill(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(55, 55, 64)
    } else {
        Color32::from_rgb(241, 241, 244)
    }
}

pub(super) fn selected_fill(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(75, 72, 140)
    } else {
        Color32::from_rgb(224, 223, 255)
    }
}

/// The drawing background is document data and can be any color. Give detached
/// controls the same opaque neutral surface as the rest of the drawing toolbar.
pub(super) fn canvas_control(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(surface(dark))
        .stroke(Stroke::new(1.0, border(dark)))
        .corner_radius(ui.visuals().window_corner_radius)
        .show(ui, content);
}

pub(super) fn compact(ui: &mut egui::Ui) {
    let dark = ui.visuals().dark_mode;
    let style = ui.style_mut();
    style.visuals.window_fill = surface(dark);
    style.visuals.panel_fill = surface(dark);
    style.visuals.extreme_bg_color = surface(dark);
    style.visuals.window_stroke = Stroke::new(1.0, border(dark));
    style.visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border(dark));
    style.visuals.widgets.hovered.bg_fill = hover_fill(dark);
    style.visuals.widgets.hovered.weak_bg_fill = hover_fill(dark);
    style.visuals.widgets.active.bg_fill = selected_fill(dark);
    style.visuals.widgets.active.weak_bg_fill = selected_fill(dark);
    style.visuals.widgets.open.bg_fill = hover_fill(dark);
    style.visuals.widgets.open.weak_bg_fill = hover_fill(dark);
    for role in [egui::TextStyle::Body, egui::TextStyle::Button] {
        style.text_styles.insert(role, FontId::proportional(14.0));
    }
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(12.0));
    style.spacing.item_spacing = Vec2::splat(theme::space::S);
}

pub(super) fn choice_button(ui: &mut egui::Ui, label: &str, selected: bool, probe: &str) -> bool {
    let category = match probe.split(':').next().unwrap_or_default() {
        "drawing-fill-style" => "Fill",
        "drawing-width" => "Stroke width",
        "drawing-stroke-style" => "Stroke style",
        "drawing-roughness" => "Sloppiness",
        "drawing-edges" => "Edges",
        "drawing-line-shape" => "Arrow shape",
        "drawing-text-align" => "Text alignment",
        "drawing-font" => "Font family",
        "drawing-font-size" => "Font size",
        _ => "Style",
    };
    let description = format!("{category}: {label}");
    let response = theme::toolbar_button_with_selected_fill(
        ui,
        &description,
        selected,
        selected_fill(ui.visuals().dark_mode),
        |ui, rect, color| {
            let artwork = match probe {
                "drawing-line-shape:sharp" => Some("arrow-straight"),
                "drawing-line-shape:curve" => Some("arrow-curved"),
                "drawing-line-shape:elbow" => Some("arrow-elbow"),
                _ => None,
            };
            if !artwork.is_some_and(|name| super::icons::paint(ui, name, rect, color)) {
                paint_choice(ui.painter(), rect, color, label, probe);
            }
        },
    );
    crate::ui_probe::record(ui.ctx(), probe, response.rect);
    response.clicked()
}

/// Show real rendered stroke samples so the choice previews its canvas result.
pub(super) fn stroke_mode_button(
    ui: &mut egui::Ui,
    label: &str,
    constant: bool,
    selected: bool,
) -> bool {
    let mode = if constant { "constant" } else { "variable" };
    let response = theme::toolbar_button_with_selected_fill(
        ui,
        label,
        selected,
        selected_fill(ui.visuals().dark_mode),
        |ui, rect, color| {
            let element = serde_json::json!({
                "type": "freedraw", "strokeWidth": 0.75, "simulatePressure": true,
                "points": [[0,8],[3,4],[6,2],[9,4],[12,7],[15,8],[18,5],[20,2]],
                "strokeOptions": {"variability": mode, "streamline": 0.2}
            });
            let origin = rect.center() - egui::vec2(10.0, 5.0);
            let points: Vec<Pos2> = rustidian::excalidraw::freehand::outline(&element)
                .iter()
                .map(|p| origin + egui::vec2(p.x, p.y))
                .collect();
            super::paint_freehand(ui.painter(), &points, color, mode);
        },
    );
    crate::ui_probe::record(
        ui.ctx(),
        format!("drawing-stroke-mode:{mode}"),
        response.rect,
    );
    response.clicked()
}

pub(super) fn action_button(
    ui: &mut egui::Ui,
    tooltip: &str,
    probe: &str,
    icon: &str,
) -> egui::Response {
    let response = theme::toolbar_button(ui, tooltip, false, |ui, rect, color| {
        let artwork = match icon {
            "duplicate" => Some("duplicate"),
            "delete" => Some("delete"),
            "link" => Some("link"),
            _ => None,
        };
        if !artwork.is_some_and(|name| super::icons::paint(ui, name, rect, color)) {
            paint_action(ui.painter(), rect, color, ui.visuals().window_fill, icon);
        }
    });
    crate::ui_probe::record(ui.ctx(), probe, response.rect);
    response
}

fn paint_action(painter: &egui::Painter, rect: Rect, color: Color32, fill: Color32, icon: &str) {
    let p = |x: f32, y: f32| rect.center() + egui::vec2(x - 12.0, y - 12.0);
    let stroke = Stroke::new(1.5, color);
    let line = |a: Pos2, b: Pos2| {
        painter.line_segment([a, b], stroke);
    };
    match icon {
        "duplicate" => {
            painter.rect_stroke(
                Rect::from_min_max(p(4.0, 4.0), p(14.0, 14.0)),
                2,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.rect_filled(Rect::from_min_max(p(8.0, 8.0), p(20.0, 20.0)), 2, fill);
            painter.rect_stroke(
                Rect::from_min_max(p(8.0, 8.0), p(20.0, 20.0)),
                2,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        "delete" => {
            line(p(6.0, 7.0), p(18.0, 7.0));
            line(p(10.0, 7.0), p(10.0, 5.0));
            line(p(10.0, 5.0), p(14.0, 5.0));
            line(p(14.0, 5.0), p(14.0, 7.0));
            painter.add(egui::Shape::line(
                vec![p(7.0, 8.0), p(8.0, 20.0), p(16.0, 20.0), p(17.0, 8.0)],
                stroke,
            ));
            line(p(10.5, 11.0), p(10.5, 17.0));
            line(p(13.5, 11.0), p(13.5, 17.0));
        }
        "link" => {
            let link_outline = |left: f32, top: f32| {
                let right = left + 9.0;
                let bottom = top + 7.0;
                vec![
                    p(left + 2.0, top),
                    p(right - 2.0, top),
                    p(right, top + 2.0),
                    p(right, bottom - 2.0),
                    p(right - 2.0, bottom),
                    p(left + 2.0, bottom),
                    p(left, bottom - 2.0),
                    p(left, top + 2.0),
                ]
            };
            painter.add(egui::Shape::closed_line(link_outline(4.0, 7.0), stroke));
            painter.add(egui::Shape::convex_polygon(
                link_outline(11.0, 10.0),
                fill,
                Stroke::NONE,
            ));
            painter.add(egui::Shape::closed_line(link_outline(11.0, 10.0), stroke));
        }
        "line-editor" => {
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [p(4.0, 18.0), p(8.0, 5.0), p(16.0, 19.0), p(20.0, 6.0)],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
            for point in [p(4.0, 18.0), p(12.0, 12.0), p(20.0, 6.0)] {
                painter.circle_filled(point, 2.2, color);
            }
        }
        _ => {}
    }
}

fn paint_choice(painter: &egui::Painter, rect: Rect, color: Color32, label: &str, probe: &str) {
    let p = |x: f32, y: f32| rect.center() + egui::vec2(x - 12.0, y - 12.0);
    let stroke = Stroke::new(1.5, color);
    let line = |a: Pos2, b: Pos2, width: f32| {
        painter.line_segment([a, b], Stroke::new(width, color));
    };
    if probe.starts_with("drawing-fill-style:") {
        let box_rect = Rect::from_min_max(p(5.0, 5.0), p(19.0, 19.0));
        if label == "Solid" {
            painter.rect_filled(box_rect, 2, color);
        } else {
            painter.rect_stroke(box_rect, 2, stroke, egui::StrokeKind::Inside);
            for offset in [0.0, 4.0, 8.0] {
                line(p(6.0 + offset, 6.0), p(6.0, 6.0 + offset), 1.0);
                line(p(18.0, 10.0 + offset), p(10.0 + offset, 18.0), 1.0);
                if label == "Cross" {
                    line(p(6.0 + offset, 18.0), p(6.0, 18.0 - offset), 1.0);
                    line(p(18.0, 14.0 - offset), p(10.0 + offset, 6.0), 1.0);
                }
            }
        }
    } else if probe.starts_with("drawing-width:") {
        let width = match label {
            "Bold" => 3.0,
            "Extra" => 5.0,
            _ => 1.5,
        };
        line(p(5.0, 12.0), p(19.0, 12.0), width);
    } else if probe.starts_with("drawing-stroke-style:") {
        match label {
            "Dashed" => {
                line(p(4.0, 12.0), p(10.0, 12.0), 1.5);
                line(p(14.0, 12.0), p(20.0, 12.0), 1.5);
            }
            "Dotted" => {
                for x in [5.0, 12.0, 19.0] {
                    painter.circle_filled(p(x, 12.0), 1.4, color);
                }
            }
            _ => line(p(4.0, 12.0), p(20.0, 12.0), 1.5),
        }
    } else if probe.starts_with("drawing-roughness:") {
        let offset = match label {
            "Artist" => 1.5,
            "Cartoonist" => 3.0,
            _ => 0.0,
        };
        painter.add(egui::Shape::line(
            vec![
                p(4.0, 15.0),
                p(10.0, 8.0 - offset),
                p(14.0, 14.0 + offset),
                p(20.0, 7.0),
            ],
            stroke,
        ));
    } else if probe.starts_with("drawing-edges:") {
        if probe.ends_with(":round") {
            line(p(5.0, 19.0), p(5.0, 12.0), 1.5);
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [p(5.0, 12.0), p(5.0, 6.0), p(6.0, 5.0), p(12.0, 5.0)],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
            line(p(12.0, 5.0), p(19.0, 5.0), 1.5);
        } else {
            painter.add(egui::Shape::line(
                vec![p(5.0, 19.0), p(5.0, 5.0), p(19.0, 5.0)],
                stroke,
            ));
        }
    } else if probe.starts_with("drawing-line-shape:") {
        if label == "Round" {
            painter.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [p(4.0, 19.0), p(4.0, 8.0), p(20.0, 17.0), p(20.0, 5.0)],
                false,
                Color32::TRANSPARENT,
                stroke,
            ));
        } else if label == "Elbow" {
            painter.add(egui::Shape::line(
                vec![p(4.0, 19.0), p(4.0, 12.0), p(20.0, 12.0), p(20.0, 5.0)],
                stroke,
            ));
        } else {
            painter.add(egui::Shape::line(
                vec![p(4.0, 19.0), p(12.0, 12.0), p(20.0, 5.0)],
                stroke,
            ));
        }
        line(p(15.0, 7.0), p(20.0, 5.0), 1.5);
        line(p(20.0, 5.0), p(21.0, 10.0), 1.5);
    } else if probe.starts_with("drawing-text-align:") {
        for (row, width) in [(0.0, 16.0), (1.0, 10.0), (2.0, 16.0), (3.0, 10.0)] {
            let x = if probe.ends_with(":right") {
                20.0 - width
            } else if probe.ends_with(":center") {
                12.0 - width / 2.0
            } else {
                4.0
            };
            line(p(x, 6.0 + row * 4.0), p(x + width, 6.0 + row * 4.0), 1.5);
        }
    } else {
        let (text, font) = if probe.starts_with("drawing-font:") {
            let id = probe
                .rsplit(':')
                .next()
                .and_then(|id| id.parse::<i64>().ok())
                .unwrap_or(5);
            let face = rustidian::excalidraw::fonts::face(&serde_json::json!({"fontFamily":id}));
            let family = FontFamily::Name(face.name.into());
            ("Aa", FontId::new(16.0, family))
        } else {
            (label, FontId::proportional(14.0))
        };
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            text,
            font,
            color,
        );
    }
}

pub(super) fn color_swatch(
    ui: &mut egui::Ui,
    color: Option<Color32>,
    selected: bool,
    probe: &str,
) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::splat(theme::space::CONTROL_SM), egui::Sense::click());
    let label = color.map_or_else(
        || "Transparent".to_owned(),
        |c| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b()),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, &label)
    });
    theme::control_feedback(ui, &response);
    let tile = rect.shrink(3.0);
    ui.painter()
        .rect_filled(tile, 3, color.unwrap_or(ui.visuals().window_fill));
    if color.is_none() {
        let cell = tile.width() / 4.0;
        for row in 0..4 {
            for col in 0..4 {
                if (row + col) % 2 == 0 {
                    let square = Rect::from_min_size(
                        tile.min + egui::vec2(col as f32 * cell, row as f32 * cell),
                        Vec2::splat(cell),
                    );
                    ui.painter().rect_filled(
                        square,
                        0,
                        ui.visuals().widgets.noninteractive.bg_stroke.color,
                    );
                }
            }
        }
    }
    if selected {
        ui.painter().rect_stroke(
            rect.shrink(0.5),
            5,
            Stroke::new(1.5, theme::interactive(ui)),
            egui::StrokeKind::Inside,
        );
    }
    crate::ui_probe::record(ui.ctx(), probe, rect);
    response.on_hover_text(label).clicked()
}

/// A miniature line with the arrowhead drawn at one end, matching the canvas
/// rendering so the picker icons show exactly what the drawing will use.
pub(super) fn paint_arrowhead_icon(
    painter: &egui::Painter,
    rect: Rect,
    color: Color32,
    kind: &str,
    start_side: bool,
) {
    let center_y = rect.center().y;
    let left = rect.left() + 5.0;
    let right = rect.right() - 5.0;
    if kind == "none" || kind.is_empty() {
        let dim = color.gamma_multiply(0.45);
        let faint = Stroke::new(1.4, dim);
        let (head, tail) = if start_side {
            (left, right)
        } else {
            (right, left)
        };
        let shaft_end = head + (tail - head) * 0.55;
        painter.line_segment(
            [egui::pos2(tail, center_y), egui::pos2(shaft_end, center_y)],
            faint,
        );
        let x = egui::pos2(head, center_y);
        painter.line_segment(
            [x + egui::vec2(-3.0, -3.0), x + egui::vec2(3.0, 3.0)],
            faint,
        );
        painter.line_segment(
            [x + egui::vec2(-3.0, 3.0), x + egui::vec2(3.0, -3.0)],
            faint,
        );
        return;
    }
    let stroke = Stroke::new(1.4, color);
    painter.line_segment(
        [egui::pos2(left, center_y), egui::pos2(right, center_y)],
        stroke,
    );
    let (tip, before) = if start_side {
        (egui::pos2(left, center_y), egui::pos2(left + 6.0, center_y))
    } else {
        (
            egui::pos2(right, center_y),
            egui::pos2(right - 6.0, center_y),
        )
    };
    // Icons scale the head to the drawn shaft like a short real arrow would.
    super::paint_arrowhead(
        painter,
        tip,
        before,
        Some(kind),
        stroke,
        None,
        super::ArrowheadScale {
            zoom: 1.0,
            size: Some(
                rustidian::excalidraw::arrowheads::base_size(kind).min((right - left) / 2.0),
            ),
        },
    );
}

pub(super) fn arrowhead_button(
    ui: &mut egui::Ui,
    tooltip: &str,
    kind: &str,
    start_side: bool,
    selected: bool,
    probe: &str,
) -> egui::Response {
    let response = theme::toolbar_button_with_selected_fill(
        ui,
        tooltip,
        selected,
        selected_fill(ui.visuals().dark_mode),
        |ui, rect, color| {
            paint_arrowhead_icon(ui.painter(), rect, color, kind, start_side);
        },
    );
    crate::ui_probe::record(ui.ctx(), probe, response.rect);
    response
}
