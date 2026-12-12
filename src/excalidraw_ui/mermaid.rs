//! Use the same offline Mermaid parser as notebook previews. Diagrams that
//! cannot be expressed as native shapes retain the source and an embedded PNG.
use super::*;
use mermaid_rs_renderer::{DiagramKind, EdgeStyle, Graph, NodeShape};

pub(super) fn convert(
    ctx: &egui::Context,
    source: &str,
    image_only: bool,
) -> Result<Preview, String> {
    if source.trim().is_empty() {
        return Err("Enter a Mermaid diagram.".into());
    }
    if source.lines().count() > 512 || source.lines().any(|s| s.len() > 4096) {
        return Err("Use a smaller diagram.".into());
    }
    let g = mermaid_rs_renderer::parse_mermaid_strict(source)
        .map_err(|e| e.to_string())?
        .graph;
    if g.nodes.len() > 128 || g.edges.len() > 256 || g.subgraphs.len() > 32 {
        return Err("Use at most 128 nodes, 256 connections and 32 subgraphs.".into());
    }
    let simple = !image_only && g.edges.iter().all(|edge| edge.from != edge.to);
    match g.kind {
        DiagramKind::Flowchart
            if simple
                && g.subgraphs.is_empty()
                && g.node_styles.is_empty()
                && g.class_defs.is_empty()
                && g.edge_styles.is_empty()
                && g.nodes.values().all(|n| {
                    matches!(
                        n.shape,
                        NodeShape::Rectangle
                            | NodeShape::RoundRect
                            | NodeShape::Stadium
                            | NodeShape::Diamond
                            | NodeShape::Circle
                    )
                }) =>
        {
            flow(ctx, &g).map(Preview::shapes)
        }
        DiagramKind::Sequence
            if simple
                && g.sequence_frames.is_empty()
                && g.sequence_notes.is_empty()
                && g.sequence_activations.is_empty()
                && g.sequence_boxes.is_empty() =>
        {
            sequence(ctx, &g).map(Preview::shapes)
        }
        DiagramKind::Pie
            if g.pie_slices.is_empty()
                || g.pie_slices
                    .iter()
                    .any(|s| !s.value.is_finite() || s.value < 0.)
                || !g.pie_slices.iter().any(|s| s.value > 0.) =>
        {
            Err("Include at least one positive slice and no negative slices.".into())
        }
        _ => embedded(source, &g),
    }
}

fn bound(out: &mut Vec<Value>, mut shape: Value, mut text: Value) {
    text["containerId"] = shape["id"].clone();
    shape["boundElements"] = json!([{"id":text["id"],"type":"text"}]);
    out.extend([shape, text]);
}

