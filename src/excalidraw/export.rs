use super::elements::{bounds, linear_points, normalized_arrowhead, number, visible};
use super::geometry::{Point, elbow_route, end_tangents, smooth_curve};
use serde_json::Value;

pub const ARROW_LABEL_PADDING: f32 = 5.0;

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn color(element: &Value, key: &str, fallback: &str) -> String {
    element[key]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(fallback)
        .to_owned()
}

fn opacity(element: &Value) -> f32 {
    (element["opacity"].as_f64().unwrap_or(100.0) as f32 / 100.0).clamp(0.0, 1.0)
}

fn stroke_attributes(element: &Value) -> String {
    let width = number(element, "strokeWidth").max(1.0);
    let dash = match element["strokeStyle"].as_str().unwrap_or("solid") {
        "dashed" => format!(" stroke-dasharray=\"{} {}\"", width * 5.0, width * 3.0),
        "dotted" => format!(" stroke-dasharray=\"{} {}\"", width * 0.8, width * 3.0),
        _ => String::new(),
    };
    format!(
        "stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"{}",
        escape(&color(element, "strokeColor", "#1e1e1e")),
        width,
        dash
    )
}

fn fill_value(element: &Value, pattern_id: Option<&str>) -> String {
    let background = element["backgroundColor"].as_str().unwrap_or("transparent");
    if background.eq_ignore_ascii_case("transparent") {
        return "none".into();
    }
    match element["fillStyle"].as_str().unwrap_or("solid") {
        "hachure" | "cross-hatch" => {
            pattern_id.map_or_else(|| "none".into(), |id| format!("url(#{id})"))
        }
        _ => escape(background),
    }
}

fn transform(element: &Value, cx: f32, cy: f32) -> String {
    let angle = number(element, "angle");
    if element["type"] == "image" {
        let [sx, sy] = [0, 1].map(|i: usize| {
            if element["scale"][i].as_f64().unwrap_or(1.0) < 0.0 {
                -1
            } else {
                1
            }
        });
        if sx < 0 || sy < 0 {
            return format!(
                r#" transform="translate({cx} {cy}) rotate({}) scale({sx} {sy}) translate({} {})""#,
                angle.to_degrees(),
                -cx,
                -cy
            );
        }
    }
    if angle.abs() <= f32::EPSILON {
        String::new()
    } else {
        format!(
            " transform=\"rotate({} {} {})\"",
            angle.to_degrees(),
            cx,
            cy
        )
    }
}

fn polyline_points(points: &[Point]) -> String {
    points
        .iter()
        .map(|point| format!("{},{}", point.x, point.y))
        .collect::<Vec<_>>()
        .join(" ")
}

fn render_linear_points(element: &Value) -> Vec<Point> {
    let control = linear_points(element);
    if element["elbowed"].as_bool().unwrap_or(false) {
        elbow_route(&control)
    } else if matches!(element["type"].as_str(), Some("line" | "arrow"))
        && !element["roundness"].is_null()
    {
        smooth_curve(&control)
    } else {
        control
    }
}

fn arrowhead_shape(
    kind: &str,
    tip: Point,
    incoming: Point,
    stroke: &str,
    width: f32,
    opacity: f32,
    size: f32,
) -> String {
    let direction = tip - incoming;
    if direction.length_sq() <= f32::EPSILON {
        return String::new();
    }
    let angle = direction.y.atan2(direction.x).to_degrees();
    let head_angle = super::arrowheads::angle(kind, size);
    let half = size * head_angle.sin();
    let back = size * head_angle.cos();
    let transform = format!(
        "transform=\"translate({} {}) rotate({})\" opacity=\"{}\"",
        tip.x, tip.y, angle, opacity
    );
    let style = format!(
        "stroke=\"{stroke}\" stroke-width=\"{width}\" stroke-linecap=\"round\" stroke-linejoin=\"round\""
    );
    match kind {
        "bar" => format!(
            "<line x1=\"0\" y1=\"{}\" x2=\"0\" y2=\"{}\" {} {transform}/>",
            -half, half, style
        ),
        "dot" | "circle" => format!(
            "<circle cx=\"{}\" cy=\"0\" r=\"{}\" fill=\"{stroke}\" stroke=\"none\" {transform}/>",
            0.0,
            (size + width - 2.0).max(0.0) * 0.5
        ),
        "circle_outline" => format!(
            "<circle cx=\"{}\" cy=\"0\" r=\"{}\" fill=\"none\" {} {transform}/>",
            0.0,
            (size + width - 2.0).max(0.0) * 0.5,
            style
        ),
        "triangle" => format!(
            "<polygon points=\"0,0 {},{} {},{}\" fill=\"{stroke}\" stroke=\"none\" {transform}/>",
            -back, -half, -back, half
        ),
        "triangle_outline" => format!(
            "<polygon points=\"0,0 {},{} {},{}\" fill=\"none\" {} {transform}/>",
            -back, -half, -back, half, style
        ),
        "diamond" => format!(
            "<polygon points=\"0,0 {},{} {},0 {},{}\" fill=\"{stroke}\" stroke=\"none\" {transform}/>",
            -back,
            -half,
            -size * 2.0,
            -back,
            half
        ),
        "diamond_outline" => format!(
            "<polygon points=\"0,0 {},{} {},0 {},{}\" fill=\"none\" {} {transform}/>",
            -back,
            -half,
            -size * 2.0,
            -back,
            half,
            style
        ),
        "crowfoot_one" => format!(
            "<path d=\"M 0 0 L {} 0 M {} {} L {} {}\" fill=\"none\" {} {transform}/>",
            -size,
            -size * 0.65,
            -half,
            -size * 0.65,
            half,
            style
        ),
        "crowfoot_many" => format!(
            "<path d=\"M 0 0 L {} 0 M {} {} L {} 0 L {} {} M {} 0 L {} 0\" fill=\"none\" {} {transform}/>",
            -size,
            -size,
            -half,
            -size * 0.65,
            -size,
            half,
            -size,
            -size * 0.65,
            style
        ),
        "crowfoot_one_or_many" => format!(
            "<path d=\"M 0 0 L {} 0 M {} {} L {} {} M {} {} L {} 0 L {} {}\" fill=\"none\" {} {transform}/>",
            -size,
            -size * 0.95,
            -half,
            -size * 0.95,
            half,
            -size,
            -half,
            -size * 0.65,
            -size,
            half,
            style
        ),
        _ => format!(
            "<path d=\"M {} {} L 0 0 L {} {}\" fill=\"none\" {} {transform}/>",
            -back, -half, -back, half, style
        ),
    }
}

