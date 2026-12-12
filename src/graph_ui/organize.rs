use super::{Action, Graph, Kind, theme, ui_probe};
use eframe::egui;
use std::{collections::HashMap, path::Path};

/// Compute against the complete vault. Hiding a neighbour must never make a
/// connected note look unlinked or remove a name collision.
#[derive(Default)]
pub(super) struct Review {
    qualified: HashMap<usize, String>,
    repeated: Vec<usize>,
    unlinked: Vec<usize>,
}

impl Review {
    pub fn new(graph: &Graph) -> Self {
        let mut names = HashMap::<String, Vec<usize>>::new();
        let mut connected = vec![false; graph.nodes.len()];
        for edge in &graph.edges {
            if graph.nodes[edge.from].kind == Kind::Note && graph.nodes[edge.to].kind == Kind::Note
            {
                connected[edge.from] = true;
                connected[edge.to] = true;
            }
        }
        let mut review = Self::default();
        for (i, node) in graph.nodes.iter().enumerate() {
            if node.kind == Kind::Note {
                names.entry(node.label.to_lowercase()).or_default().push(i);
                if !connected[i] {
                    review.unlinked.push(i);
                }
            }
        }
        for group in names.into_values().filter(|v| v.len() > 1) {
            for i in group {
                let node = &graph.nodes[i];
                let parent = node.path.parent().unwrap_or(Path::new(""));
                let folder = if parent.as_os_str().is_empty() {
                    "Vault root".into()
                } else {
                    parent.to_string_lossy()
                };
                review
                    .qualified
                    .insert(i, format!("{} · {folder}", node.label));
                review.repeated.push(i);
            }
        }
        review
            .repeated
            .sort_by_cached_key(|&i| graph.nodes[i].label.to_lowercase());
        review
    }

    pub fn label(&self, i: usize) -> Option<&str> {
        self.qualified.get(&i).map(String::as_str)
    }

    pub fn show(&self, ui: &mut egui::Ui, graph: &Graph, action: &mut Option<Action>) {
        ui.strong("Organize notes");
        ui.weak("Across the whole vault. Choose a note to open it or use its file menu.");
        for (title, items) in [
            ("Same title", &self.repeated),
            ("No links to other notes", &self.unlinked),
        ] {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(format!("{title} · {}", items.len())).strong());
            if items.is_empty() {
                ui.weak("None");
                continue;
            }
            ui.push_id(title, |ui| {
                let height = ui.spacing().interact_size.y;
                egui::ScrollArea::vertical().max_height(185.0).show_rows(
                    ui,
                    height,
                    items.len(),
                    |ui, range| {
                        for &index in &items[range] {
                            let node = &graph.nodes[index];
                            let path = &node.path;
                            ui.push_id(index, |ui| {
                                ui.horizontal(|ui| {
                                    let menu = ui
                                        .menu_button("•••", |ui| file_menu(ui, path, action));
                                    ui_probe::record(
                                        ui.ctx(),
                                        format!("organize-menu:{}", path.display()),
                                        menu.response.rect,
                                    );
                                    let row = ui
                                        .add(
                                            egui::Button::selectable(
                                                false,
                                                path.display().to_string(),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(path.display().to_string());
                                    ui_probe::record(
                                        ui.ctx(),
                                        format!("organize-note:{}", path.display()),
                                        row.rect,
                                    );
                                    if row.clicked() {
                                        *action = Some(Action::Open {
                                            path: path.clone(),
                                            kind: node.kind,
                                        });
                                    }
                                });
                            });
                        }
                    },
                );
            });
        }
    }
}

pub(super) fn file_menu(ui: &mut egui::Ui, path: &Path, action: &mut Option<Action>) {
    theme::menu_style(ui);
    ui.set_max_width(320.0);
    ui.label(egui::RichText::new(path.display().to_string()).weak());
    ui.separator();
    for (name, icon, label, request) in [
        (
            "open",
            theme::Icon::NewTab,
            "Open in new tab",
            Action::NewTab(path.to_owned()),
        ),
        (
            "move",
            theme::Icon::Files,
            "Move to…",
            Action::Move(path.to_owned()),
        ),
        (
            "rename",
            theme::Icon::Edit,
            "Rename…",
            Action::Rename(path.to_owned()),
        ),
        (
            "reveal",
            theme::Icon::OpenLink,
            "Show in file manager",
            Action::Reveal(path.to_owned()),
        ),
    ] {
        let item = theme::menu_item(ui, icon, label);
        ui_probe::record(
            ui.ctx(),
            format!("file-{name}:{}", path.display()),
            item.rect,
        );
        if item.clicked() {
            *action = Some(request);
            ui.close();
        }
    }
}
