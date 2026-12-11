//! Seeded Rough.js geometry shared by the native canvas and exported SVG/PNG.
//! Reference: Excalidraw's generateRoughOptions and shape generators.
use roughr::{
    Point2D, Srgba,
    core::{
        FillStyle, OpSetType, OpType, OptionsBuilder, RoughJsSeed, RoughMathRandom, RoughRandomness,
    },
    generator::Generator,
};
use serde_json::Value;
use std::fmt::Write;

fn number(element: &Value, key: &str, fallback: f64) -> f64 {
    element[key]
        .as_f64()
        .filter(|v| v.is_finite())
        .unwrap_or(fallback)
}

fn escaped(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn radius(size: f64, element: &Value) -> f64 {
    match element["roundness"]["type"].as_u64() {
        Some(1 | 2) => size * 0.25,
        Some(3) => (size * 0.25).min(number(&element["roundness"], "value", 32.0).max(0.0)),
        _ => 0.0,
    }
}

/// Paths use local element coordinates; the caller supplies position and rotation.
pub fn svg(element: &Value) -> Option<String> {
    let kind = element["type"].as_str()?;
    if !matches!(kind, "rectangle" | "diamond" | "ellipse") {
        return None;
    }
    let w = number(element, "width", 0.0);
    let h = number(element, "height", 0.0);
    if w <= 0.0 || h <= 0.0 || w.max(h) > 20_000.0 {
        return None;
    }
    let rounded = !element["roundness"].is_null() && kind != "ellipse";
    let roughness = number(element, "roughness", 1.0).clamp(0.0, 2.0);
    let adjusted = if (w.min(h) >= 20.0 && w.max(h) >= 50.0) || (rounded && w.min(h) >= 15.0) {
        roughness
    } else {
        roughness / if w.max(h) < 10.0 { 3.0 } else { 2.0 }
    };
    let width = number(element, "strokeWidth", 1.0).clamp(0.1, 100.0);
    let stroke_style = element["strokeStyle"].as_str().unwrap_or("solid");
    let stroke_width = width + if stroke_style == "solid" { 0.0 } else { 0.5 };
    let stroke = escaped(element["strokeColor"].as_str().unwrap_or("#1e1e1e"));
    let fill = element["backgroundColor"]
        .as_str()
        .filter(|v| *v != "transparent" && *v != "none" && !v.is_empty());
    let mut builder = OptionsBuilder::default();
    builder
        .randomness(RoughRandomness::new(
            RoughJsSeed::new(number(element, "seed", 1.0)),
            RoughMathRandom::new(1),
        ))
        .roughness(adjusted as f32)
        .bowing(1.0)
        .stroke_width(stroke_width as f32)
        .fill_weight((width / 2.0) as f32)
        .hachure_gap((width * 4.0) as f32)
        .preserve_vertices(rounded || roughness < 2.0)
        .disable_multi_stroke(stroke_style != "solid");
    if kind == "ellipse" {
        builder.curve_fitting(1.0);
    }
    if fill.is_some() {
        builder.fill(Srgba::new(0.0, 0.0, 0.0, 1.0)).fill_style(
            match element["fillStyle"].as_str() {
                Some("hachure") => FillStyle::Hachure,
                Some("cross-hatch") => FillStyle::CrossHatch,
                _ => FillStyle::Solid,
            },
        );
    }
    let options = Some(builder.build().ok()?);
    let generator = Generator::default();
    let drawing = match kind {
        "rectangle" if rounded => {
            let r = radius(w.min(h), element);
            generator.path::<f64>(format!("M {r} 0 L {} 0 Q {w} 0 {w} {r} L {w} {} Q {w} {h} {} {h} L {r} {h} Q 0 {h} 0 {} L 0 {r} Q 0 0 {r} 0", w-r,h-r,w-r,h-r), &options)
        }
        "rectangle" => generator.rectangle(0.0, 0.0, w, h, &options),
        "ellipse" => generator.ellipse(w / 2.0, h / 2.0, w, h, &options),
        "diamond" if rounded => {
            let a = radius(w / 2.0, element);
            let b = radius(h / 2.0, element);
            let x = w / 2.0;
            let y = h / 2.0;
            generator.path::<f64>(format!("M {} {b} L {} {} C {w} {y} {w} {y} {} {} L {} {} C {x} {h} {x} {h} {} {} L {a} {} C 0 {y} 0 {y} {a} {} L {} {b} C {x} 0 {x} 0 {} {b}",x+a,w-a,y-b,w-a,y+b,x+a,h-b,x-a,h-b,y+b,y-b,x-a,x+a),&options)
        }
        _ => generator.polygon(
            &[
                Point2D::new(w / 2.0, 0.0),
                Point2D::new(w, h / 2.0),
                Point2D::new(w / 2.0, h),
                Point2D::new(0.0, h / 2.0),
            ],
            &options,
        ),
    };
    let dash = match stroke_style {
        "dashed" => format!(" stroke-dasharray=\"8 {}\"", 8.0 + width),
        "dotted" => format!(" stroke-dasharray=\"1.5 {}\"", 6.0 + width),
        _ => String::new(),
    };
    let mut svg = String::new();
    for set in drawing.sets {
        let mut path = String::new();
        for op in set.ops {
            path.push(match op.op {
                OpType::Move => 'M',
                OpType::LineTo => 'L',
                OpType::BCurveTo => 'C',
            });
            for value in op.data {
                let _ = write!(path, "{value} ");
            }
        }
        match set.op_set_type {
            OpSetType::Path => {
                let _ = write!(
                    svg,
                    "<path d=\"{path}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{stroke_width}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"{dash}/>"
                );
            }
            OpSetType::FillPath => {
                let _ = write!(
                    svg,
                    "<path d=\"{path}\" fill=\"{}\" stroke=\"none\"/>",
                    escaped(fill.unwrap_or("none"))
                );
            }
            OpSetType::FillSketch => {
                let _ = write!(
                    svg,
                    "<path d=\"{path}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\"/>",
                    escaped(fill.unwrap_or("none")),
                    width / 2.0
                );
            }
        }
    }
    Some(svg)
}
