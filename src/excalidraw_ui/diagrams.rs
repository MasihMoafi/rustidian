//! Local text and spreadsheet conversion. Only emit ordinary scene elements.
//! Unknown syntax must leave the document untouched and keep the input editable.
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Mermaid,
    Bar,
    Line,
}

pub(super) struct Source {
    kind: Kind,
    text: String,
    center: Pos2,
    error: Option<String>,
    focus: bool,
}

impl Source {
    pub fn new(kind: Kind, text: String, center: Pos2) -> Self {
        Self {
            kind,
            text,
            center,
            error: None,
            focus: true,
        }
    }
    pub fn pasted(text: &str, center: Pos2) -> Option<Self> {
        if text.len() > 32_768 || !text.contains('\t') || !text.contains('\n') {
            return None;
        }
        table(text)
            .ok()
            .map(|_| Self::new(Kind::Bar, text.to_owned(), center))
    }
}

fn label(ctx: &egui::Context, text: &str, center: Pos2) -> Value {
    let mut label = new_element("text", center, Color32::from_gray(30), 2.);
    label["text"] = json!(text);
    label["originalText"] = json!(text);
    label["textAlign"] = json!("center");
    update_text_metrics(ctx, &mut label);
    label["x"] = json!(center.x - number(&label, "width") / 2.);
    label["y"] = json!(center.y - number(&label, "height") / 2.);
    label
}

struct Table<'a> {
    header: Option<&'a str>,
    rows: Vec<(&'a str, f32)>,
}
fn table(text: &str) -> Result<Table<'_>, String> {
    let mut rows = Vec::new();
    let mut header = None;
    let separator = if text.contains('\t') { '\t' } else { ',' };
    for (i, line) in text.lines().filter(|l| !l.trim().is_empty()).enumerate() {
        let (key, value) = line
            .split_once(separator)
            .ok_or("Use two columns separated by tabs or commas.")?;
        if value.contains(separator) || key.trim().is_empty() {
            return Err(format!("Check the two columns in row {}.", i + 1));
        }
        let value = value.trim();
        match value.parse::<f32>() {
            Ok(n) if n.is_finite() && n.abs() <= 1e15 => rows.push((key.trim(), n)),
            Err(_) if i == 0 && !value.is_empty() => header = Some(value),
            _ => return Err(format!("Row {} needs a finite number.", i + 1)),
        }
        if rows.len() > 200 {
            return Err("Use up to 200 rows per chart.".into());
        }
    }
    if rows.len() < 2 {
        return Err("Provide at least two rows of data.".into());
    }
    Ok(Table { header, rows })
}

fn chart(ctx: &egui::Context, text: &str, kind: Kind) -> Result<Vec<Value>, String> {
    let table = table(text)?;
    let min = table.rows.iter().map(|(_, n)| *n).fold(0., f32::min);
    let max = table.rows.iter().map(|(_, n)| *n).fold(0., f32::max);
    if min == max {
        return Err("Include at least one nonzero value.".into());
    }
    let height = if kind == Kind::Bar { 304. } else { 320. };
    let slot = table
        .rows
        .iter()
        .map(|(key, _)| number(&label(ctx, key, Pos2::ZERO), "width") + 14.)
        .fold(58., f32::max);
    let width = slot * table.rows.len() as f32;
    let y = |v: f32| height * ((max - v) / (max - min));
    let zero = y(0.);
    let mut out = vec![];
    if let Some(title) = table.header {
        out.push(label(ctx, title, egui::pos2(width / 2., -38.)));
    }
    for v in [min, max] {
        let mut tick = label(ctx, &v.to_string(), egui::pos2(-24., y(v)));
        tick["x"] = json!(-number(&tick, "width") - 12.);
        out.push(tick);
    }
    for points in [
        vec![Pos2::ZERO, egui::pos2(0., height)],
        vec![egui::pos2(0., zero), egui::pos2(width, zero)],
    ] {
        let mut axis = new_element("line", points[0], Color32::from_gray(30), 1.);
        write_linear_points(&mut axis, points);
        out.push(axis);
    }
    let mut line = vec![];
    for (i, (key, value)) in table.rows.iter().enumerate() {
        let x = slot * (i as f32 + 0.5);
        let top = y(*value);
        let mut mark = if kind == Kind::Bar {
            let mut bar = new_element(
                "rectangle",
                egui::pos2(x - 22., zero.min(top)),
                Color32::from_gray(30),
                1.,
            );
            bar["width"] = json!(44);
            bar["height"] = json!((zero - top).abs().max(0.01));
            bar["roundness"] = Value::Null;
            bar["fillStyle"] = json!("hachure");
            bar
        } else {
            line.push(egui::pos2(x, top));
            let mut dot = new_element(
                "ellipse",
                egui::pos2(x - 4., top - 4.),
                Color32::from_gray(30),
                1.,
            );
            dot["width"] = json!(8);
            dot["height"] = json!(8);
            dot
        };
        mark["backgroundColor"] = json!("#74c0fc");
        out.push(mark);
        out.push(label(ctx, key, egui::pos2(x, height + 28.)));
    }
    if kind == Kind::Line {
        let mut path = new_element("line", line[0], Color32::from_rgb(25, 113, 194), 2.);
        write_linear_points(&mut path, line);
        out.push(path);
    }
    let group = format!("chart-{:016x}", fastrand::u64(..));
    for e in &mut out {
        e["groupIds"] = json!([group]);
    }
    Ok(out)
}