fn sequence(ctx: &egui::Context, g: &Graph) -> Result<Vec<Value>, String> {
    let names = &g.sequence_participants;
    if names.is_empty() {
        return Err("Add participants or messages.".into());
    }
    let mut xs = vec![];
    let mut sizes = vec![];
    let mut last_width = 0.;
    let mut x = 0.;
    for name in names {
        let node = g.nodes.get(name).ok_or("Unknown sequence participant.")?;
        let width = number(&label(ctx, &node.label, Pos2::ZERO), "width").ceil() + 32.;
        if !xs.is_empty() {
            x += (0.5 * (last_width + width) + 32.).max(150.);
        }
        xs.push(x);
        sizes.push(width);
        last_width = width;
    }
    let index = |name: &str| {
        names
            .iter()
            .position(|v| v == name)
            .ok_or("Unknown message recipient.")
    };
    let mut messages = vec![];
    let mut y = 56.5;
    for (i, edge) in g.edges.iter().enumerate() {
        let a = index(&edge.from)?;
        let b = index(&edge.to)?;
        let mut title = edge.label.clone().unwrap_or_default();
        if let Some(first) = g.sequence_autonumber {
            title = format!("{}. {title}", first.saturating_add(i));
        }
        let mut text = styled_label(ctx, &title, Pos2::ZERO, 5, 16);
        let space = number(&text, "width") + 40. - (xs[a] - xs[b]).abs();
        if space > 0. {
            for x in &mut xs[a.max(b)..] {
                *x += space;
            }
        }
        text["y"] = json!(y - number(&text, "height") * 0.5);
        messages.push((a, b, y, edge.style, text));
        y += 60.5;
    }
    let end = y - 30.5;
    let mut out = vec![];
    for top in [end, -50.] {
        for (i, name) in names.iter().enumerate() {
            let mut rect = new_element(
                "rectangle",
                egui::pos2(xs[i] - sizes[i] * 0.5, top),
                Color32::from_gray(30),
                2.,
            );
            rect["width"] = json!(sizes[i]);
            rect["height"] = json!(50);
            rect["roundness"] = Value::Null;
            let text = label(ctx, &g.nodes[name].label, egui::pos2(xs[i], top + 25.));
            bound(&mut out, rect, text);
        }
    }
    for &x in &xs {
        let start = egui::pos2(x, 0.);
        let mut line = new_element("line", start, Color32::from_gray(153), 1.);
        write_linear_points(&mut line, vec![start, egui::pos2(x, end)]);
        out.push(line);
    }
    for (a, b, y, style, mut text) in messages {
        let start = egui::pos2(xs[a], y);
        let mut arrow = new_element("arrow", start, Color32::from_gray(30), 2.);
        arrow["roundness"] = json!({"type":2});
        if style == EdgeStyle::Dotted {
            arrow["strokeStyle"] = json!("dotted");
        }
        write_linear_points(&mut arrow, vec![start, egui::pos2(xs[b], y)]);
        if text["text"] == "" {
            out.push(arrow);
        } else {
            text["x"] = json!((xs[a] + xs[b] - number(&text, "width")) / 2.);
            bound(&mut out, arrow, text);
        }
    }
    Ok(out)
}

fn embedded(source: &str, graph: &Graph) -> Result<Preview, String> {
    use base64::Engine;
    use resvg::usvg;
    let mut options = mermaid_rs_renderer::RenderOptions::mermaid_default();
    options.theme.font_family = "Inter".into();
    let layout = mermaid_rs_renderer::compute_layout(graph, &options.theme, &options.layout);
    let svg = mermaid_rs_renderer::render_svg(&layout, &options.theme, &options.layout);
    let mut opts = crate::svg_loader::svg_options();
    opts.image_href_resolver.resolve_string = Box::new(|_, _| None);
    opts.image_href_resolver.resolve_data = Box::new(|_, _, _| None);
    let tree = usvg::Tree::from_str(&svg, &opts).map_err(|err| err.to_string())?;
    let size = tree.size();
    let scale = (720. / size.width()).min(540. / size.height()).min(1.);
    // Mermaid can emit one isolated transparency layer per slice. Generate
    // a bounded two-density image once, independent of the canvas zoom.
    let width = (size.width() * scale * 2.).ceil().max(1.) as u32;
    let height = (size.height() * scale * 2.).ceil().max(1.) as u32;
    let mut pixels =
        resvg::tiny_skia::Pixmap::new(width, height).ok_or("Diagram image is too large.")?;
    resvg::render(
        &tree,
        usvg::Transform::from_scale(width as f32 / size.width(), height as f32 / size.height()),
        &mut pixels.as_mut(),
    );
    let png = pixels.encode_png().map_err(|e| e.to_string())?;
    let url = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    );
    let id = format!("diagram-{:016x}", fastrand::u64(..));
    let mut image = new_element("image", Pos2::ZERO, Color32::TRANSPARENT, 2.);
    image["width"] = json!(size.width() * scale);
    image["height"] = json!(size.height() * scale);
    image["strokeColor"] = json!("transparent");
    image["fileId"] = json!(id);
    image["status"] = json!("saved");
    image["customData"] = json!({"mermaid":source});
    let now = chrono::Utc::now().timestamp_millis();
    let files = json!({(id.clone()):{"id":id,"dataURL":url,"mimeType":"image/png","created":now,"lastRetrieved":now}});
    Ok(Preview {
        items: vec![image],
        files,
    })
}