fn text_svg(element: &Value) -> String {
    let x = number(element, "x");
    let y = number(element, "y");
    let width = number(element, "width");
    let size = number(element, "fontSize").max(1.0);
    let line_height = element["lineHeight"].as_f64().unwrap_or(1.25) as f32;
    let align = element["textAlign"].as_str().unwrap_or("left");
    let (anchor, tx) = match align {
        "center" => ("middle", x + width * 0.5),
        "right" => ("end", x + width),
        _ => ("start", x),
    };
    let family = super::fonts::face(element).name;
    let mut lines = String::new();
    for (index, line) in element["text"].as_str().unwrap_or("").lines().enumerate() {
        let dy = if index == 0 { size } else { size * line_height };
        lines.push_str(&format!(
            "<tspan x=\"{}\" dy=\"{}\">{}</tspan>",
            tx,
            dy,
            escape(line)
        ));
    }
    format!(
        "<text x=\"{}\" y=\"{}\" font-family=\"{}\" font-size=\"{}\" fill=\"{}\" text-anchor=\"{}\" opacity=\"{}\"{}>{}</text>",
        tx,
        y,
        escape(family),
        size,
        escape(&color(element, "strokeColor", "#1e1e1e")),
        anchor,
        opacity(element),
        transform(
            element,
            x + width * 0.5,
            y + number(element, "height") * 0.5
        ),
        lines
    )
}

// A clip path would leave the original pixels recoverable in a static SVG.
// Only explicit editable scene metadata may retain the source of a crop.
fn exported_image<'a>(url: &'a str, crop: &Value) -> Option<std::borrow::Cow<'a, str>> {
    use base64::Engine;
    if crop.is_null() {
        return url.starts_with("data:image/").then(|| url.into());
    }
    let uri = crate::assets::data_image_uri(url)?;
    let (bytes, _) = crate::assets::data_image(&uri)?;
    let source = image::load_from_memory(&bytes).ok()?;
    // The editor stores coordinates relative to the original natural size.
    // Round both edges to pixel boundaries, even for scaled replacements.
    let axis = |origin: &str, extent: &str, natural: &str, pixels: u32| {
        let start = crop[origin].as_f64()?;
        let size = crop[extent].as_f64()?;
        let length = crop[natural].as_f64()?;
        if length <= 0.0 || size <= 0.0 {
            return None;
        }
        let edge = |v: f64| ((v / length).clamp(0.0, 1.0) * f64::from(pixels)).round() as u32;
        let (first, last) = (edge(start), edge(start + size));
        (last > first).then(|| (first, last - first))
    };
    let (x, width) = axis("x", "width", "naturalWidth", source.width())?;
    let (y, height) = axis("y", "height", "naturalHeight", source.height())?;
    let mut out = std::io::Cursor::new(Vec::new());
    source
        .crop_imm(x, y, width, height)
        .write_to(&mut out, image::ImageFormat::Png)
        .ok()?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(out.into_inner());
    Some(format!("data:image/png;base64,{encoded}").into())
}

