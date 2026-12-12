use euclid::default::Point2D;
use roughr::{
    core::{
        FillStyle, OpSetType, OpType, OptionsBuilder, RoughJsSeed, RoughMathRandom, RoughRandomness,
    },
    generator::Generator,
};
use serde_json::json;

fn main() {
    let generator = Generator::default();
    let mut result = Vec::new();
    for seed in [7, 1729, 41234] {
        for kind in ["line", "rectangle", "ellipse", "curve", "polygon", "path"] {
            for roughness in [0.0, 1.0, 2.0] {
                for fill in ["none", "solid", "hachure", "cross-hatch"] {
                    let mut builder = OptionsBuilder::default();
                    builder
                        .randomness(RoughRandomness::new(
                            RoughJsSeed::new(f64::from(seed)),
                            RoughMathRandom::new(9),
                        ))
                        .roughness(roughness)
                        .bowing(1.0)
                        .stroke_width(2.0)
                        .fill_weight(1.0)
                        .hachure_gap(8.0)
                        .preserve_vertices((kind == "curve" || kind == "path") || roughness < 2.0);
                    if kind == "ellipse" {
                        builder.curve_fitting(1.0);
                    }
                    if fill != "none" {
                        builder
                            .fill(palette::Srgba::new(0.5, 0.75, 1.0, 1.0))
                            .fill_style(match fill {
                                "solid" => FillStyle::Solid,
                                "cross-hatch" => FillStyle::CrossHatch,
                                _ => FillStyle::Hachure,
                            });
                    }
                    let options = Some(builder.build().unwrap());
                    let points = vec![
                        Point2D::new(10.0, 20.0),
                        Point2D::new(90.0, 120.0),
                        Point2D::new(170.0, 35.0),
                        Point2D::new(240.0, 90.0),
                    ];
                    let drawing = match kind {
                        "line" => generator.line::<f64>(10.0, 20.0, 240.0, 90.0, &options),
                        "rectangle" => {
                            generator.rectangle::<f64>(10.0, 20.0, 230.0, 140.0, &options)
                        }
                        "ellipse" => generator.ellipse::<f64>(125.0, 90.0, 230.0, 140.0, &options),
                        "curve" => generator.curve::<f64>(&points, &options),
                        "path" => generator.path::<f64>("M 32 0 L 198 0 Q 230 0, 230 32 L 230 108 Q 230 140, 198 140 L 32 140 Q 0 140, 0 108 L 0 32 Q 0 0, 32 0".into(), &options),
                        _ => generator.polygon::<f64>(&points, &options),
                    };
                    let sets: Vec<_> = drawing.sets.iter().map(|set| json!({"type":match set.op_set_type {
                    OpSetType::Path => "path", OpSetType::FillPath => "fillPath", OpSetType::FillSketch => "fillSketch"
                },"ops":set.ops.iter().map(|op|json!({"op":match op.op {OpType::Move=>"move",OpType::LineTo=>"lineTo",OpType::BCurveTo=>"bcurveTo"},"data":op.data})).collect::<Vec<_>>()})).collect();
                    result.push(
                        json!({"case":format!("{seed}-{kind}-{roughness}-{fill}"),"sets":sets}),
                    );
                }
            }
        }
    }
    println!("{}", serde_json::to_string(&result).unwrap());
}
