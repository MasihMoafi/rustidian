//! Cached rasterization of the same seeded paths used by SVG/PNG export.
use super::*;
use std::hash::{Hash, Hasher};

#[derive(Clone)]
struct CachedShape {
    fingerprint: u64,
    texture: egui::TextureHandle,
}

pub(super) fn paint(
    ui: &egui::Ui,
    canvas: Rect,
    state: &ExcalidrawViewState,
    element: &Value,
) -> bool {
    if !matches!(
        element["type"].as_str(),
        Some("rectangle" | "diamond" | "ellipse")
    ) {
        return false;
    }
    let size = egui::vec2(number(element, "width"), number(element, "height"));
    if size.min_elem() <= 0.0 || size.max_elem() > 20_000.0 {
        return false;
    }
    let padding = number(element, "strokeWidth").max(1.0) * 3.0 + 8.0;
    let origin = point(element);
    let bounds = Rect::from_two_pos(
        screen_pos(origin, canvas, state),
        screen_pos(origin + size, canvas, state),
    )
    .expand(padding * state.zoom);
    // Rotation may make an otherwise off-screen rectangle visible.
    if !canvas.intersects(Rect::from_center_size(
        bounds.center(),
        Vec2::splat(bounds.size().length()),
    )) {
        return true;
    }
    let scale =
        (state.zoom * ui.ctx().pixels_per_point()).min(2048.0 / (size.max_elem() + 2.0 * padding));
    let width = ((size.x + 2.0 * padding) * scale).ceil().max(1.0) as u32;
    let height = ((size.y + 2.0 * padding) * scale).ceil().max(1.0) as u32;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for key in [
        "type",
        "width",
        "height",
        "seed",
        "roughness",
        "roundness",
        "strokeColor",
        "strokeWidth",
        "strokeStyle",
        "backgroundColor",
        "fillStyle",
    ] {
        element[key].to_string().hash(&mut hasher);
    }
    width.hash(&mut hasher);
    height.hash(&mut hasher);
    let fingerprint = hasher.finish();
    let id = element["id"].as_str().unwrap_or_default();
    let cache_id = egui::Id::unique("drawing-seeded-shapes");
    let cached = ui.ctx().data_mut(|data| {
        data.get_temp_mut_or_default::<std::collections::HashMap<String, CachedShape>>(cache_id)
            .get(id)
            .filter(|item| item.fingerprint == fingerprint)
            .cloned()
    });
    let texture = if let Some(cached) = cached {
        cached.texture
    } else {
        let Some(paths) = rustidian::excalidraw::rough_shapes::svg(element) else {
            return false;
        };
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"{} {} {} {}\">{paths}</svg>",
            -padding,
            -padding,
            size.x + 2.0 * padding,
            size.y + 2.0 * padding
        );
        let Ok(tree) = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()) else {
            return false;
        };
        let Some(mut pixels) = resvg::tiny_skia::Pixmap::new(width, height) else {
            return false;
        };
        resvg::render(
            &tree,
            resvg::tiny_skia::Transform::identity(),
            &mut pixels.as_mut(),
        );
        let image = egui::ColorImage::from_rgba_premultiplied(
            [width as usize, height as usize],
            pixels.data(),
        );
        let texture = ui
            .ctx()
            .load_texture("seeded shape", image, egui::TextureOptions::LINEAR);
        ui.ctx().data_mut(|data| {
            let cache = data
                .get_temp_mut_or_default::<std::collections::HashMap<String, CachedShape>>(
                    cache_id,
                );
            let used: usize = cache
                .values()
                .map(|entry| entry.texture.size()[0] * entry.texture.size()[1] * 4)
                .sum();
            if used + width as usize * height as usize * 4 > 32 * 1024 * 1024 || cache.len() >= 128
            {
                cache.clear();
            }
            cache.insert(
                id.to_owned(),
                CachedShape {
                    fingerprint,
                    texture: texture.clone(),
                },
            );
        });
        texture
    };
    egui::Image::new(&texture)
        .tint(Color32::WHITE.gamma_multiply(opacity_factor(element)))
        .rotate(element_angle(element), Vec2::splat(0.5))
        .paint_at(ui, bounds);
    true
}