struct Node<'a> {
    id: &'a str,
    title: &'a str,
    kind: &'static str,
}
fn node<'a>(nodes: &mut Vec<Node<'a>>, source: &'a str) -> Result<usize, String> {
    let source = source.trim();
    let split = source
        .find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '-')))
        .unwrap_or(source.len());
    let (id, body) = source.split_at(split);
    if id.is_empty() {
        return Err("Expected a node identifier.".to_owned());
    }
    let (kind, title) = if body.trim().is_empty() {
        ("rectangle", id)
    } else {
        [
            ('[', ']', "rectangle"),
            ('{', '}', "diamond"),
            ('(', ')', "ellipse"),
        ]
        .into_iter()
        .find_map(|(a, b, kind)| {
            let title = body
                .trim()
                .strip_prefix(a)?
                .strip_suffix(b)?
                .trim()
                .trim_matches('"');
            if title.contains(['[', ']', '(', ')', '{', '}']) || title.is_empty() {
                return None;
            }
            Some((kind, title))
        })
        .ok_or_else(|| format!("Unsupported node near {source}."))?
    };
    let next = Node { id, title, kind };
    if let Some(i) = nodes.iter().position(|n| n.id == id) {
        if !body.trim().is_empty() {
            nodes[i] = next;
        }
        return Ok(i);
    }
    nodes.push(next);
    Ok(nodes.len() - 1)
}

