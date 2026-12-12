//! Local text and spreadsheet conversion. Only emit ordinary scene elements.
//! Unknown syntax must leave the document untouched and keep the input editable.
use super::*;
#[path = "charts.rs"]
mod charts;
#[path = "mermaid.rs"]
mod mermaid;

struct Preview {
    items: Vec<Value>,
    files: Value,
}
impl Preview {
    fn shapes(items: Vec<Value>) -> Self {
        Self {
            items,
            files: Value::Null,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Mermaid,
    Bar,
    Line,
    Radar,
}

pub(super) struct Source {
    kind: Kind,
    text: String,
    center: Pos2,
    preview: Option<Result<Preview, String>>,
    focus: bool,
    clipped: bool,
    replacing: Option<String>,
}

impl Source {
    pub fn new(kind: Kind, text: String, center: Pos2) -> Self {
        Self {
            kind,
            text,
            center,
            preview: None,
            focus: true,
            clipped: false,
            replacing: None,
        }
    }
    pub(super) fn edit_image(e: &Value) -> Option<Self> {
        if e["type"] != "image" || e["locked"] == true {
            return None;
        }
        let text = e["customData"]["mermaid"].as_str()?;
        if text.len() > 32_768 {
            return None;
        }
        let mut source = Self::new(Kind::Mermaid, text.to_owned(), bounds(e).center());
        source.replacing = Some(e["id"].as_str()?.to_owned());
        Some(source)
    }
    pub fn pasted(text: &str, center: Pos2) -> Option<Self> {
        if text.len() > 32_768 || !text.contains(['\n', '\r']) {
            return None;
        }
        charts::table(text)
            .ok()
            .map(|_| Self::new(Kind::Bar, text.to_owned(), center))
    }
}

fn label(ctx: &egui::Context, text: &str, center: Pos2) -> Value {
    styled_label(ctx, text, center, 5, 20)
}

fn styled_label(ctx: &egui::Context, text: &str, center: Pos2, family: i64, size: u32) -> Value {
    let mut label = new_element("text", center, Color32::from_gray(30), 2.);
    label["fontFamily"] = json!(family);
    label["fontSize"] = json!(size);
    label["lineHeight"] = json!(xfonts::line_height(family));
    label["text"] = json!(text);
    label["originalText"] = json!(text);
    label["textAlign"] = json!("center");
    update_text_metrics(ctx, &mut label);
    label["x"] = json!(center.x - number(&label, "width") / 2.);
    label["y"] = json!(center.y - number(&label, "height") / 2.);
    label
}

struct Node<'a> {
    title: &'a str,
    kind: &'static str,
    shape: mermaid_rs_renderer::NodeShape,
}
fn flow(ctx: &egui::Context, graph: &mermaid_rs_renderer::Graph) -> Result<Vec<Value>, String> {
    use mermaid_rs_renderer::{Direction, EdgeStyle, NodeShape};
    let horizontal = matches!(graph.direction, Direction::LeftRight | Direction::RightLeft);
    let sign = if matches!(graph.direction, Direction::RightLeft | Direction::BottomTop) {
        -1.
    } else {
        1.
    };
    let mut ordered: Vec<_> = graph.nodes.values().collect();
    ordered.sort_by_key(|n| graph.node_order.get(&n.id));
    let nodes: Vec<_> = ordered
        .iter()
        .map(|n| Node {
            title: &n.label,
            kind: match n.shape {
                NodeShape::Diamond => "diamond",
                NodeShape::Circle => "ellipse",
                _ => "rectangle",
            },
            shape: n.shape,
        })
        .collect();
    let index = |id: &str| {
        ordered
            .iter()
            .position(|n| n.id == id)
            .ok_or("Unknown flowchart node.")
    };
    let mut edges = Vec::new();
    for edge in &graph.edges {
        edges.push((index(&edge.from)?, index(&edge.to)?, edge));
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
    // Measure each label before laying out ranks. A long label should only
    // expand its own rank, and diamond labels need an inscribed rectangle.
    let sizes: Vec<_> = nodes
        .iter()
        .map(|n| {
            let text_width = number(&label(ctx, n.title, Pos2::ZERO), "width").ceil();
            match n.kind {
                "diamond" => {
                    let width = (text_width + 11.) * 2.;
                    egui::vec2(width, (width * 0.625).max(89.))
                }
                _ if n.shape == NodeShape::Stadium => egui::vec2(text_width + 55., 54.),
                "ellipse" => egui::vec2((text_width + 15.) * 1.5, 72.),
                _ => egui::vec2(text_width + 36., 54.),
            }
        })
        .collect();
    let mut spans = vec![0f32; nodes.len()];
    let mut lanes = spans.clone();
    for (&r, size) in rank.iter().zip(&sizes) {
        let (along, across) = if horizontal {
            (size.x, size.y)
        } else {
            (size.y, size.x)
        };
        spans[r] = spans[r].max(along);
        lanes[r] += across + 50.;
    }
    let mut positions = lanes.iter().map(|span| -span * 0.5).collect::<Vec<_>>();
    let mut starts = vec![0.; nodes.len()];
    for r in 1..starts.len() {
        let labelled = edges
            .iter()
            .any(|&(a, _, edge)| rank[a] + 1 == r && edge.label.is_some());
        starts[r] = starts[r - 1] + spans[r - 1] + if labelled { 104. } else { 70. };
    }
    for (i, n) in nodes.iter().enumerate() {
        let r = rank[i];
        let size = sizes[i];
        let step = if horizontal { size.y } else { size.x } + 50.;
        let lane = positions[r] + step * 0.5;
        positions[r] += step;
        let along = sign * (starts[r] + spans[r] * 0.5);
        let center = if horizontal {
            egui::pos2(along, lane)
        } else {
            egui::pos2(lane, along)
        };
        let mut shape = new_element(n.kind, center - size * 0.5, Color32::from_gray(30), 2.);
        shape["backgroundColor"] = json!("#ffffff");
        shape["roundness"] = if matches!(n.shape, NodeShape::Stadium | NodeShape::RoundRect) {
            json!({"type":3})
        } else {
            Value::Null
        };
        shape["width"] = json!(size.x);
        shape["height"] = json!(size.y);
        let mut text = label(ctx, n.title, center);
        text["containerId"] = shape["id"].clone();
        shape["boundElements"] = json!([{"id":text["id"],"type":"text"}]);
        out.push(shape);
        labels.push(text);
    }
    for (a, b, edge) in edges {
        let mut points = vec![];
        for (from, to) in [(a, b), (b, a)] {
            let start = bounds(&out[from]).center();
            let end = bounds(&out[to]).center();
            let toward = if horizontal && start.x != end.x {
                egui::pos2(end.x, start.y)
            } else if !horizontal && start.y != end.y {
                egui::pos2(start.x, end.y)
            } else {
                end
            };
            points.push(egui_point(
                xbinding::edge_anchor(&out[from], model_point(toward), 6.)
                    .ok_or("Cannot connect the shapes.")?,
            ));
        }
        let mut arrow = new_element("arrow", points[0], Color32::from_gray(30), 2.);
        if edge.arrow_start {
            arrow["startArrowhead"] = json!("arrow");
        }
        if !edge.arrow_end {
            arrow["endArrowhead"] = Value::Null;
        }
        match edge.style {
            EdgeStyle::Dotted => arrow["strokeStyle"] = json!("dotted"),
            EdgeStyle::Thick => arrow["strokeWidth"] = json!(4),
            EdgeStyle::Solid => {}
        }
        let (p, q) = (points[0], points[1]);
        if (p.x - q.x).abs() > 5. && (p.y - q.y).abs() > 5. {
            arrow["elbowed"] = json!(true);
            arrow["roundness"] = Value::Null;
            // Keep the two paths of a feedback loop away from each other.
            let fraction = if rank[a] > rank[b]
                || graph
                    .edges
                    .iter()
                    .any(|e| e.from == edge.to && e.to == edge.from)
            {
                0.25
            } else {
                0.65
            };
            let bend = p.lerp(q, fraction);
            let elbows = if horizontal {
                [egui::pos2(bend.x, p.y), egui::pos2(bend.x, q.y)]
            } else {
                [egui::pos2(p.x, bend.y), egui::pos2(q.x, bend.y)]
            };
            points.splice(1..1, elbows);
        }
        let end = points.len() - 1;
        for (i, j, key) in [(a, 0, "startBinding"), (b, end, "endBinding")] {
            arrow[key] = xbinding::binding_value(
                &out[i],
                model_point(points[j]),
                model_point(points[if j == 0 { 1 } else { end - 1 }]),
            )
            .ok_or("Cannot bind this arrow.")?;
            out[i]["boundElements"]
                .as_array_mut()
                .unwrap()
                .push(json!({"type":"arrow","id":arrow["id"]}));
        }
        if let Some(title) = &edge.label {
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
        let previous = source.kind;
        let mermaid = source.kind == Kind::Mermaid;
        if mermaid {
            ui.heading("Mermaid diagram");
            if source.replacing.is_some() {
                ui.label("Update this image in place. Its position and size stay the same.");
            } else {
                ui.label("Simple flowcharts and sequences insert editable shapes. Other diagrams insert an image with its source.");
            }
        } else {
            ui.heading("Insert chart");
            ui.label(
                "Paste labels and one or more value columns. The first row can contain headings.",
            );
            ui.horizontal(|ui| {
                for (kind, title, id) in [
                    (Kind::Bar, "Bar chart", "drawing-diagram:bar"),
                    (Kind::Line, "Line chart", "drawing-diagram:line"),
                    (Kind::Radar, "Radar chart", "drawing-diagram:radar"),
                ] {
                    let choice = ui.selectable_value(&mut source.kind, kind, title);
                    crate::ui_probe::record(ui.ctx(), id, choice.rect);
                }
            });
        }
        let input = egui::ScrollArea::vertical()
            .max_height(155.)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut source.text)
                        .desired_rows(7)
                        .desired_width(f32::INFINITY)
                        .hint_text(if mermaid {
                            "flowchart LR\nA[Draft] --> B{Ready}\nB --> C[Send]"
                        } else {
                            "Week\tVisits\nMon\t3\nTue\t6\nWed\t4"
                        }),
                )
            })
            .inner;
        if std::mem::take(&mut source.focus) {
            input.request_focus();
        }
        crate::ui_probe::record(ui.ctx(), "drawing-diagram:source", input.rect);
        if input.changed() || previous != source.kind || source.preview.is_none() {
            source.preview = Some(if source.text.len() > 32768 {
                Err("Use a smaller input.".to_owned())
            } else if mermaid {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    mermaid::convert(ui.ctx(), &source.text, source.replacing.is_some())
                })).unwrap_or_else(|_| Err("Could not render this diagram.".to_owned()))
            } else {
                charts::table(&source.text).and_then(|table| {
                    source.clipped = table.has_negative();
                    charts::chart(ui.ctx(), &table, source.kind).map(Preview::shapes)
                })
            });
        }
        let (tile, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 184.), Sense::hover());
        if let Some(Ok(Preview { items, files })) = &source.preview
            && let Some(area) = items.iter().map(bounds).reduce(|a, b| a.union(b))
        {
            let zoom = ((tile.width() - 24.) / area.width().max(1.))
                .min((tile.height() - 24.) / area.height().max(1.))
                .min(1.);
            let pan = tile.size() / 2. - area.center().to_vec2() * zoom;
            let preview = ExcalidrawViewState {
                zoom,
                pan,
                ..Default::default()
            };
            ui.painter().rect_filled(tile, 4., Color32::WHITE);
            ui.scope(|ui| {
                ui.set_clip_rect(tile.intersect(ui.clip_rect()));
                for item in items {
                    paint(ui, tile, &preview, item, files);
                }
            });
        } else if let Some(Err(error)) = &source.preview
            && !source.text.trim().is_empty()
        {
            ui.scope_builder(egui::UiBuilder::new().max_rect(tile), |ui| {
                ui.colored_label(ui.visuals().error_fg_color, error);
            });
        }
        if source.clipped && matches!(source.preview, Some(Ok(_))) {
            ui.label("Negative values are shown as zero.");
        }
        ui.horizontal(|ui| {
            let submit = ui.add_enabled(
                matches!(source.preview, Some(Ok(_))),
                egui::Button::new(if source.replacing.is_some() { "Update" } else { "Insert" }),
            );
            crate::ui_probe::record(ui.ctx(), "drawing-diagram:insert", submit.rect);
            insert = submit.clicked()
                || ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::Enter));
            plain = source.replacing.is_none() && ui.button("Insert as text").clicked();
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
    if insert && let Some(Ok(Preview { items, files })) = source.preview.take() {
        if let Some(id) = source.replacing {
            // Duplicate images can share the original file. Never replace
            // that file, or change the identifier used by attached arrows.
            let Some(index) = elements.iter().position(|e| {
                visible(e)
                    && e["id"] == id
                    && e["locked"] != true
                    && e["type"] == "image"
                    && e["customData"].is_object()
            }) else {
                return false;
            };
            let Some(file) = items.first().and_then(|e| e["fileId"].as_str()) else {
                return false;
            };
            if !drawing.data["files"].is_object()
                || drawing.data["files"].get(file).is_some()
                || files[file].is_null()
            {
                return false;
            }
            let before = snapshot(elements, drawing);
            elements[index]["customData"]["mermaid"] = json!(source.text);
            elements[index]["fileId"] = json!(file);
            drawing.data["files"][file] = files[file].clone();
            remember(state, before);
            return true;
        }
        interaction::choose_tool(state, Tool::Select);
        let inserted =
            insert_clipboard_elements(elements, drawing, state, items, files, source.center);
        // Generated objects use their own presentation. Selecting the entire
        // diagram on insertion must not set the next tool to its title style.
        if inserted {
            state.style_selection.clone_from(&state.selected);
        }
        return inserted;
    }
    if !cancel && !modal.should_close() {
        state.diagram = Some(source);
    }
    false
}
