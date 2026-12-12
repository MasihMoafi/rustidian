//! Reserve each fill's place in the paint list, then size the visible textures together.
use super::*;
use std::collections::HashMap;

#[derive(Clone)]
struct FreehandTexture {
    fingerprint: u64,
    texture: egui::TextureHandle,
    pass: u64,
}

type Cache = HashMap<String, FreehandTexture>;

struct Contour {
    painter: egui::Painter,
    slot: egui::layers::ShapeIdx,
    bounds: Rect,
    points: Vec<Pos2>,
    color: Color32,
    id: String,
    smooth: bool,
}

#[derive(Default)]
pub(super) struct Batch(Vec<Contour>);

impl Batch {
    pub(super) fn push(
        &mut self,
        painter: &egui::Painter,
        points: &[Pos2],
        color: Color32,
        id: &str,
        smooth: bool,
    ) {
        if points.is_empty() || color == Color32::TRANSPARENT {
            return;
        }
        let bounds = Rect::from_points(points).expand(2.0);
        if !bounds.is_finite() || !bounds.intersects(painter.clip_rect()) {
            return;
        }
        // Keep a small border for antialiasing while zoomed into a large shape.
        let bounds = bounds.intersect(painter.clip_rect().expand(2.0));
        self.0.push(Contour {
            painter: painter.clone(),
            slot: painter.add(egui::Shape::Noop),
            bounds,
            points: points.to_vec(),
            color,
            id: id.to_owned(),
            smooth,
        });
    }

    pub(super) fn finish(self) {
        let Some(first) = self.0.first() else {
            return;
        };
        let ctx = first.painter.ctx().clone();
        let pass = ctx.cumulative_pass_nr();
        let cache_id = egui::Id::unique("drawing-freehand-textures");
        let mut cache = ctx.data_mut(|d| d.remove_temp::<Cache>(cache_id).unwrap_or_default());
        // Leave room for fonts, controls, images and additional layout passes.
        // Reduce the longest edges first so small details keep their native resolution.
        let budget = crate::plugin_protocol::MAX_TEXTURE_BYTES * 3 / 8;
        let mut limit = 2048.0;
        loop {
            let bytes: u64 = self
                .0
                .iter()
                .map(|item| {
                    let (_, _, w, h) = item.raster_size(limit);
                    u64::from(w) * u64::from(h) * 4
                })
                .sum();
            if bytes <= budget as u64 || limit <= 1.0 {
                break;
            }
            limit *= 0.75;
        }
        for item in self.0 {
            item.paint(limit, pass, &mut cache);
        }
        // Never evict the beginning of a large scene while painting its end.
        cache.retain(|_, entry| entry.pass >= pass.saturating_sub(1));
        ctx.data_mut(|d| d.insert_temp(cache_id, cache));
    }
}

impl Contour {
    fn raster_size(&self, limit: f32) -> (Rect, f32, u32, u32) {
        let bounds = self.bounds;
        let painter = &self.painter;
        // Rasterize and present the same pixel rectangle. Stretching a ceil-sized
        // pixmap into fractional bounds bilinearly filters the antialiased edge twice.
        let pixels = painter.ctx().pixels_per_point();
        let min = egui::pos2(
            (bounds.min.x * pixels).floor() / pixels,
            (bounds.min.y * pixels).floor() / pixels,
        );
        let span = bounds.max - min;
        let scale = pixels.min(limit / span.x.max(span.y));
        let width = (span.x * scale).ceil().max(1.0) as u32;
        let height = (span.y * scale).ceil().max(1.0) as u32;
        let bounds = Rect::from_min_size(min, egui::vec2(width as f32, height as f32) / scale);
        (bounds, scale, width, height)
    }

    fn paint(self, limit: f32, pass: u64, cache: &mut Cache) {
        use resvg::tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Transform};
        use std::hash::{Hash, Hasher};
        let (bounds, scale, width, height) = self.raster_size(limit);
        let painter = &self.painter;
        let points = &self.points;
        let color = self.color;
        let smooth = self.smooth;
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        color.hash(&mut hash);
        smooth.hash(&mut hash);
        width.hash(&mut hash);
        height.hash(&mut hash);
        scale.to_bits().hash(&mut hash);
        for p in points {
            (p.x - bounds.min.x).to_bits().hash(&mut hash);
            (p.y - bounds.min.y).to_bits().hash(&mut hash);
        }
        let fingerprint = hash.finish();
        let cached = cache
            .get_mut(&self.id)
            .filter(|entry| entry.fingerprint == fingerprint);
        let texture = if let Some(entry) = cached {
            entry.pass = pass;
            entry.texture.clone()
        } else {
            let mut path = PathBuilder::new();
            let first = (points[0] - bounds.min) * scale;
            path.move_to(first.x, first.y);
            for (i, p) in points.iter().enumerate() {
                let control = (*p - bounds.min) * scale;
                if smooth {
                    let mid = p.lerp(points[(i + 1) % points.len()], 0.5);
                    let end = (mid - bounds.min) * scale;
                    path.quad_to(control.x, control.y, end.x, end.y);
                } else {
                    // A region already follows sampled curves. Smoothing it again
                    // cuts away the corners at intersections with straight lines.
                    path.line_to(control.x, control.y);
                }
            }
            path.close();
            let Some(path) = path.finish() else {
                return;
            };
            let Some(mut pixmap) = Pixmap::new(width, height) else {
                return;
            };
            let mut paint = Paint::default();
            let [r, g, b, a] = color.to_srgba_unmultiplied();
            paint.set_color_rgba8(r, g, b, a);
            pixmap.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
            let image = egui::ColorImage::from_rgba_premultiplied(
                [width as usize, height as usize],
                pixmap.data(),
            );
            let texture =
                painter
                    .ctx()
                    .load_texture("freehand", image, egui::TextureOptions::LINEAR);
            cache.insert(
                self.id,
                FreehandTexture {
                    fingerprint,
                    pass,
                    texture: texture.clone(),
                },
            );
            texture
        };
        painter.set(
            self.slot,
            egui::Shape::image(
                texture.id(),
                bounds,
                Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            ),
        );
    }
}
