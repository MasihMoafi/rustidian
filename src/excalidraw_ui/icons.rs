//! Optional drawing-plugin artwork stays outside the executable, so a local
//! icon collection can be installed without rebuilding or publishing it.
use eframe::egui::{self, Color32, Rect, Vec2};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Default)]
struct Icons(HashMap<&'static str, Arc<[u8]>>);

impl Icons {
    fn load() -> Self {
        let Some(catalog) = rustidian::vaults::location() else {
            return Self::default();
        };
        let Some(root) = catalog.parent() else {
            return Self::default();
        };
        let root = root.join("plugins/drawing/icons");
        let mut icons = HashMap::new();
        for name in [
            "select",
            "freedraw",
            "eraser",
            "arrow-straight",
            "arrow-curved",
            "arrow-elbow",
            "hand",
            "rectangle",
            "diamond",
            "ellipse",
            "line",
            "text",
            "image",
            "frame",
            "laser",
            "lock",
            "undo",
            "redo",
            "send-to-back",
            "send-backward",
            "bring-forward",
            "bring-to-front",
            "duplicate",
            "delete",
            "link",
            "unlock",
            "align-left",
            "center-horizontally",
            "align-right",
            "align-top",
            "center-vertically",
            "align-bottom",
            "distribute-horizontally",
            "distribute-vertically",
        ] {
            let path = root.join(format!("{name}.svg"));
            if std::fs::metadata(&path).is_ok_and(|m| m.len() <= 128 * 1024)
                && let Ok(bytes) = std::fs::read(path)
                && resvg::usvg::Tree::from_data(&bytes, &Default::default()).is_ok()
            {
                icons.insert(name, Arc::from(bytes));
            }
        }
        Self(icons)
    }
}

/// White path artwork is tinted by the control's actual interaction state.
/// Missing or invalid local assets retain the host's existing drawing glyph.
pub(super) fn paint(ui: &egui::Ui, name: &'static str, rect: Rect, color: Color32) -> bool {
    let key = egui::Id::unique("drawing-plugin-icons");
    let icons = ui
        .ctx()
        .data_mut(|data| data.get_temp_mut_or_insert_with(key, Icons::load).clone());
    let Some(bytes) = icons.0.get(name) else {
        return false;
    };
    egui::Image::from_bytes(format!("bytes://drawing-plugin/{name}.svg"), bytes.clone())
        .tint(color)
        .paint_at(ui, Rect::from_center_size(rect.center(), Vec2::splat(20.0)));
    true
}

pub(super) fn available(ui: &egui::Ui, names: &[&str]) -> bool {
    ui.ctx().data_mut(|data| {
        let key = egui::Id::unique("drawing-plugin-icons");
        let icons = data.get_temp_mut_or_insert_with(key, Icons::load);
        names.iter().any(|name| icons.0.contains_key(name))
    })
}

/// Keep the four layer controls the same size with or without local artwork.
pub(super) fn layer_button(
    ui: &mut egui::Ui,
    name: &'static str,
    label: &str,
    tooltip: &str,
) -> egui::Response {
    let response = crate::theme::toolbar_button(ui, tooltip, false, |ui, rect, color| {
        if !paint(ui, name, rect, color) {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                label,
                egui::TextStyle::Button.resolve(ui.style()),
                color,
            );
        }
    });
    crate::ui_probe::record(ui.ctx(), format!("drawing-action:{name}"), response.rect);
    response
}

/// Keep the existing fallback until locally approved artwork is installed.
pub(super) fn button(
    ui: &mut egui::Ui,
    name: &'static str,
    label: &str,
    tooltip: &str,
) -> egui::Response {
    let response = if available(ui, &[name]) {
        crate::theme::toolbar_button(ui, tooltip, false, |ui, rect, color| {
            paint(ui, name, rect, color);
        })
    } else {
        ui.button(label).on_hover_text(tooltip)
    };
    crate::ui_probe::record(ui.ctx(), format!("drawing-action:{name}"), response.rect);
    response
}