fn element_svg(element: &Value, files: &Value, index: usize) -> String {
    if !visible(element) {
        return String::new();
    }
    let x = number(element, "x");
    let y = number(element, "y");
    let width = number(element, "width");
    let height = number(element, "height");
    let center_x = x + width * 0.5;
    let center_y = y + height * 0.5;
    let transform = transform(element, center_x, center_y);
    let stroke = stroke_attributes(element);
    let opacity = opacity(element);
    let pattern_id = format!("fill-pattern-{index}");
    let fill = fill_value(element, Some(&pattern_id));
    match element["type"].as_str().unwrap_or("") {
        "stickynote" => {
            let radius = if element["roundness"].is_null() {
                0
            } else {
                10
            };
            let mut out = format!(
                r#"<g opacity="{opacity}"{transform}><rect x="{x}" y="{y}" width="{width}" height="{height}" rx="{radius}" fill="{fill}"/>"#
            );
            if let Some(date) = super::elements::note_date(element) {
                out.push_str(&format!(r#"<text x="{}" y="{}" text-anchor="end" font-family="Liberation Sans" font-size="12" fill="{}">{date}</text>"#,x+width-14.,y+height-14.,escape(&color(element,"strokeColor","#1e1e1e"))));
            }
            out + "</g>"
        }
        "rectangle" => {
            let radius = if element["roundness"].is_null() {
                0.0
            } else {
                width.abs().min(height.abs()) * 0.16
            };
            format!(
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"{}\" {} opacity=\"{}\"{}/>",
                x, y, width, height, radius, fill, stroke, opacity, transform
            )
        }
        "diamond" => {
            let points = [
                Point::new(center_x, y),
                Point::new(x + width, center_y),
                Point::new(center_x, y + height),
                Point::new(x, center_y),
            ];
            format!(
                "<polygon points=\"{}\" fill=\"{}\" {} opacity=\"{}\"{}/>",
                polyline_points(&points),
                fill,
                stroke,
                opacity,
                transform
            )
        }
        "ellipse" => format!(
            "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"{}\" {} opacity=\"{}\"{}/>",
            center_x,
            center_y,
            (width * 0.5).abs(),
            (height * 0.5).abs(),
            fill,
            stroke,
            opacity,
            transform
        ),
        "freedraw" => {
            let background = if super::elements::closed_path(element) {
                format!(
                    r#"<polygon points="{}" fill="{fill}" opacity="{opacity}"{transform}/>"#,
                    polyline_points(&linear_points(element))
                )
            } else {
                String::new()
            };
            let points: Vec<_> = super::freehand::outline(element)
                .into_iter()
                .map(|p| p + super::geometry::Point::new(x, y))
                .collect();
            format!(
                "{background}<path d=\"{}\" fill=\"{}\" opacity=\"{}\"{}/>",
                super::freehand::svg_path(&points),
                escape(&color(element, "strokeColor", "#1e1e1e")),
                opacity,
                transform
            )
        }
        "line" | "arrow" => {
            let points = render_linear_points(element);
            if points.len() < 2 {
                return String::new();
            }
            let inside = if super::elements::closed_path(element) {
                fill.as_str()
            } else {
                "none"
            };
            let mut out = format!(
                "<polyline points=\"{}\" fill=\"{inside}\" {} opacity=\"{}\"/>",
                polyline_points(&points),
                stroke,
                opacity
            );
            if element["type"] == "arrow" {
                let stroke_color = escape(&color(element, "strokeColor", "#1e1e1e"));
                let stroke_width = number(element, "strokeWidth").max(1.0);
                let end_kind =
                    normalized_arrowhead(element["endArrowhead"].as_str().or(Some("arrow")));
                let start_kind = normalized_arrowhead(element["startArrowhead"].as_str());
                if let Some(kind) = end_kind {
                    out.push_str(&arrowhead_shape(
                        kind,
                        points[points.len() - 1],
                        points[points.len() - 2],
                        &stroke_color,
                        stroke_width,
                        opacity,
                        super::arrowheads::size(element, kind, true),
                    ));
                }
                if let Some(kind) = start_kind {
                    out.push_str(&arrowhead_shape(
                        kind,
                        points[0],
                        points[1],
                        &stroke_color,
                        stroke_width,
                        opacity,
                        super::arrowheads::size(element, kind, false),
                    ));
                }
            }
            if transform.is_empty() {
                out
            } else {
                format!("<g{transform}>{out}</g>")
            }
        }
        "text" => text_svg(element),
        "image" => {
            let Some(data_url) = element["fileId"]
                .as_str()
                .and_then(|file_id| files.get(file_id))
                .and_then(|file| file["dataURL"].as_str())
                .and_then(|url| exported_image(url, &element["crop"]))
            else {
                return format!(
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" {} opacity=\"{}\"{}/>",
                    x, y, width, height, stroke, opacity, transform
                );
            };
            format!(
                "<image x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" href=\"{}\" preserveAspectRatio=\"none\" opacity=\"{}\"{}/>",
                x,
                y,
                width,
                height,
                escape(&data_url),
                opacity,
                transform
            )
        }
        "frame" | "magicframe" => {
            let name = element["name"].as_str().unwrap_or("Frame");
            format!(
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"#808080\" fill-opacity=\"0.07\" {} opacity=\"{}\"{}/><text x=\"{}\" y=\"{}\" font-family=\"Helvetica, Arial, sans-serif\" font-size=\"13\" fill=\"{}\">{}</text>",
                x,
                y,
                width,
                height,
                stroke,
                opacity,
                transform,
                x,
                y - 6.0,
                escape(&color(element, "strokeColor", "#1e1e1e")),
                escape(name)
            )
        }
        _ => String::new(),
    }
}

fn hatch_defs(elements: &[Value]) -> String {
    let mut defs = String::new();
    for (index, element) in elements.iter().enumerate() {
        if !visible(element)
            || !matches!(
                element["fillStyle"].as_str(),
                Some("hachure" | "cross-hatch")
            )
        {
            continue;
        }
        let color = escape(&color(element, "backgroundColor", "#1e1e1e"));
        let cross = element["fillStyle"].as_str() == Some("cross-hatch");
        let second = if cross {
            format!(
                "<line x1=\"0\" y1=\"0\" x2=\"8\" y2=\"0\" stroke=\"{color}\" stroke-width=\"1\"/>"
            )
        } else {
            String::new()
        };
        defs.push_str(&format!(
            "<pattern id=\"fill-pattern-{index}\" patternUnits=\"userSpaceOnUse\" width=\"8\" height=\"8\" patternTransform=\"rotate(45)\"><line x1=\"0\" y1=\"0\" x2=\"0\" y2=\"8\" stroke=\"{color}\" stroke-width=\"1\"/>{second}</pattern>"
        ));
    }
    defs
}

fn painted_bounds(element: &Value) -> super::geometry::Box2 {
    let mut b = bounds(element);
    if matches!(
        element["type"].as_str(),
        Some("line" | "arrow" | "freedraw")
    ) {
        for point in render_linear_points(element) {
            b = b.union(super::geometry::Box2::new(point, point));
        }
    }
    if element["type"] == "freedraw" {
        let origin = Point::new(number(element, "x"), number(element, "y"));
        for point in super::freehand::outline(element) {
            let point = point + origin;
            b = b.union(super::geometry::Box2::new(point, point));
        }
    }
    let angle = number(element, "angle");
    if angle.abs() <= f32::EPSILON {
        return b;
    }
    let center = Point::new(
        number(element, "x") + number(element, "width") * 0.5,
        number(element, "y") + number(element, "height") * 0.5,
    );
    let (sin, cos) = angle.sin_cos();
    [
        b.min,
        Point::new(b.max.x, b.min.y),
        b.max,
        Point::new(b.min.x, b.max.y),
    ]
    .into_iter()
    .map(|point| {
        let delta = point - center;
        let rotated =
            center + Point::new(delta.x * cos - delta.y * sin, delta.x * sin + delta.y * cos);
        super::geometry::Box2::new(rotated, rotated)
    })
    .reduce(super::geometry::Box2::union)
    .unwrap_or(b)
}

fn scene_box(elements: &[Value]) -> Option<super::geometry::Box2> {
    let frames: std::collections::HashMap<&str, &Value> = elements
        .iter()
        .filter(|element| {
            visible(element) && matches!(element["type"].as_str(), Some("frame" | "magicframe"))
        })
        .filter_map(|element| Some((element["id"].as_str()?, element)))
        .collect();
    elements
        .iter()
        .filter(|element| visible(element))
        .filter_map(|element| {
            let b = painted_bounds(element);
            let Some(frame) = element["frameId"].as_str().and_then(|id| frames.get(id)) else {
                return Some(b);
            };
            let clip = painted_bounds(frame);
            let min = Point::new(b.min.x.max(clip.min.x), b.min.y.max(clip.min.y));
            let max = Point::new(b.max.x.min(clip.max.x), b.max.y.min(clip.max.y));
            (min.x <= max.x && min.y <= max.y).then(|| super::geometry::Box2::new(min, max))
        })
        .reduce(super::geometry::Box2::union)
        .map(|b| b.expand(10.0))
}

pub fn svg(elements: &[Value], files: &Value, background: &str) -> String {
    let scene = scene_box(elements).unwrap_or_else(|| {
        super::geometry::Box2::new(Point::new(0.0, 0.0), Point::new(800.0, 600.0))
    });
    let width = scene.width().max(1.0);
    let height = scene.height().max(1.0);
    let frames: std::collections::HashMap<&str, usize> = elements
        .iter()
        .enumerate()
        .filter(|(_, element)| {
            visible(element) && matches!(element["type"].as_str(), Some("frame" | "magicframe"))
        })
        .filter_map(|(index, element)| Some((element["id"].as_str()?, index)))
        .collect();
    let mut defs = hatch_defs(elements);
    // Embed only faces used by this document, so the SVG remains portable.
    use base64::Engine;
    let mut embedded = std::collections::BTreeSet::new();
    let mut labels = std::collections::HashMap::new();
    for element in elements
        .iter()
        .filter(|e| visible(e) && e["type"] == "text")
    {
        let face = super::fonts::face(element);
        if let Some(id) = element["containerId"].as_str() {
            labels.entry(id).or_insert(element);
        }
        if embedded.insert(face.id) {
            let data = base64::engine::general_purpose::STANDARD.encode(face.bytes);
            defs.push_str(&format!("<style>@font-face{{font-family:'{}';src:url(data:font/ttf;base64,{data}) format('truetype');}}</style>", face.name));
        }
    }
    for (index, frame) in elements.iter().enumerate() {
        if !visible(frame) || !matches!(frame["type"].as_str(), Some("frame" | "magicframe")) {
            continue;
        }
        let b = bounds(frame);
        defs.push_str(&format!(
            "<clipPath id=\"frame-clip-{index}\" clipPathUnits=\"userSpaceOnUse\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"{}/></clipPath>",
            b.min.x,
            b.min.y,
            b.width(),
            b.height(),
            transform(frame, number(frame, "x") + number(frame, "width") * 0.5, number(frame, "y") + number(frame, "height") * 0.5),
        ));
    }
    let mut body = String::new();
    for (index, element) in elements.iter().enumerate() {
        let mut drawing = element_svg(element, files, index);
        if element["type"] == "arrow"
            && let Some(label) = element["id"].as_str().and_then(|id| labels.get(id))
        {
            // Clip the arrow itself, preserving transparency, frame clipping and other layers.
            let gap = painted_bounds(label).expand(ARROW_LABEL_PADDING);
            defs.push_str(&format!(
                r#"<clipPath id="label-{index}" clipPathUnits="userSpaceOnUse"><path clip-rule="evenodd" d="M{} {}H{}V{}H{}Z M{} {}V{}H{}V{}Z"/></clipPath>"#,
                scene.min.x, scene.min.y, scene.max.x, scene.max.y, scene.min.x,
                gap.min.x, gap.min.y, gap.max.y, gap.max.x, gap.min.y,
            ));
            drawing = format!(r#"<g clip-path="url(#label-{index})">{drawing}</g>"#);
        }
        if let Some(frame) = element["frameId"].as_str().and_then(|id| frames.get(id)) {
            body.push_str(&format!(
                "<g clip-path=\"url(#frame-clip-{frame})\">{drawing}</g>"
            ));
        } else {
            body.push_str(&drawing);
        }
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\"><defs>{}</defs><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/><g>{}</g></svg>",
        width.ceil() as u32,
        height.ceil() as u32,
        scene.min.x,
        scene.min.y,
        width,
        height,
        defs,
        scene.min.x,
        scene.min.y,
        width,
        height,
        escape(background),
        body
    )
}

pub fn png(
    elements: &[Value],
    files: &Value,
    background: &str,
    scale: f32,
) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let svg = svg(elements, files, background);
    let mut options = resvg::usvg::Options::default();
    // Drawings embed their images. Never resolve a drawing's href against the filesystem.
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    for face in super::fonts::FACES {
        options.fontdb_mut().load_font_data(face.bytes.to_vec());
    }
    options
        .fontdb_mut()
        .load_font_data(include_bytes!("../../assets/fonts/NotoSansArabic-Regular.ttf").to_vec());
    let tree = resvg::usvg::Tree::from_str(&svg, &options)
        .map_err(|error| format!("Cannot parse exported SVG: {error}"))?;
    let size = tree.size();
    let scale = scale
        .clamp(0.25, 4.0)
        .min(8192.0 / size.width().max(size.height()));
    let width = (size.width() * scale).ceil().clamp(1.0, 8192.0) as u32;
    let height = (size.height() * scale).ceil().clamp(1.0, 8192.0) as u32;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, height)
        .ok_or_else(|| "Cannot allocate the exported image.".to_owned())?;
    resvg::render(
        &tree,
        resvg::usvg::Transform::from_scale(
            width as f32 / size.width(),
            height as f32 / size.height(),
        ),
        &mut pixmap.as_mut(),
    );
    let mut out = Vec::new();
    // tiny-skia stores premultiplied color; PNG stores straight RGBA. Leaving
    // antialiased/translucent pixels premultiplied darkens pasted silhouettes.
    let mut rgba = pixmap.take();
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u32::from(pixel[3]);
        if alpha > 0 && alpha < 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(&rgba, width, height, image::ExtendedColorType::Rgba8)
        .map_err(|error| format!("Cannot encode exported PNG: {error}"))?;
    Ok(out)
}

pub fn tangent_angles_for_test(element: &Value) -> Option<(f32, f32)> {
    end_tangents(&render_linear_points(element))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn connector_label_clips_only_the_arrow_in_a_transparent_export() {
        let elements = [
            json!({"id":"a","type":"arrow","x":0,"y":10,"width":200,"height":0,
                "points":[[0,0],[200,0]],"strokeWidth":4,"strokeColor":"#ff0000"}),
            json!({"id":"t","type":"text","containerId":"a","x":80,"y":0,
                "width":40,"height":20,"text":"Hi","fontSize":16,"strokeColor":"#000000"}),
        ];
        let bytes = png(&elements, &json!({}), "transparent", 1.0).unwrap();
        let image = image::load_from_memory(&bytes).unwrap().to_rgba8();
        let y = image.height() / 2;
        let x = image.width() / 2;
        for sign in [-1, 1] {
            let at = |offset: i32| {
                image
                    .get_pixel(x.checked_add_signed(sign * offset).unwrap(), y)
                    .0
            };
            assert_eq!(at(23)[3], 0);
            assert_eq!(at(30), [255, 0, 0, 255]);
        }
    }

    #[test]
    fn translucent_png_keeps_its_color_on_a_transparent_background() {
        let elements = [
            json!({"id":"red","type":"rectangle","x":0,"y":0,"width":80,"height":60,
            "backgroundColor":"#ff0000","fillStyle":"solid","strokeColor":"#ff0000","strokeWidth":1,"opacity":50}),
        ];
        let bytes = png(&elements, &json!({}), "transparent", 1.0).unwrap();
        let image = image::load_from_memory(&bytes).unwrap().to_rgba8();
        let center = image.get_pixel(image.width() / 2, image.height() / 2).0;
        assert!(
            center[0] > 250 && center[1] < 2 && center[2] < 2,
            "{center:?}"
        );
        assert!((126..=129).contains(&center[3]), "{center:?}");
        assert_eq!(image.get_pixel(0, 0).0[3], 0);
    }

    fn red_corner_files() -> Value {
        use base64::Engine;
        let mut source = image::RgbaImage::new(40, 40);
        for (x, y, pixel) in source.enumerate_pixels_mut() {
            if x < 20 && y < 20 {
                *pixel = image::Rgba([255, 0, 0, 255]);
            }
        }
        let mut data = std::io::Cursor::new(Vec::new());
        source.write_to(&mut data, image::ImageFormat::Png).unwrap();
        let encoded = base64::engine::general_purpose::STANDARD.encode(data.into_inner());
        json!({"file":{"dataURL":format!("data:image/png;base64,{encoded}")}})
    }

    #[test]
    fn cropped_export_embeds_only_visible_pixels_and_renders_them() {
        let files = red_corner_files();
        let elements = [
            json!({"type":"image","fileId":"file","width":40,"height":40,
            "crop":{"naturalWidth":80,"naturalHeight":80,"x":10,"y":20,"width":30,"height":20}}),
        ];
        let output = svg(&elements, &files, "transparent");
        assert!(!output.contains(files["file"]["dataURL"].as_str().unwrap()));
        let (_, image) = output.split_once("href=\"").unwrap();
        let (href, _) = image.split_once('"').unwrap();
        let uri = crate::assets::data_image_uri(href).unwrap();
        let (bytes, _) = crate::assets::data_image(&uri).unwrap();
        let bitmap = image::load_from_memory(&bytes).unwrap().to_rgba8();
        assert_eq!(bitmap.dimensions(), (15, 10));
        assert!(bitmap.pixels().all(|pixel| pixel.0 == [255, 0, 0, 255]));

        let png_bytes = png(&elements, &files, "transparent", 1.0).unwrap();
        let rendered = image::load_from_memory(&png_bytes).unwrap().to_rgba8();
        let center = (rendered.width() / 2, rendered.height() / 2);
        assert_eq!(
            rendered.get_pixel(center.0 + 10, center.1 + 10).0,
            [255, 0, 0, 255]
        );

        use crate::excalidraw::embedded;
        assert!(embedded::read(output.as_bytes()).is_err());
        let scene = json!({"elements":elements,"files":files});
        let editable = embedded::svg(output, &scene).unwrap();
        assert_eq!(embedded::read(editable.as_bytes()).unwrap(), scene);
    }

    #[test]
    fn invalid_crop_or_unreadable_bitmap_never_exports_the_source() {
        let mut elements = [
            json!({"type":"image","fileId":"file","width":40,"height":40,
            "crop":{"naturalWidth":40,"naturalHeight":40,"x":0,"y":0,"width":20,"height":20}}),
        ];
        let broken = json!({"file":{"dataURL":"data:image/png;base64,AAAA"}});
        assert!(!svg(&elements, &broken, "transparent").contains("data:image"));
        let files = red_corner_files();
        elements[0]["crop"]["x"] = json!(40);
        assert!(!svg(&elements, &files, "transparent").contains("data:image"));
        elements[0]["crop"] = Value::Null;
        let original = files["file"]["dataURL"].as_str().unwrap();
        assert!(svg(&elements, &files, "transparent").contains(original));
        let path = json!({"file":{"dataURL":"local.png"}});
        assert!(!svg(&elements, &path, "transparent").contains("local.png"));
    }

    #[test]
    fn exported_image_mirrors_its_colored_corner_about_its_center() {
        let files = red_corner_files();
        for (scale, dx, dy) in [([-1, 1], 10, -10), ([1, -1], -10, 10), ([-1, -1], 10, 10)] {
            let elements = [
                json!({"id":"a","type":"image","fileId":"file","scale":scale,
                "x":100,"y":60,"width":40,"height":40,"opacity":100}),
            ];
            let bytes = png(&elements, &files, "transparent", 1.0).unwrap();
            let image = image::load_from_memory(&bytes).unwrap().to_rgba8();
            let (x, y) = (image.width() / 2, image.height() / 2);
            let pixel = image.get_pixel(
                x.checked_add_signed(dx).unwrap(),
                y.checked_add_signed(dy).unwrap(),
            );
            assert_eq!(pixel.0, [255, 0, 0, 255]);
            assert_eq!(image.get_pixel(x - 10, y - 10).0[3], 0);
        }
    }

    #[test]
    fn svg_export_contains_shapes_fill_patterns_arrows_text_frames_and_images() {
        let elements = vec![
            json!({"id":"rect","type":"rectangle","x":0,"y":0,"width":100,"height":80,"strokeColor":"#e03131","backgroundColor":"#ffc9c9","fillStyle":"cross-hatch","strokeWidth":2,"opacity":80,"roundness":{"type":3}}),
            json!({"id":"arrow","type":"arrow","x":100,"y":40,"width":100,"height":80,"points":[[0,0],[100,80]],"roundness":{"type":2},"endArrowhead":"triangle","strokeColor":"#1971c2","strokeWidth":2,"opacity":100}),
            json!({"id":"text","type":"text","x":10,"y":10,"width":80,"height":25,"text":"hello <world>","fontSize":20,"fontFamily":2,"textAlign":"left","strokeColor":"#1e1e1e","opacity":100}),
            json!({"id":"frame","type":"frame","x":-20,"y":-20,"width":250,"height":180,"name":"Board","strokeColor":"#1e1e1e","strokeWidth":1,"opacity":100}),
            json!({"id":"image","type":"image","x":20,"y":20,"width":10,"height":10,"fileId":"file","opacity":100}),
        ];
        let files = json!({"file":{"dataURL":"data:image/png;base64,AAAA"}});
        let svg = svg(&elements, &files, "#ffffff");
        assert!(svg.starts_with("<svg"));
        assert!(svg.contains("fill-pattern-0"));
        assert!(svg.contains("polygon"));
        assert!(svg.contains("hello &lt;world&gt;"));
        assert!(svg.contains(">Board</text>"));
        assert!(svg.contains("data:image/png;base64,AAAA"));
    }

    #[test]
    fn elbow_and_curved_exports_use_their_render_geometry() {
        let elbow = json!({"type":"arrow","x":0,"y":0,"points":[[0,0],[100,80]],"elbowed":true});
        let points = render_linear_points(&elbow);
        assert!(super::super::geometry::orthogonal(&points));
        let curved = json!({"type":"arrow","x":0,"y":0,"points":[[0,0],[50,80],[100,0]],"roundness":{"type":2},"endArrowhead":"arrow"});
        let (start, end) = tangent_angles_for_test(&curved).unwrap();
        assert!(start > 0.5);
        assert!(end < -0.5);
    }

    #[test]
    fn png_export_returns_real_png_bytes() {
        let elements = vec![
            json!({"type":"rectangle","x":0,"y":0,"width":40,"height":30,"strokeColor":"#1e1e1e","backgroundColor":"transparent","strokeWidth":2,"opacity":100}),
        ];
        let png = png(&elements, &Value::Null, "#ffffff", 1.0).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert!(png.len() > 100);
    }

    #[test]
    fn constant_pen_exports_visible_dots_segments_and_curves_without_pressure_variation() {
        for points in [
            json!([[0, 0]]),
            json!([[0, 0], [100, 0]]),
            json!([
                [0, 0],
                [30, -20],
                [65, -10],
                [100, 30],
                [140, 45],
                [180, 20],
                [220, -20],
                [270, -10],
                [305, 30]
            ]),
        ] {
            let mut element = json!({"type":"freedraw","x":0,"y":0,"width":305,"height":65,
                "points":points,"strokeColor":"#000000","strokeWidth":1,"opacity":100,
                "simulatePressure":false,"pressures":[0.1,0.9,0.2,0.8],
                "strokeOptions":{"variability":"constant","streamline":0.5}});
            let first = png(&[element.clone()], &Value::Null, "#ffffff", 2.0).unwrap();
            let pixels = image::load_from_memory(&first).unwrap().to_rgb8();
            assert!(
                pixels.pixels().filter(|p| p[0] < 100).count() > 8,
                "Constant stroke disappeared"
            );
            element["simulatePressure"] = json!(true);
            element["pressures"] = json!([]);
            assert_eq!(
                first,
                png(&[element.clone()], &Value::Null, "#ffffff", 2.0).unwrap(),
                "Constant strokes must ignore tablet pressure"
            );
            element["strokeOptions"]["variability"] = json!("variable");
            assert_ne!(
                first,
                png(&[element], &Value::Null, "#ffffff", 2.0).unwrap(),
                "Changing the mode must change the exported ink"
            );
        }
    }

    #[test]
    fn short_corner_arrowhead_export_stays_inside_the_final_segment() {
        let arrow = json!({"type":"arrow","x":0,"y":0,"width":200,"height":8,
            "points":[[0,0],[200,0],[200,8]],"roundness":null,"strokeWidth":1.5,
            "strokeColor":"#000000","startArrowhead":null,"endArrowhead":"arrow"});
        let pixels = image::load_from_memory(&png(&[arrow], &Value::Null, "#ffffff", 1.0).unwrap())
            .unwrap()
            .to_rgba8();
        // The horizontal shaft is at y=10 (the export margin). An oversized
        // head extends above it; the correctly sized head occupies the turn.
        assert!((202..219).all(|x| (0..9).all(|y| pixels.get_pixel(x, y)[0] > 200)));
        assert!((202..219).any(|x| (11..18).any(|y| pixels.get_pixel(x, y)[0] < 150)));
    }

    #[test]
    fn text_fonts_and_missing_opacity_match_the_canvas_and_render_in_png() {
        let mut text = json!({"type":"text","x":0,"y":0,"width":80,"height":30,"fontSize":20,"text":"Hello","strokeColor":"#000000"});
        for (family, expected) in [
            (2, "Liberation Sans"),
            (6, "Rustidian Rounded"),
            (3, "Rustidian Legacy Mono"),
            (8, "Rustidian Sketch Mono"),
            (5, "Rustidian Sketch"),
        ] {
            text["fontFamily"] = json!(family);
            let doc = svg(&[text.clone()], &Value::Null, "#ffffff");
            assert!(
                doc.contains(&format!("font-family=\"{expected}\"")),
                "{doc}"
            );
            assert!(doc.contains("opacity=\"1\""), "{doc}");
            let bytes = png(&[text.clone()], &Value::Null, "#ffffff", 1.0).unwrap();
            let pixels = image::load_from_memory(&bytes).unwrap().to_rgba8();
            assert!(
                pixels
                    .pixels()
                    .any(|pixel| pixel[0] < 180 && pixel[1] < 180 && pixel[2] < 180),
                "font family {family} produced no text pixels"
            );
        }
    }

    #[test]
    fn rotated_shapes_fit_in_svg_and_png() {
        let elements = vec![
            json!({"id":"shape","type":"rectangle","x":0,"y":0,"width":600,"height":20,"angle":std::f32::consts::FRAC_PI_2,"strokeColor":"#000000","opacity":100}),
        ];
        let scene = scene_box(&elements).unwrap();
        assert!(scene.height() > 600.0, "{scene:?}");
        assert!(scene.width() < 100.0, "{scene:?}");
        let bytes = png(&elements, &json!({}), "#ffffff", 1.0).unwrap();
        let image = image::load_from_memory(&bytes).unwrap();
        assert!(image.height() > 600);
        assert!(image.width() < 100);
    }

    #[test]
    fn rotated_arrowhead_shares_the_polylines_transform() {
        let elements = vec![
            json!({"id":"a","type":"arrow","x":0,"y":0,"width":100,"height":0,"angle":std::f32::consts::FRAC_PI_2,"points":[[0,0],[100,0]],"strokeColor":"#000000","opacity":100}),
        ];
        let doc = svg(&elements, &json!({}), "#ffffff");
        let start = doc.find("<g transform=\"rotate(").unwrap();
        let end = start + doc[start..].find("</g>").unwrap();
        let group = &doc[start..end];
        assert!(group.contains("<polyline"));
        assert!(group.contains("<path"));
    }

    #[test]
    fn frame_children_are_clipped_in_svg_and_png() {
        let elements = vec![
            json!({"id":"frame","type":"frame","x":0,"y":0,"width":100,"height":100,"opacity":100}),
            json!({"id":"child","type":"rectangle","x":80,"y":20,"width":60,"height":20,"frameId":"frame","strokeColor":"#ff0000","backgroundColor":"#ff0000","fillStyle":"solid","opacity":100}),
        ];
        let doc = svg(&elements, &json!({}), "#ffffff");
        assert!(doc.contains("<clipPath id=\"frame-clip-0\""));
        assert!(doc.contains("<g clip-path=\"url(#frame-clip-0)\">"));
        let scene = scene_box(&elements).unwrap();
        assert!((scene.width() - 120.0).abs() < 0.001);
        let bytes = png(&elements, &json!({}), "#ffffff", 1.0).unwrap();
        let pixels = image::load_from_memory(&bytes).unwrap().to_rgba8();
        let inside = pixels.get_pixel(100, 40).0;
        let outside = pixels.get_pixel(115, 40).0;
        assert!(
            inside[0] > 240 && inside[1] < 20 && inside[2] < 20,
            "{inside:?}"
        );
        assert!(
            outside[0] > 240 && outside[1] > 240 && outside[2] > 240,
            "{outside:?}"
        );
    }
}