fn flow(ctx: &egui::Context, text: &str) -> Result<Vec<Value>, String> {
    let mut lines = text
        .split([';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with("%%"));
    let head = lines
        .next()
        .unwrap_or("")
        .split_whitespace()
        .collect::<Vec<_>>();
    let [
        "graph" | "flowchart",
        dir @ ("LR" | "RL" | "TB" | "TD" | "BT"),
    ] = head.as_slice()
    else {
        return Err("Start with flowchart LR or flowchart TD.".into());
    };
    let horizontal = matches!(*dir, "LR" | "RL");
    let sign = if matches!(*dir, "RL" | "BT") { -1. } else { 1. };
    let mut nodes = vec![];
    let mut edges = vec![];
    for line in lines {
        let mut chain = line.split("-->");
        let mut a = node(&mut nodes, chain.next().unwrap_or(""))?;
        for next in chain {
            let (edge_title, next) = if let Some(source) = next.trim().strip_prefix('|') {
                let (title, node) = source
                    .split_once('|')
                    .ok_or("Close the connection label with |.")?;
                (Some(title.trim()), node)
            } else {
                (None, next)
            };
            let b = node(&mut nodes, next)?;
            if a == b {
                return Err("Self connections need manual routing.".into());
            }
            edges.push((a, b, edge_title));
            a = b;
            if edges.len() > 256 {
                return Err("Use up to 256 connections.".into());
            }
        }
        if nodes.len() > 128 {
            return Err("Use up to 128 nodes.".into());
        }
    }
    if nodes.is_empty() {
        return Err("Enter a flowchart first.".into());
    }
    // Place siblings in the same column. Back edges use the existing ranks.
    let mut rank = vec![0usize; nodes.len()];
    let mut placed = vec![false; nodes.len()];
    for _ in 0..nodes.len() {
        let i = (0..nodes.len())
            .find(|&i| !placed[i] && edges.iter().all(|&(a, b, _)| b != i || placed[a]))
            .or_else(|| placed.iter().position(|p| !*p))
            .unwrap();
        placed[i] = true;
        for &(a, b, _) in &edges {
            if a == i && !placed[b] {
                rank[b] = rank[b].max(rank[i] + 1);
            }
        }
    }
    let mut out = Vec::new();
    let mut labels = Vec::new();
    let mut positions = vec![0; nodes.len()];
    let width = nodes
        .iter()
        .map(|n| number(&label(ctx, n.title, Pos2::ZERO), "width") * 2. + 40.)
        .fold(160., f32::max);
    for (i, n) in nodes.iter().enumerate() {
        let r = rank[i];
        let lane = positions[r] as f32
            - (rank.iter().filter(|&&other| other == r).count() - 1) as f32 / 2.;
        positions[r] += 1;
        let along = sign * r as f32;
        let center = if horizontal {
            egui::pos2(along * (width + 100.), lane * 180.)
        } else {
            egui::pos2(lane * (width + 100.), along * 180.)
        };
        let size = egui::vec2(width, if n.kind == "diamond" { 100. } else { 80. });
        let mut shape = new_element(n.kind, center - size * 0.5, Color32::from_gray(30), 2.);
        shape["width"] = json!(size.x);
        shape["height"] = json!(size.y);
        let mut text = label(ctx, n.title, center);
        text["containerId"] = shape["id"].clone();
        shape["boundElements"] = json!([{"id":text["id"],"type":"text"}]);
        out.push(shape);
        labels.push(text);
    }
    for (a, b, edge_title) in edges {
        let mut points = vec![];
        for (from, to) in [(a, b), (b, a)] {
            points.push(egui_point(
                xbinding::edge_anchor(&out[from], xbinding::box_center(&out[to]), 6.)
                    .ok_or("Cannot connect the shapes.")?,
            ));
        }
        let mut arrow = new_element("arrow", points[0], Color32::from_gray(30), 2.);
        for (i, j, key) in [(a, 0, "startBinding"), (b, 1, "endBinding")] {
            arrow[key] = xbinding::binding_value(
                &out[i],
                model_point(points[j]),
                model_point(points[1 - j]),
            )
            .ok_or("Cannot bind this arrow.")?;
            out[i]["boundElements"]
                .as_array_mut()
                .unwrap()
                .push(json!({"type":"arrow","id":arrow["id"]}));
        }
        if let Some(title) = edge_title {
            let mut text = label(ctx, title, points[0].lerp(points[1], 0.5));
            text["containerId"] = arrow["id"].clone();
            arrow["boundElements"] = json!([{"id":text["id"],"type":"text"}]);
            labels.push(text);
        }
        write_linear_points(&mut arrow, points);
        out.push(arrow);
    }
    out.extend(labels);
    sync_container_texts(ctx, &mut out, &[]);
    Ok(out)
}

pub(super) fn show(
    ui: &egui::Ui,
    elements: &mut Vec<Value>,
    drawing: &mut Drawing,
    state: &mut ExcalidrawViewState,
) -> bool {
    let Some(mut source) = state.diagram.take() else {
        return false;
    };
    if state.view_mode {
        return false;
    }
    let mut insert = false;
    let mut plain = false;
    let mut cancel = false;
    let modal = egui::Modal::new(ui.scope_id().with("drawing-diagram")).show(ui.ctx(), |ui| {
        ui.set_width(420.);
        let mermaid = source.kind == Kind::Mermaid;
        if mermaid {
            ui.heading("Mermaid flowchart");
            ui.label("Use named boxes [ ], diamonds { } or ellipses ( ). Connect them with -->.");
        } else {
            ui.heading("Insert chart");
            ui.label(
                "Paste two columns with labels and values. The first row can contain headings.",
            );
            ui.horizontal(|ui| {
                ui.selectable_value(&mut source.kind, Kind::Bar, "Bar chart");
                ui.selectable_value(&mut source.kind, Kind::Line, "Line chart");
            });
        }
        let input = ui.add(
            egui::TextEdit::multiline(&mut source.text)
                .desired_rows(7)
                .desired_width(f32::INFINITY)
                .hint_text(if mermaid {
                    "flowchart LR\nA[Draft] --> B{Ready}\nB --> C[Send]"
                } else {
                    "Week\tVisits\nMon\t3\nTue\t6\nWed\t4"
                }),
        );
        if std::mem::take(&mut source.focus) {
            input.request_focus();
        }
        crate::ui_probe::record(ui.ctx(), "drawing-diagram:source", input.rect);
        if let Some(error) = &source.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        ui.horizontal(|ui| {
            let submit = ui.button("Insert");
            crate::ui_probe::record(ui.ctx(), "drawing-diagram:insert", submit.rect);
            insert = submit.clicked()
                || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
            plain = ui.button("Insert as text").clicked();
            cancel = ui.button("Cancel").clicked();
        });
    });
    if plain {
        return insert_pasted_text(
            ui.ctx(),
            elements,
            drawing,
            state,
            &source.text,
            source.center,
            Color32::from_gray(30),
        );
    }
    if insert {
        let result = if source.text.len() > 32768 {
            Err("Use a smaller input.".to_owned())
        } else if source.kind == Kind::Mermaid {
            flow(ui.ctx(), &source.text)
        } else {
            chart(ui.ctx(), &source.text, source.kind)
        };
        match result {
            Ok(items) => {
                interaction::choose_tool(state, Tool::Select);
                return insert_clipboard_elements(
                    elements,
                    drawing,
                    state,
                    items,
                    Value::Null,
                    source.center,
                );
            }
            Err(error) => source.error = Some(error),
        }
    }
    if !cancel && !modal.should_close() {
        state.diagram = Some(source);
    }
    false
}
