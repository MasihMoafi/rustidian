use super::elements::{bounds, linear_points, normalized_arrowhead, number, visible};
use super::geometry::{Point, catmull_rom, elbow_route, end_tangents};
use serde_json::Value;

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
    (number(element, "opacity") / 100.0).clamp(0.0, 1.0)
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
        catmull_rom(&control, 8)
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
) -> String {
    let direction = tip - incoming;
    if direction.length_sq() <= f32::EPSILON {
        return String::new();
    }
    let angle = direction.y.atan2(direction.x).to_degrees();
    let size = (10.0 + width * 2.0).max(12.0);
    let half = size * 0.42;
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
            -size * 0.45,
            size * 0.24
        ),
        "circle_outline" => format!(
            "<circle cx=\"{}\" cy=\"0\" r=\"{}\" fill=\"none\" {} {transform}/>",
            -size * 0.45,
            size * 0.24,
            style
        ),
        "triangle" => format!(
            "<polygon points=\"0,0 {},{} {},{}\" fill=\"{stroke}\" stroke=\"none\" {transform}/>",
            -size, -half, -size, half
        ),
        "triangle_outline" => format!(
            "<polygon points=\"0,0 {},{} {},{}\" fill=\"none\" {} {transform}/>",
            -size, -half, -size, half, style
        ),
        "diamond" => format!(
            "<polygon points=\"0,0 {},{} {},0 {},{}\" fill=\"{stroke}\" stroke=\"none\" {transform}/>",
            -size * 0.55,
            -size * 0.32,
            -size * 1.1,
            -size * 0.55,
            size * 0.32
        ),
        "diamond_outline" => format!(
            "<polygon points=\"0,0 {},{} {},0 {},{}\" fill=\"none\" {} {transform}/>",
            -size * 0.55,
            -size * 0.32,
            -size * 1.1,
            -size * 0.55,
            size * 0.32,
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
            -size, -half, -size, half, style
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
    let family = match element["fontFamily"].as_i64() {
        Some(3) => "Cascadia Code, monospace",
        Some(2) => "Helvetica, Arial, sans-serif",
        _ => "Excalifont, cursive",
    };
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
        "line" | "arrow" | "freedraw" => {
            let points = render_linear_points(element);
            if points.len() < 2 {
                return String::new();
            }
            let mut out = format!(
                "<polyline points=\"{}\" fill=\"none\" {} opacity=\"{}\"{}/>",
                polyline_points(&points),
                stroke,
                opacity,
                transform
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
                    ));
                }
            }
            out
        }
        "text" => text_svg(element),
        "image" => {
            let Some(data_url) = element["fileId"]
                .as_str()
                .and_then(|file_id| files.get(file_id))
                .and_then(|file| file["dataURL"].as_str())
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
                escape(data_url),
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

fn scene_box(elements: &[Value]) -> Option<super::geometry::Box2> {
    elements
        .iter()
        .filter(|element| visible(element))
        .map(bounds)
        .reduce(super::geometry::Box2::union)
        .map(|b| b.expand(24.0))
}

pub fn svg(elements: &[Value], files: &Value, background: &str) -> String {
    let scene = scene_box(elements).unwrap_or_else(|| {
        super::geometry::Box2::new(Point::new(0.0, 0.0), Point::new(800.0, 600.0))
    });
    let width = scene.width().max(1.0);
    let height = scene.height().max(1.0);
    let mut body = String::new();
    for (index, element) in elements.iter().enumerate() {
        body.push_str(&element_svg(element, files, index));
    }
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\"><defs>{}</defs><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/><g>{}</g></svg>",
        width.ceil() as u32,
        height.ceil() as u32,
        scene.min.x,
        scene.min.y,
        width,
        height,
        hatch_defs(elements),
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
    let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default())
        .map_err(|error| format!("Cannot parse exported SVG: {error}"))?;
    let size = tree.size();
    let scale = scale.clamp(0.25, 4.0);
    let width = (size.width() * scale).ceil().max(1.0).min(8192.0) as u32;
    let height = (size.height() * scale).ceil().max(1.0).min(8192.0) as u32;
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
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(
            pixmap.data(),
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )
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
}
