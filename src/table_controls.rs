use super::*;

pub(super) const TOP_HEIGHT: f32 = 22.0;

pub(super) struct TitleEdit {
    pub table: usize,
    original: Option<String>,
    text: String,
    pub starting: bool,
}

impl TitleEdit {
    pub fn new(table: usize, current: &Option<String>) -> Self {
        Self {
            table,
            original: current.clone(),
            text: current.clone().unwrap_or_default(),
            starting: true,
        }
    }

    pub fn id(owner: egui::Id, table: usize) -> egui::Id {
        owner.with(("table-title", table))
    }

    pub fn text<'a>(draft: &'a Option<Self>, table: usize, model: &'a Table) -> Option<&'a str> {
        draft
            .as_ref()
            .filter(|d| d.table == table)
            .map(|d| d.text.as_str())
            .or(model.title.as_deref())
    }
}

fn title_font(ui: &egui::Ui) -> egui::FontId {
    egui::FontId::new(
        crate::theme::document_size(ui, 18.0),
        crate::theme::fonts::text("bold"),
    )
}

pub(super) fn title_height(ui: &egui::Ui, text: Option<&str>, width: f32) -> f32 {
    let Some(text) = text else { return 0.0 };
    let galley = ui.painter().layout(
        text.to_owned(),
        title_font(ui),
        ui.visuals().text_color(),
        (width - 17.0).max(1.0),
    );
    galley.size().y.max(crate::theme::document_size(ui, 23.4)) + 9.0
}

pub(super) struct TitleResponse {
    pub action: Option<Action>,
    pub focus_header: bool,
}

pub(super) fn title_field(
    ui: &mut egui::Ui,
    draft: &mut Option<TitleEdit>,
    owner: egui::Id,
    table: usize,
    model: &Table,
    rect: egui::Rect,
) -> TitleResponse {
    let id = TitleEdit::id(owner, table);
    let mut active = draft.take_if(|d| d.table == table);
    let mut text = active
        .as_mut()
        .map(|d| std::mem::take(&mut d.text))
        .unwrap_or_else(|| model.title.clone().unwrap_or_default());
    let starting = active.as_ref().is_some_and(|d| d.starting);
    if starting {
        ui.memory_mut(|m| m.request_focus(id));
        ui.scroll_to_rect(rect, None);
    }
    let focused = ui.memory(|m| m.has_focus(id));
    let cancel = focused && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    let finish = focused
        && ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, Key::Enter)
                || i.consume_key(egui::Modifiers::NONE, Key::Tab)
        });
    ui.painter().rect(
        rect,
        0,
        ui.visuals().window_fill,
        crate::theme::table_border(ui),
        egui::StrokeKind::Middle,
    );
    let inner = rect.shrink2(egui::vec2(8.0, 4.0));
    let response = ui.put(
        inner,
        TextEdit::multiline(&mut text)
            .id(id)
            .desired_rows(1)
            .desired_width(inner.width())
            .return_key(None)
            // Keep Escape and Tab in the field until the title handles them.
            .event_filter(egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                tab: true,
                escape: true,
            })
            .margin(0)
            .frame(egui::Frame::NONE)
            .font(title_font(ui))
            .hint_text("Table title")
            .align(egui::Align2::CENTER_CENTER),
    );
    crate::ui_probe::record(
        ui.ctx(),
        format!("edit-table-title:{table}"),
        rect.intersect(ui.clip_rect()),
    );
    if response.has_focus() && !finish && !cancel {
        ui.painter().rect_stroke(
            rect,
            0,
            egui::Stroke::new(1.0, crate::theme::accent(ui)),
            egui::StrokeKind::Inside,
        );
    }
    let original = active.map_or_else(|| model.title.clone(), |d| d.original);
    if response.changed() {
        text = text.replace(['\n', '\r'], " ");
    }
    let action = if cancel {
        (original != model.title).then(|| Action::SetTitle(original.clone()))
    } else if response.changed() || finish || response.lost_focus() {
        let title = (!text.trim().is_empty()).then(|| text.trim().to_owned());
        (title != model.title).then_some(Action::SetTitle(title))
    } else {
        None
    };
    if cancel || finish {
        response.surrender_focus();
        ui.ctx().request_repaint();
    } else if response.has_focus() {
        *draft = Some(TitleEdit {
            table,
            original,
            text,
            starting: false,
        });
    }
    TitleResponse {
        action,
        focus_header: cancel || finish,
    }
}

pub(super) fn title_menu(ui: &mut egui::Ui, has_title: bool) -> bool {
    let label = if has_title {
        "Edit table title"
    } else {
        "Add table title"
    };
    let button = ui.button(label);
    crate::ui_probe::record(ui.ctx(), format!("table-action:{label}"), button.rect);
    if button.clicked() {
        ui.close();
        return true;
    }
    false
}

/// A number changes only the row under the pointer. The active choice is highlighted.
pub(super) fn row_menu(ui: &mut egui::Ui, model: &Table, row: usize) -> Option<Action> {
    let total = model.alignments.len();
    if total < 2 {
        return None;
    }
    let current = model.row_columns(row);
    let mut choice = None;
    let mut numbers = |ui: &mut egui::Ui| {
        for n in 1..=total {
            let button = ui.add(
                egui::Button::selectable(current == n, n.to_string())
                    .min_size(egui::vec2(24., 22.)),
            );
            crate::ui_probe::record(ui.ctx(), format!("table-row-cells:{n}"), button.rect);
            let tip = if n == 1 {
                "One full-width cell".into()
            } else {
                format!("{n} cells in this row")
            };
            if button.on_hover_text(tip).clicked() {
                if current != n {
                    choice = Some(Action::SetRowColumns { row, columns: n });
                }
                ui.close();
            }
        }
    };
    if total <= 6 {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = crate::theme::space::XXS;
            ui.label("Cells in row");
            numbers(ui);
        });
    } else {
        ui.menu_button("Cells in row", |ui| {
            egui::ScrollArea::vertical()
                .max_height(240.0)
                .show(ui, &mut numbers);
        });
    }
    choice
}
