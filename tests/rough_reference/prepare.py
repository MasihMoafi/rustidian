"""Evaluate reference-algorithm corrections in a disposable copy of the pinned crate.

Run on the remote worker. The application dependency graph is unchanged.
Hachure/curve corrections port MIT-licensed Rough.js 4.6.4 and hachure-fill 0.5.2.
Copyright (c) 2019, 2023 Preet Shihn. See REFERENCE_LICENSE.
"""
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

manifest = Path(__file__).with_name("Cargo.toml").resolve()
metadata = json.loads(subprocess.check_output([
    "cargo", "+1.95.0", "metadata", "--format-version", "1", "--manifest-path", str(manifest)
]))
package = next(p for p in metadata["packages"] if p["name"] == "roughr-merman")
assert package["version"] == "0.12.4"
source = Path(package["manifest_path"]).parent
copy = Path(tempfile.mkdtemp(prefix="rustidian-renderer-reference-")) / "roughr"
shutil.copytree(source, copy)

def edit(relative, before, after):
    path = copy / relative
    text = path.read_text()
    assert before in text, (relative, before)
    path.write_text(text.replace(before, after))

scan = "src/filler/scan_line_hachure.rs"
edit(scan, "options: &Options,", "options: &mut Options,")
edit(scan, "    gap = f32::max(gap, 0.1);", """    gap = f32::max(gap, 0.1);
    let step = if options.roughness.unwrap_or(0.0) >= 1.0 && options.random() > 0.7 {
        gap
    } else { 1.0 };""")
edit(scan, "straight_hachure_lines(polygon_list, _c(gap))", "straight_hachure_lines(polygon_list, _c(gap), _c(step))")
edit(scan, "polygon_list: &mut [Vec<Point2D<F>>], gap: F)", "polygon_list: &mut [Vec<Point2D<F>>], gap: F, step: F)")
edit(scan, "    let mut y = edges.first().unwrap().ymin;", "    let mut y = edges.first().unwrap().ymin;\n    let mut iteration = F::zero();")
edit(scan, "        if active_edges.len() > 1 {", "        if active_edges.len() > 1 && (step != F::one() || iteration % gap == F::zero()) {")
edit(scan, "active_edges[..].chunks(2)", "active_edges[..].chunks_exact(2)")
edit(scan, "euclid::Point2D::new(ce.edge.x, y)", "euclid::Point2D::new((ce.edge.x + _c(0.5)).floor(), y)")
edit(scan, "euclid::Point2D::new(ne.edge.x, y)", "euclid::Point2D::new((ne.edge.x + _c(0.5)).floor(), y)")
edit(scan, "        y = y + gap;", "        y = y + step;\n        iteration = iteration + F::one();")
edit(scan, "(gap * ae.edge.islope)", "(step * ae.edge.islope)")
edit("src/filler/zig_zag_filler.rs", "as_mut_slice(), &o2)", "as_mut_slice(), &mut o2)")
# Current generator copies the options for the second hatch direction.
edit("src/filler/hatch_filler.rs", """        o.set_hachure_angle(o.hachure_angle.map(|a| a + 90.0));
        let set2 = self.hachure_filler.fill_polygons(polygon_list, o);""", """        let mut next = o.clone();
        next.set_hachure_angle(o.hachure_angle.map(|a| a + 90.0));
        let set2 = self.hachure_filler.fill_polygons(polygon_list, &mut next);""")
# Solid curve fills follow the actual cubic curve, not a flattened polygon.
path = copy / "src/generator.rs"
text = path.read_text()
start = text.index("        if options.fill.is_some() && points.len() >= 3 {", text.index("    pub fn curve<F>"))
end = text.index("\n        if options.stroke.is_some()", start)
text = text[:start] + """        if options.fill.is_some() && points.len() >= 3 {
            if options.fill_style == Some(FillStyle::Solid) {
                let mut fill_options = options.clone();
                fill_options.disable_multi_stroke = Some(true);
                fill_options.roughness = options.roughness.map(|value| if value == 0.0 { 0.0 } else { value + 0.8 });
                let mut fill = curve(points, &mut fill_options);
                fill.op_set_type = OpSetType::FillPath;
                fill.ops = fill.ops.into_iter().enumerate()
                    .filter(|(index, op)| *index == 0 || op.op != OpType::Move)
                    .map(|(_, op)| op).collect();
                paths.push(fill);
            } else if let Some(crv) = curve_to_bezier(points, _c(0.0)) {
                let poly_points = points_on_bezier_curves(&crv, _c(10.0),
                    Some((_c::<F>(1.0) + _c::<F>(options.roughness.unwrap_or(0.0))) / _c(2.0)));
                paths.push(pattern_fill_polygons(&mut vec![poly_points], &mut options));
            }
        }
""" + text[end:]
# Path generation consumes the outline random stream before generating fills.
start = text.index("    pub fn path<F>")
end = text.index("    pub fn path_from_segments<F>", start)
part = text[start:end]
part = part.replace("            if options.fill.is_some() {", "            let outline = svg_path(d.clone(), &mut options);\n            if options.fill.is_some() {", 1)
part = part.replace("                    paths.push(solid_fill_polygon(&sets, &mut options));", """                    if sets.len() == 1 {
                        let mut fill_options = options.clone();
                        fill_options.disable_multi_stroke = Some(true);
                        fill_options.roughness = options.roughness.map(|value| if value == 0.0 { 0.0 } else { value + 0.8 });
                        let mut fill = svg_path(d.clone(), &mut fill_options);
                        fill.op_set_type = OpSetType::FillPath;
                        fill.ops = fill.ops.into_iter().enumerate()
                            .filter(|(index, op)| *index == 0 || op.op != OpType::Move)
                            .map(|(_, op)| op).collect();
                        paths.push(fill);
                    } else { paths.push(solid_fill_polygon(&sets, &mut options)); }""")
part = part.replace("paths.push(svg_path(d, &mut options));", "paths.push(outline);")
text = text[:start] + part + text[end:]
path.write_text(text)
with manifest.open("a") as output:
    output.write('\n[patch.crates-io]\nroughr-merman = { path = ' + json.dumps(str(copy)) + ' }\n')
print("Prepared reference corrections in disposable Rust dependency")
