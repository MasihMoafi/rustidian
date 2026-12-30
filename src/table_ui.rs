use eframe::egui::{
    self, Key, TextEdit,
    text::{CCursor, CCursorRange},
    widgets::text_edit::TextEditState,
};
use rustidian::{
    tab::Tab,
    tables::{Action, CellDraft, Table},
};
use std::{collections::HashMap, ops::Range};

#[path = "table_controls.rs"]
mod controls;
use controls::{TOP_HEIGHT, TitleEdit};

type CellKey = (usize, usize, usize);
const EDGE_SIZE: f32 = 14.0;

struct Cell {
    text: String,
    presentation: crate::preview::TableCell,
}

struct TableView {
    model: Table,
    cells: Vec<Vec<Cell>>,
}

struct Draft {
    key: CellKey,
    cell: CellDraft,
}

struct LinkCell {
    key: CellKey,
    target: String,
    rect: egui::Rect,
    layer: egui::LayerId,
}

struct LinkPress {
    key: CellKey,
    origin: egui::Pos2,
    moved: bool,
    double: bool,
}

struct PendingLink {
    key: CellKey,
    target: String,
    position: egui::Pos2,
    deadline: f64,
}

/// A rectangular cell range, chosen by dragging, Shift+click or a row/column handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Selection {
    table: usize,
    anchor: (usize, usize),
    head: (usize, usize),
}

impl Selection {
    fn ranges(&self, rows: usize, columns: usize) -> (Range<usize>, Range<usize>) {
        let span =
            |a: usize, b: usize, limit: usize| a.min(b).min(limit)..(a.max(b) + 1).min(limit);
        (
            span(self.anchor.0, self.head.0, rows),
            span(self.anchor.1, self.head.1, columns),
        )
    }
}

fn cell_under(
    outer: egui::Rect,
    widths: &[f32],
    heights: &[f32],
    model: &Table,
    pos: egui::Pos2,
) -> (usize, usize) {
    let locate = |sizes: &[f32], offset: f32| {
        let mut edge = 0.0;
        sizes
            .iter()
            .position(|size| {
                edge += size;
                offset < edge
            })
            .unwrap_or(sizes.len().saturating_sub(1))
    };
    let row = locate(heights, pos.y - outer.top());
    let widths = crate::table_layout::row_widths(widths, model.row_columns(row));
    (row, locate(&widths, pos.x - outer.left()))
}

/// A small handle on a row's left edge or a column's top edge; clicking it selects the line.
fn grip(
    ui: &mut egui::Ui,
    id: egui::Id,
    rect: egui::Rect,
    visible: bool,
    selected: bool,
    probe: String,
) -> Option<egui::Response> {
    let rect = rect.intersect(ui.clip_rect());
    if !rect.is_positive() {
        return None;
    }
    let response = ui
        .interact(rect, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if visible || selected || response.hovered() {
        let color = if selected || response.hovered() {
            crate::theme::accent(ui)
        } else {
            crate::theme::subtle_control(ui)
        };
        ui.painter().rect_filled(rect.shrink(1.0), 3, color);
        crate::ui_probe::record(ui.ctx(), probe, rect);
    }
    Some(response)
}

#[derive(Default)]
pub struct Tables {
    owner: Option<egui::Id>,
    tab: Option<u64>,
    views: Vec<TableView>,
    title: Option<TitleEdit>,
    focus: Option<CellKey>,
    /// Focus restored after an in-menu edit keeps the cell's stored cursor
    /// range instead of selecting the whole cell the way navigation does.
    focus_restore: Option<CellKey>,
    error: Option<String>,
    draft: Option<Draft>,
    deferred: Vec<egui::Event>,
    raw_deferred: Vec<egui::Event>,
    exit: Option<usize>,
    selection: Option<Selection>,
    drag: Option<CellKey>,
    drag_sources: HashMap<usize, bool>,
    link_press: Option<LinkPress>,
    pending_link: Option<PendingLink>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TableAction {
    Previous,
    Next,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Left,
    Right,
    Up,
    Down,
    Follow,
}

fn take_action(
    events: &mut Vec<egui::Event>,
    deferred: &mut Vec<egui::Event>,
    vertical: (bool, bool),
    horizontal: (bool, bool),
) -> Option<TableAction> {
    let (index, key, modifiers) = events.iter().enumerate().find_map(|(index, event)| {
        if let egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } = event
        {
            match key {
                Key::Tab | Key::Enter => Some((index, *key, *modifiers)),
                Key::ArrowUp if vertical.0 || modifiers.matches_exact(egui::Modifiers::COMMAND) => {
                    Some((index, *key, *modifiers))
                }
                Key::ArrowDown
                    if vertical.1 || modifiers.matches_exact(egui::Modifiers::COMMAND) =>
                {
                    Some((index, *key, *modifiers))
                }
                Key::ArrowLeft
                    if horizontal.0 || modifiers.matches_exact(egui::Modifiers::COMMAND) =>
                {
                    Some((index, *key, *modifiers))
                }
                Key::ArrowRight
                    if horizontal.1 || modifiers.matches_exact(egui::Modifiers::COMMAND) =>
                {
                    Some((index, *key, *modifiers))
                }
                Key::H | Key::J | Key::K | Key::L
                    if modifiers.matches_exact(egui::Modifiers::COMMAND) =>
                {
                    Some((index, *key, *modifiers))
                }
                _ => None,
            }
        } else {
            None
        }
    })?;
    let action = if modifiers.matches_exact(egui::Modifiers::NONE) {
        match key {
            Key::Tab => TableAction::Next,
            Key::ArrowUp => TableAction::ArrowUp,
            Key::ArrowDown => TableAction::ArrowDown,
            Key::ArrowLeft => TableAction::ArrowLeft,
            Key::ArrowRight => TableAction::ArrowRight,
            _ => return None,
        }
    } else if modifiers.matches_exact(egui::Modifiers::COMMAND) {
        match key {
            Key::H | Key::ArrowLeft => TableAction::Left,
            Key::J | Key::ArrowDown => TableAction::Down,
            Key::K | Key::ArrowUp => TableAction::Up,
            Key::L | Key::ArrowRight => TableAction::Right,
            Key::Enter => TableAction::Follow,
            _ => return None,
        }
    } else if key == Key::Tab && modifiers.matches_exact(egui::Modifiers::SHIFT) {
        TableAction::Previous
    } else {
        return None;
    };
    if action == TableAction::Follow {
        events.remove(index);
    } else {
        events.remove(index);
        defer_from(events, deferred, index);
    }
    Some(action)
}

pub(crate) fn defer_from(
    events: &mut Vec<egui::Event>,
    deferred: &mut Vec<egui::Event>,
    index: usize,
) {
    for event in events.split_off(index) {
        if matches!(
            event,
            egui::Event::Key { .. }
                | egui::Event::Text(_)
                | egui::Event::ModifiersChanged(_)
                | egui::Event::Paste(_)
                | egui::Event::Copy
                | egui::Event::Cut
                | egui::Event::Ime(_)
        ) {
            deferred.push(event);
        } else {
            events.push(event);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub ordinal: usize,
    pub bytes: Range<usize>,
    pub characters: Range<usize>,
    pub widths: Vec<f32>,
    pub heights: Vec<f32>,
    pub title_height: f32,
    pub available: f32,
}

impl Placement {
    pub fn height(&self) -> f32 {
        self.grid_height() + TOP_HEIGHT + self.title_height + EDGE_SIZE
    }

    fn grid_height(&self) -> f32 {
        self.heights.iter().sum::<f32>() + 1.0
    }
}

#[derive(Clone, Copy, Debug, Hash)]
enum Edge {
    Bottom,
    Right,
    Top,
    Title,
}

impl Edge {
    // Keep the existing keyboard order from the last resize handle.
    const ALL: [Self; 4] = [Self::Bottom, Self::Right, Self::Top, Self::Title];

    fn id(self, owner: egui::Id, table: usize) -> egui::Id {
        owner.with(("table-add", table, self))
    }
}

fn edge_button(
    ui: &mut egui::Ui,
    id: egui::Id,
    table: usize,
    rect: egui::Rect,
    edge: Edge,
    header_hovered: bool,
) -> bool {
    let rect = rect.intersect(ui.clip_rect());
    if !rect.is_positive() {
        return false;
    }
    // Leave the existing last-column resize target independent of insertion.
    let mut hit = rect;
    if matches!(edge, Edge::Right) {
        hit.min.x += 4.0;
    }
    if !hit.is_positive() {
        return false;
    }
    let (name, label) = match edge {
        Edge::Bottom => ("row", "Add row"),
        Edge::Right => ("column", "Add column"),
        Edge::Top => ("row-above", "Insert row above"),
        Edge::Title => ("title", "Add table title"),
    };
    let response = ui
        .interact(hit, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let top = matches!(edge, Edge::Top | Edge::Title);
    if response.hovered()
        || response.has_focus()
        || response.is_pointer_button_down_on()
        || top && header_hovered
    {
        ui.painter().rect(
            rect,
            0,
            ui.visuals().window_fill,
            ui.visuals().widgets.noninteractive.bg_stroke,
            egui::StrokeKind::Inside,
        );
        if top {
            let text = match edge {
                Edge::Title if rect.width() < 42.0 => "Title",
                Edge::Title => "+ Title",
                _ if rect.width() < 42.0 => "+",
                _ => "+ Row",
            };
            let color = if response.hovered() || response.has_focus() {
                crate::theme::accent(ui)
            } else {
                ui.visuals().text_color()
            };
            ui.painter().with_clip_rect(rect).text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(13.0),
                color,
            );
        } else {
            crate::theme::icon_image(crate::theme::Icon::NewTab, ui.visuals().weak_text_color())
                .fit_to_exact_size(egui::Vec2::splat(10.0))
                .paint_at(
                    ui,
                    egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(10.0)),
                );
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect,
                0,
                egui::Stroke::new(1.0, crate::theme::accent(ui)),
                egui::StrokeKind::Inside,
            );
        }
        crate::ui_probe::record(ui.ctx(), format!("edit-table-add-{name}:{table}"), rect);
    }
    response.clicked()
        || response.has_focus()
            && ui.input_mut(|input| {
                input.consume_key(egui::Modifiers::NONE, Key::Enter)
                    || input.consume_key(egui::Modifiers::NONE, Key::Space)
            })
}

fn cell_id(id: egui::Id, key: CellKey) -> egui::Id {
    id.with(("table-cell", key))
}

fn cell_edit_galley(
    ui: &egui::Ui,
    text: &str,
    width: f32,
    header: bool,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width.max(1.0);
    let line_height = crate::theme::document_size(ui, 23.4);
    job.first_row_min_height = line_height;
    let color = if header {
        crate::theme::table_header_text(ui)
    } else {
        None
    }
    .or_else(|| crate::theme::table_text(ui))
    .unwrap_or_else(|| ui.visuals().text_color());
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::new(
                crate::theme::document_size(ui, 18.0),
                crate::theme::fonts::text("regular"),
            ),
            color,
            line_height: Some(line_height),
            ..Default::default()
        },
    );
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

fn navigation_boundaries(
    ui: &egui::Ui,
    field_id: egui::Id,
    text: &str,
    width: f32,
    header: bool,
) -> ((bool, bool), (bool, bool)) {
    let Some(range) =
        TextEditState::load(ui.ctx(), field_id).and_then(|state| state.cursor.char_range())
    else {
        return ((true, true), (true, true));
    };
    if range.primary.index != range.secondary.index {
        return ((true, true), (false, false));
    }
    let galley = cell_edit_galley(ui, text, width, header);
    let layout = galley.layout_from_cursor(range.primary);
    let up = !(0..layout.row).any(|row| galley.rows[row].height() > 0.0);
    let down = !(layout.row + 1..galley.rows.len()).any(|row| galley.rows[row].height() > 0.0);
    let end = text.chars().count();
    (
        (up, down),
        (range.primary.index.0 == 0, range.primary.index.0 == end),
    )
}

impl Tables {
    pub fn raw_input(
        &mut self,
        ctx: &egui::Context,
        raw: &mut egui::RawInput,
        live_tab: Option<u64>,
    ) {
        if raw.viewport_id != egui::ViewportId::ROOT || raw.viewport().visible() == Some(false) {
            return;
        }
        if live_tab.is_none() || live_tab != self.tab {
            self.raw_deferred.clear();
            return;
        }
        let Some(owner) = self.owner else {
            return;
        };
        self.raw_deferred.append(&mut raw.events);
        raw.events = std::mem::take(&mut self.raw_deferred);
        let edges: Vec<_> = (0..self.views.len())
            .flat_map(|table| Edge::ALL.map(|edge| edge.id(owner, table)))
            .filter_map(|id| ctx.read_response(id))
            .filter(|response| {
                response.enabled()
                    && ctx.memory(|memory| memory.allows_interaction(response.layer_id))
            })
            .collect();
        let mut mutation = false;
        let mut split = None;
        for (index, event) in raw.events.iter().enumerate() {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    ..
                } if edges.iter().any(|response| {
                    let local = ctx
                        .layer_transform_from_global(response.layer_id)
                        .map_or(*pos, |transform| transform * *pos);
                    response.interact_rect.contains(local)
                        && ctx.layer_id_at(*pos) == Some(response.layer_id)
                }) =>
                {
                    // Text before a click belongs to the old cell. Text after its
                    // release belongs to the new cell, which exists next frame.
                    if *pressed && mutation {
                        split = Some(index);
                        break;
                    }
                    if !pressed {
                        split = Some(index + 1);
                        break;
                    }
                }
                egui::Event::Key {
                    key: key @ (Key::Enter | Key::Space),
                    pressed: true,
                    modifiers,
                    ..
                } if modifiers.matches_exact(egui::Modifiers::NONE)
                    && edges.iter().any(|response| response.has_focus()) =>
                {
                    // Winit pairs a printable Space key with Text(" "). Keep
                    // that activation text with the button, not the new cell.
                    let end = index + 1;
                    let space_text = *key == Key::Space
                        && matches!(raw.events.get(end), Some(egui::Event::Text(text)) if text == " ");
                    split = Some(end + usize::from(space_text));
                    break;
                }
                egui::Event::Text(_)
                | egui::Event::Paste(_)
                | egui::Event::Cut
                | egui::Event::Ime(egui::ImeEvent::Commit(_))
                | egui::Event::Key {
                    key: Key::Backspace | Key::Delete | Key::Enter | Key::Tab,
                    pressed: true,
                    ..
                } => mutation = true,
                _ => {}
            }
        }
        if let Some(index) = split.filter(|index| *index < raw.events.len()) {
            self.raw_deferred = raw.events.split_off(index);
            ctx.request_repaint();
        }
    }

    pub fn prepare(
        &mut self,
        ui: &egui::Ui,
        document: (&std::path::Path, &str),
        models: &[Table],
        active_line: Option<&Range<usize>>,
        caret: Option<usize>,
        hidden: &[Range<usize>],
    ) -> Vec<Placement> {
        let (from, source) = document;
        if self.views.len() != models.len()
            || self.views.iter().zip(models).any(|(view, model)| {
                view.model.range != model.range || !view.model.is_current(source)
            })
        {
            self.views = models
                .iter()
                .enumerate()
                .map(|(table, model)| TableView {
                    model: model.clone(),
                    cells: model
                        .rows
                        .iter()
                        .enumerate()
                        .map(|(row, _)| {
                            (0..model.row_columns(row))
                                .map(|column| Cell {
                                    text: self
                                        .draft
                                        .as_ref()
                                        .filter(|draft| {
                                            draft.key == (table, row, column)
                                                && draft.cell.is_current(source)
                                        })
                                        .map_or_else(
                                            || model.cell_text(source, row, column),
                                            |draft| draft.cell.text.clone(),
                                        ),
                                    presentation: crate::preview::TableCell::new(
                                        &model.cell_text(source, row, column).replace('\n', "<br>"),
                                    )
                                    .in_table(),
                                })
                                .collect()
                        })
                        .collect(),
                })
                .collect();
        }
        // Tables come in text order: one forward walk gives every start in characters.
        let mut counted = (0, 0);
        let starts: Vec<usize> = self
            .views
            .iter()
            .map(|view| {
                let byte = view.model.range.start;
                if byte < counted.0 {
                    counted = (0, 0);
                }
                counted = (byte, counted.1 + source[counted.0..byte].chars().count());
                counted.1
            })
            .collect();
        let dragging = ui.input(|input| input.pointer.primary_down());
        if !dragging {
            self.drag_sources.clear();
        }
        let views = &self.views;
        let focus = &mut self.focus;
        let drag_sources = &mut self.drag_sources;
        views
            .iter()
            .enumerate()
            .filter_map(|(ordinal, view)| {
                let mut show_source = false;
                if active_line.is_some_and(|line| {
                    line.start < view.model.range.end && line.end >= view.model.range.start
                }) {
                    // A caret entering the table edits its cell in place, as in Obsidian;
                    // only a selection that reaches into the table shows the Markdown source.
                    let range = &view.model.range;
                    match caret {
                        // A file without a final newline opens with the caret
                        // just beyond the last byte. Keep the table visible
                        // there without pulling Escape back into its last cell.
                        Some(byte) if byte == range.start || byte == range.end => {}
                        Some(byte) if range.contains(&byte) => {
                            let (row, column) = view.model.cell_at(byte);
                            focus.get_or_insert((ordinal, row, column));
                        }
                        _ => show_source = true,
                    }
                }
                if dragging {
                    show_source = *drag_sources.entry(ordinal).or_insert(show_source);
                }
                if show_source {
                    return None;
                }
                let start = starts[ordinal];
                if hidden.iter().any(|range| range.contains(&start)) {
                    return None;
                }
                let mut widths = vec![80.0_f32; view.model.alignments.len()];
                let mut minimums = vec![56.0_f32; widths.len()];
                for (row, cells) in view.cells.iter().enumerate() {
                    if cells.len() != widths.len() {
                        continue;
                    }
                    for (column, cell) in cells.iter().enumerate() {
                        let galley = cell.presentation.layout(ui, row == 0, f32::INFINITY);
                        widths[column] = widths[column].max((galley.size().x + 17.0).min(320.0));
                        minimums[column] =
                            minimums[column].max(crate::table_layout::minimum_word_width(&galley));
                    }
                }
                let widths = crate::table_layout::widths(
                    ui.ctx(),
                    from,
                    ordinal,
                    &widths,
                    &minimums,
                    (ui.available_width() - EDGE_SIZE).max(1.0),
                );
                let heights = view
                    .cells
                    .iter()
                    .enumerate()
                    .map(|(row, cells)| {
                        let widths = crate::table_layout::row_widths(&widths, cells.len());
                        cells
                            .iter()
                            .enumerate()
                            .map(|(column, cell)| {
                                let rendered = cell
                                    .presentation
                                    .layout(ui, row == 0, widths[column] - 17.0)
                                    .size()
                                    .y;
                                let key = (ordinal, row, column);
                                let editing = *focus == Some(key)
                                    || self.focus_restore == Some(key)
                                    || self.owner.is_some_and(|id| {
                                        ui.memory(|memory| memory.has_focus(cell_id(id, key)))
                                    });
                                // Hidden Markdown/HTML must not inflate an idle row.
                                // Only its active editor needs room for the source text.
                                let height = if editing {
                                    rendered.max(
                                        cell_edit_galley(
                                            ui,
                                            &cell.text,
                                            widths[column] - 17.0,
                                            row == 0,
                                        )
                                        .size()
                                        .y,
                                    )
                                } else {
                                    rendered
                                };
                                height + 9.0
                            })
                            .fold(32.4_f32, f32::max)
                    })
                    .collect();
                Some(Placement {
                    ordinal,
                    bytes: view.model.range.clone(),
                    characters: start..start + source[view.model.range.clone()].chars().count(),
                    title_height: controls::title_height(
                        ui,
                        TitleEdit::text(&self.title, ordinal, &view.model),
                        widths.iter().sum(),
                    ),
                    widths,
                    heights,
                    available: (ui.available_width() - EDGE_SIZE).max(1.0),
                })
            })
            .collect()
    }

    pub fn begin(&mut self, ui: &egui::Ui, tab: &mut Tab, id: egui::Id, live: bool) {
        if self.owner != Some(id) {
            *self = Self {
                owner: Some(id),
                ..Default::default()
            };
        }
        if self.tab != Some(tab.id()) || !live {
            self.title = None;
            self.link_press = None;
            self.pending_link = None;
        }
        self.tab = Some(tab.id());
        if !live {
            self.focus = None;
            self.selection = None;
            self.deferred.clear();
            self.draft = None;
            self.link_press = None;
            self.pending_link = None;
            return;
        }
        if let Some(title) = self.title.as_ref().filter(|title| title.starting) {
            ui.memory_mut(|m| m.request_focus(TitleEdit::id(id, title.table)));
        } else if let Some(key) = self.focus {
            ui.memory_mut(|memory| memory.request_focus(cell_id(id, key)));
        }
        if !self.deferred.is_empty() {
            ui.input_mut(|input| {
                self.deferred.append(&mut input.events);
                input.events = std::mem::take(&mut self.deferred);
            });
        }
        let focused_cell = self.focus.or_else(|| self.focused_cell(ui.ctx(), id));
        let focused = focused_cell.is_some() || self.title_focused(ui.ctx(), id);
        if !focused
            || !ui.is_enabled()
            || !ui.memory(|memory| memory.allows_interaction(ui.layer_id()))
        {
            return;
        }
        feed_history(ui.ctx(), id, &tab.document.text);
        let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
        while crate::table_layout::history(
            ui.ctx(),
            &tab.document.path,
            &tab.document.text,
            &mut state,
            true,
        ) {}
        state.clone().store(ui.ctx(), id);
        let request = ui.input_mut(|input| {
            let mut mutation = false;
            for (index, event) in input.events.iter().enumerate() {
                match event {
                    egui::Event::Text(_)
                    | egui::Event::Paste(_)
                    | egui::Event::Cut
                    | egui::Event::Ime(egui::ImeEvent::Commit(_)) => mutation = true,
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        let redo = *key == Key::Y
                            && modifiers.matches_logically(egui::Modifiers::COMMAND)
                            || *key == Key::Z
                                && modifiers.matches_logically(
                                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                                );
                        let undo =
                            *key == Key::Z && modifiers.matches_logically(egui::Modifiers::COMMAND);
                        if undo || redo {
                            if mutation {
                                defer_from(&mut input.events, &mut self.deferred, index);
                                return None;
                            }
                            input.events.remove(index);
                            defer_from(&mut input.events, &mut self.deferred, index);
                            return Some(redo);
                        }
                        if matches!(key, Key::Backspace | Key::Delete | Key::Enter | Key::Tab) {
                            mutation = true;
                        }
                    }
                    _ => {}
                }
            }
            None
        });
        if !self.deferred.is_empty() {
            ui.ctx().request_repaint();
        }
        let Some(redo) = request else {
            return;
        };
        let cursor = state.cursor.char_range().unwrap_or_default();
        let mut history = state.undoer();
        let mut current = (cursor, tab.document.text.clone());
        let restored = loop {
            let next = if redo {
                history.redo(&current)
            } else {
                history.undo(&current)
            }
            .cloned();
            match next {
                Some(next) if next.1 == tab.document.text => current = next,
                next => break next,
            }
        };
        if let Some((cursor, text)) = restored {
            self.draft = None;
            tab.document.text = text;
            state.cursor.set_char_range(Some(cursor));
            if let Some(title) = self.title.take() {
                ui.memory_mut(|memory| memory.request_focus(cell_id(id, (title.table, 0, 0))));
                self.focus = Some((title.table, 0, 0));
            } else if let Some((table, row, column)) = focused_cell {
                let models = rustidian::editor::Markdown::parse(&tab.document.text).tables;
                if let Some(model) = models.get(table) {
                    let target_row = row.min(model.rows.len() - 1);
                    if row != target_row || column >= model.row_columns(target_row) {
                        let destination = (
                            table,
                            target_row,
                            column.min(model.row_columns(target_row) - 1),
                        );
                        self.focus = Some(destination);
                        ui.memory_mut(|memory| memory.request_focus(cell_id(id, destination)));
                    }
                } else {
                    self.focus = None;
                    ui.memory_mut(|memory| memory.request_focus(id));
                }
            }
            tab.edited();
            ui.ctx().request_repaint();
        }
        state.set_undoer(history);
        state.store(ui.ctx(), id);
    }

    pub fn has_focus(&self, ctx: &egui::Context, id: egui::Id) -> bool {
        self.focused_cell(ctx, id).is_some() || self.title_focused(ctx, id)
    }

    fn title_focused(&self, ctx: &egui::Context, id: egui::Id) -> bool {
        self.title
            .as_ref()
            .is_some_and(|d| ctx.memory(|m| m.has_focus(TitleEdit::id(id, d.table))))
    }

    fn focused_cell(&self, ctx: &egui::Context, id: egui::Id) -> Option<CellKey> {
        self.views.iter().enumerate().find_map(|(table, view)| {
            view.cells.iter().enumerate().find_map(|(row, cells)| {
                (0..cells.len()).find_map(|column| {
                    let key = (table, row, column);
                    ctx.memory(|memory| memory.has_focus(cell_id(id, key)))
                        .then_some(key)
                })
            })
        })
    }

    pub fn take_exit(&mut self) -> Option<usize> {
        self.exit.take()
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        tab: &mut Tab,
        id: egui::Id,
        placements: &[Placement],
        origins: &[egui::Pos2],
    ) -> Option<String> {
        let mut follow = None;
        let events = ui.input(|input| input.raw.events.clone());
        // The press and the first motion can arrive in the same frame.
        // Anchor a range where the button went down, even if the pointer
        // is already over a different cell by the time we paint.
        let mut primary_press = None;
        let mut link_positions = Vec::new();
        for event in &events {
            if let egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            } = event
            {
                link_positions.push(*pos);
                if *pressed {
                    primary_press = Some((*pos, modifiers.shift));
                }
            }
        }
        let mut link_cells = Vec::new();
        let mut edit = None;
        let mut insertion = None;
        let mut title_request = None;
        let mut separate_edit = false;
        let mut navigation = None;
        let mut menu_focus = None;
        let mut menu_restore = false;
        let mut exit = None;
        // The right-click held back so a cell's text selection survives it,
        // force-opening that cell's menu below.
        let pending_restore = self.focus_restore.take();
        let pending_focus = self.focus.take().or(pending_restore);
        let previous = self.focused_cell(ui.ctx(), id).or(pending_focus);
        if previous.is_some() {
            self.selection_keys(ui, tab);
        }
        let mut clear_selection = false;
        let mut keep_selection = false;
        let mut table_areas = Vec::new();
        for (placement, origin) in placements.iter().zip(origins) {
            let table = placement.ordinal;
            let view = &mut self.views[table];
            let rect = egui::Rect::from_min_size(
                *origin,
                egui::vec2(
                    placement.widths.iter().sum::<f32>() + 1.0,
                    placement.grid_height(),
                ),
            );
            let available = egui::Rect::from_min_size(
                *origin,
                egui::vec2(ui.available_width(), placement.height() + 2.0),
            );
            ui.expand_to_include_rect(available);
            ui.scope_builder(egui::UiBuilder::new().max_rect(available), |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt(id.with(("edit-table-scroll", table)))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let (allocation, _) = ui.allocate_exact_size(
                            egui::vec2(rect.width() + EDGE_SIZE, placement.height()),
                            egui::Sense::hover(),
                        );
                        let outer = egui::Rect::from_min_size(
                            allocation.min + egui::vec2(0.0, TOP_HEIGHT + placement.title_height),
                            rect.size(),
                        );
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("edit-table:{table}"),
                            outer.intersect(ui.clip_rect()),
                        );
                        let border = crate::theme::table_border(ui);
                        ui.painter().rect_filled(outer, 0, ui.visuals().window_fill);
                        let title_rect = egui::Rect::from_min_max(
                            outer.left_top() + egui::vec2(0.5, 0.5 - placement.title_height),
                            outer.right_top() + egui::vec2(-0.5, 0.5),
                        );
                        if placement.title_height > 0.0 {
                            let title = controls::title_field(
                                ui,
                                &mut self.title,
                                id,
                                table,
                                &view.model,
                                title_rect,
                            );
                            if let Some(action) = title.action {
                                edit = Some((table, action));
                            }
                            if title.focus_header {
                                menu_focus = Some((table, 0, 0));
                                separate_edit = true;
                                ui.ctx().request_repaint();
                            }
                        }
                        let mut reduced_rows = Vec::new();
                        let row_count = view.cells.len();
                        let mut y = outer.top() + 0.5;
                        for (row, cells) in view.cells.iter_mut().enumerate() {
                            let row_widths =
                                crate::table_layout::row_widths(&placement.widths, cells.len());
                            // Custom theme surfaces: header fill, alternating
                            // body rows and the hovered body row.
                            let row_rect = egui::Rect::from_min_max(
                                egui::pos2(outer.left() + 0.5, y),
                                egui::pos2(
                                    outer.left() + 0.5 + row_widths.iter().sum::<f32>(),
                                    y + placement.heights[row],
                                ),
                            );
                            let mut fill = if row == 0 {
                                crate::theme::table_header_background(ui)
                            } else if row % 2 == 0 {
                                crate::theme::table_row_alt(ui)
                            } else {
                                None
                            };
                            if ui.rect_contains_pointer(row_rect) {
                                if row == 0
                                    && let Some(hover) = crate::theme::table_header_hover(ui)
                                {
                                    fill = Some(hover);
                                } else if row > 0
                                    && let Some(hover) = crate::theme::table_row_hover(ui)
                                {
                                    fill = Some(hover);
                                }
                            }
                            if let Some(fill) = fill
                                && row_rect.intersects(ui.clip_rect())
                            {
                                ui.painter().rect_filled(row_rect, 0, fill);
                            }
                            if cells.len() != placement.widths.len() {
                                reduced_rows.push(egui::Rangef::new(y, y + placement.heights[row]));
                            }
                            let mut x = outer.left() + 0.5;
                            for (column, cell) in cells.iter_mut().enumerate() {
                                let key = (table, row, column);
                                let field_id = cell_id(id, key);
                                let cell_rect = egui::Rect::from_min_size(
                                    egui::pos2(x, y),
                                    egui::vec2(row_widths[column], placement.heights[row]),
                                );
                                x += row_widths[column];
                                if !cell_rect.intersects(ui.clip_rect())
                                    && pending_focus != Some(key)
                                {
                                    continue;
                                }
                                ui.painter().rect_stroke(
                                    cell_rect,
                                    0,
                                    border,
                                    egui::StrokeKind::Middle,
                                );
                                let inner = cell_rect.shrink2(egui::vec2(8.0, 4.0));
                                if pending_focus == Some(key) {
                                    ui.memory_mut(|m| m.request_focus(field_id));
                                    // Menu edits store the formatted range before the edit
                                    // applies; only navigation focus selects the whole cell.
                                    if pending_restore != Some(key) {
                                        let mut state = TextEditState::load(ui.ctx(), field_id)
                                            .unwrap_or_default();
                                        state.cursor.set_char_range(Some(CCursorRange::two(
                                            CCursor::new(0),
                                            CCursor::new(cell.text.chars().count()),
                                        )));
                                        state.store(ui.ctx(), field_id);
                                    }
                                    ui.scroll_to_rect(cell_rect, None);
                                }
                                let focused = ui.memory(|m| m.has_focus(field_id));
                                if focused
                                    && ui.input_mut(|input| {
                                        input.consume_key(egui::Modifiers::NONE, Key::Escape)
                                    })
                                {
                                    exit = Some(placement.characters.end);
                                }
                                let boundaries = focused.then(|| {
                                    navigation_boundaries(
                                        ui,
                                        field_id,
                                        &cell.text,
                                        inner.width(),
                                        row == 0,
                                    )
                                });
                                let action = if focused {
                                    ui.input_mut(|input| {
                                        take_action(
                                            &mut input.events,
                                            &mut self.deferred,
                                            boundaries
                                                .map(|(vertical, _)| vertical)
                                                .unwrap_or((false, false)),
                                            boundaries
                                                .map(|(_, horizontal)| horizontal)
                                                .unwrap_or((false, false)),
                                        )
                                    })
                                } else {
                                    None
                                };
                                let nav = action.filter(|action| *action != TableAction::Follow);
                                let discrete = focused
                                    && ui.input(|input| {
                                        input.events.iter().any(|event| {
                                            matches!(
                                                event,
                                                egui::Event::Paste(_) | egui::Event::Cut
                                            ) || matches!(event, egui::Event::Key {
                                                key: Key::Enter,
                                                pressed: true,
                                                modifiers,
                                                ..
                                            } if modifiers.matches_logically(egui::Modifiers::NONE))
                                        })
                                    });
                                let replacing = focused
                                    && TextEditState::load(ui.ctx(), field_id)
                                        .and_then(|state| state.cursor.char_range())
                                        .is_some_and(|cursor| !cursor.is_empty())
                                    && ui.input(|input| {
                                        input
                                            .events
                                            .iter()
                                            .any(|event| matches!(event, egui::Event::Text(_)))
                                    });
                                if discrete || replacing {
                                    checkpoint(ui.ctx(), id, &tab.document.text);
                                }
                                let rendered =
                                    cell.presentation.layout(ui, row == 0, inner.width());
                                let mut layouter =
                                    |ui: &egui::Ui, buffer: &dyn egui::TextBuffer, _width: f32| {
                                        if focused {
                                            cell_edit_galley(
                                                ui,
                                                buffer.as_str(),
                                                inner.width(),
                                                row == 0,
                                            )
                                        } else {
                                            rendered.clone()
                                        }
                                    };
                                let alignment = match view.model.alignments[column] {
                                    pulldown_cmark::Alignment::Center => egui::Align2::CENTER_TOP,
                                    pulldown_cmark::Alignment::Right => egui::Align2::RIGHT_TOP,
                                    _ => egui::Align2::LEFT_TOP,
                                };
                                // The selection before this frame's input, so a
                                // right-click press that places the caret can have
                                // the selection restored for the cell's menu. Only a
                                // focused cell has a visible selection: restoring a
                                // range stored while another cell had focus would
                                // resurrect a selection the user cannot see.
                                let before_input = if focused {
                                    TextEditState::load(ui.ctx(), field_id)
                                        .and_then(|state| state.cursor.char_range())
                                        .filter(|range| {
                                            range.primary.index != range.secondary.index
                                        })
                                } else {
                                    None
                                };
                                let response = ui.put(
                                    inner,
                                    TextEdit::multiline(&mut cell.text)
                                        .id(field_id)
                                        .desired_rows(1)
                                        .auto_pair(true)
                                        .font(egui::FontId::new(
                                            crate::theme::document_size(ui, 18.0),
                                            crate::theme::fonts::text("regular"),
                                        ))
                                        .frame(egui::Frame::NONE)
                                        .margin(0)
                                        .desired_width(inner.width())
                                        .align(alignment)
                                        .event_filter(egui::EventFilter {
                                            horizontal_arrows: true,
                                            vertical_arrows: true,
                                            tab: true,
                                            escape: true,
                                        })
                                        .layouter(&mut layouter),
                                );
                                if !focused {
                                    let mut math_ui =
                                        ui.new_child(egui::UiBuilder::new().max_rect(inner));
                                    math_ui.set_clip_rect(inner.intersect(ui.clip_rect()));
                                    cell.presentation.paint(
                                        &math_ui,
                                        &rendered,
                                        alignment
                                            .align_size_within_rect(rendered.size(), inner)
                                            .min,
                                    );
                                }
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    format!("edit-table-cell:{table}:{row}:{column}"),
                                    cell_rect.intersect(ui.clip_rect()),
                                );
                                if focused {
                                    ui.painter().rect_stroke(
                                        cell_rect,
                                        0,
                                        egui::Stroke::new(1.0, crate::theme::accent(ui)),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                if response.changed() {
                                    separate_edit = discrete;
                                    edit = Some((
                                        table,
                                        Action::Cell {
                                            row,
                                            column,
                                            text: cell.text.clone(),
                                        },
                                    ));
                                }
                                if action == Some(TableAction::Follow)
                                    || response.clicked()
                                        && ui.input(|input| input.modifiers.command)
                                {
                                    let caret = TextEditState::load(ui.ctx(), field_id)
                                        .and_then(|state| state.cursor.char_range())
                                        .map_or(0, |range| range.primary.index.0);
                                    follow = rustidian::editor::link_at(&cell.text, caret);
                                }
                                let hits_cell = |pos: egui::Pos2| {
                                    let local = ui
                                        .ctx()
                                        .layer_transform_from_global(response.layer_id)
                                        .map_or(pos, |transform| transform * pos);
                                    response.interact_rect.contains(local)
                                        && ui.ctx().layer_id_at(pos) == Some(response.layer_id)
                                };
                                let interactive = !link_positions.is_empty()
                                    && response.enabled()
                                    && ui.memory(|memory| {
                                        memory.allows_interaction(response.layer_id)
                                    });
                                if interactive
                                    && link_positions.iter().copied().any(hits_cell)
                                    && let Some(target) = rustidian::editor::sole_link(&cell.text)
                                {
                                    link_cells.push(LinkCell {
                                        key,
                                        target,
                                        rect: response.interact_rect,
                                        layer: response.layer_id,
                                    });
                                }
                                if let Some(direction) = nav {
                                    navigation = Some((key, direction));
                                }
                                if interactive
                                    && let Some((pos, shift)) = primary_press
                                    && hits_cell(pos)
                                {
                                    let anchor = self
                                        .selection
                                        .filter(|selection| selection.table == table)
                                        .map(|selection| selection.anchor)
                                        .or(previous
                                            .filter(|cell| cell.0 == table)
                                            .map(|cell| (cell.1, cell.2)));
                                    match anchor.filter(|_| shift) {
                                        Some(anchor) => {
                                            self.selection = Some(Selection {
                                                table,
                                                anchor,
                                                head: (row, column),
                                            })
                                        }
                                        None => {
                                            self.selection = None;
                                            self.drag = Some(key);
                                        }
                                    }
                                }
                                let selected = self.selection.filter(|selection| {
                                    let (rows, columns) =
                                        selection.ranges(row_count, view.model.alignments.len());
                                    selection.table == table
                                        && rows.contains(&row)
                                        && columns.contains(&column)
                                });
                                // egui's press places the caret and drops the selection,
                                // so restore it when a right-click press lands in this cell:
                                // its menu formats the selection, as the note editor's does.
                                if let Some(range) = before_input {
                                    let pressed_here = ui.input(|input| {
                                        input.events.iter().any(|event| {
                                            matches!(
                                                event,
                                                egui::Event::PointerButton {
                                                    pos,
                                                    button: egui::PointerButton::Secondary,
                                                    pressed: true,
                                                    ..
                                                } if response.interact_rect.contains(*pos)
                                            )
                                        })
                                    });
                                    if pressed_here {
                                        let mut state = TextEditState::load(ui.ctx(), field_id)
                                            .unwrap_or_default();
                                        state.cursor.set_char_range(Some(range));
                                        state.store(ui.ctx(), field_id);
                                    }
                                }
                                let text_selection = TextEditState::load(ui.ctx(), field_id)
                                    .and_then(|state| state.cursor.char_range())
                                    .filter(|range| range.primary.index != range.secondary.index)
                                    .map(|range| {
                                        let sorted = range.as_sorted_char_range();
                                        sorted.start.0..sorted.end.0
                                    });
                                // Freeze the selection as the menu opens: any press drops
                                // the cell's live selection, and a menu whose formatting
                                // section vanishes mid-click shifts every item under it.
                                let frozen_id = field_id.with("menu-selection");
                                if response.secondary_clicked() {
                                    ui.ctx().data_mut(|data| {
                                        data.insert_persisted(frozen_id, text_selection.clone())
                                    });
                                }
                                let menu_selection = ui
                                    .ctx()
                                    .data_mut(|data| {
                                        data.get_persisted::<Option<Range<usize>>>(frozen_id)
                                    })
                                    .unwrap_or(text_selection);
                                let menu = egui::Popup::context_menu(&response);
                                menu.show(|ui| {
                                    crate::theme::menu_style(ui);
                                    // Formatting for a text selection inside the cell, the same
                                    // markers and colors the note editor's menu offers.
                                    if let Some(characters) = menu_selection.clone() {
                                        let mut apply = |ui: &mut egui::Ui,
                                                         range: Range<usize>,
                                                         text: String| {
                                            checkpoint(ui.ctx(), id, &tab.document.text);
                                            let mut state = TextEditState::load(ui.ctx(), field_id)
                                                .unwrap_or_default();
                                            state.cursor.set_char_range(Some(CCursorRange::two(
                                                CCursor::new(range.start),
                                                CCursor::new(range.end),
                                            )));
                                            state.store(ui.ctx(), field_id);
                                            separate_edit = true;
                                            edit = Some((
                                                table,
                                                Action::Cell { row, column, text },
                                            ));
                                            menu_focus = Some(key);
                                            menu_restore = true;
                                            ui.close();
                                        };
                                        for (label, _, opening, closing) in
                                            crate::editor_ui::FORMATS
                                        {
                                            let response = ui.button(label);
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("table-format:{label}"),
                                                response.rect,
                                            );
                                            if response.clicked() {
                                                let range = rustidian::editor::wrap(
                                                    &mut cell.text,
                                                    characters.clone(),
                                                    opening,
                                                    closing,
                                                );
                                                apply(ui, range, cell.text.clone());
                                            }
                                        }
                                        ui.horizontal(|ui| {
                                            ui.label("Color");
                                            let dark = ui.visuals().dark_mode;
                                            for color in rustidian::highlight::NativeColor::ALL {
                                                let [r, g, b, _] = color.rgba(dark);
                                                let (rect, response) = ui.allocate_exact_size(
                                                    egui::vec2(20.0, 20.0),
                                                    egui::Sense::click(),
                                                );
                                                let fill = egui::Color32::from_rgb(r, g, b);
                                                let ring = if response.hovered() {
                                                    ui.visuals().strong_text_color()
                                                } else {
                                                    egui::Color32::TRANSPARENT
                                                };
                                                ui.painter().circle(
                                                    rect.center(),
                                                    8.0,
                                                    fill,
                                                    egui::Stroke::new(1.5, ring),
                                                );
                                                let name =
                                                    color.command().trim_start_matches("Toggle ");
                                                crate::ui_probe::record(
                                                    ui.ctx(),
                                                    format!("table-format:{name}"),
                                                    rect,
                                                );
                                                if response.on_hover_text(name).clicked() {
                                                    let range = rustidian::highlight::toggle_native(
                                                        &mut cell.text,
                                                        characters.clone(),
                                                        color,
                                                    );
                                                    apply(ui, range, cell.text.clone());
                                                }
                                            }
                                        });
                                        ui.separator();
                                    }
                                    let columns = view.model.alignments.len();
                                    let count = view.model.rows.len();
                                    let response = ui.button("Select entire table");
                                    crate::ui_probe::record(
                                        ui.ctx(),
                                        "table-action:Select entire table",
                                        response.rect,
                                    );
                                    if response.clicked() {
                                        self.selection = Some(Selection {
                                            table,
                                            anchor: (0, 0),
                                            head: (count - 1, columns - 1),
                                        });
                                        keep_selection = true;
                                        ui.close();
                                    }
                                    if controls::title_menu(ui, view.model.title.is_some()) {
                                        title_request = Some(table);
                                    }
                                    if let Some(action) = controls::row_menu(ui, &view.model, row) {
                                        edit = Some((table, action));
                                        menu_focus = Some(key);
                                        clear_selection = true;
                                    }
                                    ui.separator();
                                    if let Some(selection) = selected {
                                        let (rows, chosen) = selection.ranges(count, columns);
                                        let copy = ui.button("Copy selection");
                                        crate::ui_probe::record(
                                            ui.ctx(),
                                            "table-action:Copy selection",
                                            copy.rect,
                                        );
                                        if copy.clicked() {
                                            ui.ctx().copy_text(view.model.copy(
                                                &tab.document.text,
                                                rows.clone(),
                                                chosen.clone(),
                                            ));
                                            ui.close();
                                        }
                                        let clear = ui.button("Clear selection");
                                        crate::ui_probe::record(
                                            ui.ctx(),
                                            "table-action:Clear selection",
                                            clear.rect,
                                        );
                                        if clear.clicked() {
                                            edit = Some((
                                                table,
                                                Action::Clear {
                                                    rows,
                                                    columns: chosen,
                                                },
                                            ));
                                            menu_focus = Some(key);
                                            ui.close();
                                        }
                                        ui.separator();
                                    }
                                    let mut action =
                                        |ui: &mut egui::Ui,
                                         label: &str,
                                         enabled: bool,
                                         value: Action| {
                                            let response =
                                                ui.add_enabled(enabled, egui::Button::new(label));
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("table-action:{label}"),
                                                response.rect,
                                            );
                                            if response.clicked() {
                                                edit = Some((table, value));
                                                menu_focus = Some(key);
                                                ui.close();
                                            }
                                        };
                                    action(ui, "Insert row above", true, Action::InsertRow(row));
                                    action(
                                        ui,
                                        "Insert row below",
                                        true,
                                        Action::InsertRow(row + 1),
                                    );
                                    action(ui, "Delete row", row > 0, Action::RemoveRow(row));
                                    action(
                                        ui,
                                        "Move row up",
                                        row > 1,
                                        Action::MoveRow {
                                            from: row,
                                            to: row.saturating_sub(1),
                                        },
                                    );
                                    action(
                                        ui,
                                        "Move row down",
                                        row > 0 && row + 1 < count,
                                        Action::MoveRow {
                                            from: row,
                                            to: row + 1,
                                        },
                                    );
                                    ui.separator();
                                    action(
                                        ui,
                                        "Insert column left",
                                        true,
                                        Action::InsertColumn(column),
                                    );
                                    action(
                                        ui,
                                        "Insert column right",
                                        true,
                                        Action::InsertColumn(column + 1),
                                    );
                                    action(
                                        ui,
                                        "Delete column",
                                        columns > 1,
                                        Action::RemoveColumn(column),
                                    );
                                    action(
                                        ui,
                                        "Move column left",
                                        column > 0,
                                        Action::MoveColumn {
                                            from: column,
                                            to: column.saturating_sub(1),
                                        },
                                    );
                                    action(
                                        ui,
                                        "Move column right",
                                        column + 1 < columns,
                                        Action::MoveColumn {
                                            from: column,
                                            to: column + 1,
                                        },
                                    );
                                    ui.separator();
                                    action(
                                        ui,
                                        "Align left",
                                        true,
                                        Action::Align {
                                            column,
                                            alignment: pulldown_cmark::Alignment::Left,
                                        },
                                    );
                                    action(
                                        ui,
                                        "Align center",
                                        true,
                                        Action::Align {
                                            column,
                                            alignment: pulldown_cmark::Alignment::Center,
                                        },
                                    );
                                    action(
                                        ui,
                                        "Align right",
                                        true,
                                        Action::Align {
                                            column,
                                            alignment: pulldown_cmark::Alignment::Right,
                                        },
                                    );
                                    action(
                                        ui,
                                        "Sort ascending",
                                        true,
                                        Action::Sort {
                                            column,
                                            descending: false,
                                        },
                                    );
                                    action(
                                        ui,
                                        "Sort descending",
                                        true,
                                        Action::Sort {
                                            column,
                                            descending: true,
                                        },
                                    );
                                });
                            }
                            y += placement.heights[row];
                        }
                        let (rows, columns) = (view.cells.len(), view.model.alignments.len());
                        table_areas.push(outer.expand(8.0).intersect(ui.clip_rect()));
                        if let Some(origin) = self.drag.filter(|cell| cell.0 == table) {
                            let (down, pointer) = ui.input(|input| {
                                (input.pointer.primary_down(), input.pointer.interact_pos())
                            });
                            if !down {
                                self.drag = None;
                            } else if let Some(pointer) = pointer {
                                let head = cell_under(
                                    outer,
                                    &placement.widths,
                                    &placement.heights,
                                    &view.model,
                                    pointer,
                                );
                                if head != (origin.1, origin.2) || self.selection.is_some() {
                                    self.selection = Some(Selection {
                                        table,
                                        anchor: (origin.1, origin.2),
                                        head,
                                    });
                                    ui.ctx().request_repaint();
                                }
                            }
                        }
                        let chosen = self.selection.filter(|selection| selection.table == table);
                        let ranges = chosen.map(|selection| selection.ranges(rows, columns));
                        if let Some((selected_rows, selected_columns)) = ranges.clone()
                            && !selected_rows.is_empty()
                            && !selected_columns.is_empty()
                        {
                            let accent = crate::theme::accent(ui);
                            let mut extent = egui::Rect::NOTHING;
                            let mut top = outer.top()
                                + 0.5
                                + placement.heights[..selected_rows.start].iter().sum::<f32>();
                            for row in selected_rows {
                                let widths = crate::table_layout::row_widths(
                                    &placement.widths,
                                    view.model.row_columns(row),
                                );
                                let end = selected_columns.end.min(widths.len());
                                if selected_columns.start < end {
                                    let left = outer.left()
                                        + 0.5
                                        + widths[..selected_columns.start].iter().sum::<f32>();
                                    let area = egui::Rect::from_min_size(
                                        egui::pos2(left, top),
                                        egui::vec2(
                                            widths[selected_columns.start..end].iter().sum(),
                                            placement.heights[row],
                                        ),
                                    );
                                    extent |= area;
                                    ui.painter()
                                        .rect_filled(area, 0, accent.gamma_multiply(0.15));
                                    if !reduced_rows.is_empty() {
                                        ui.painter().rect_stroke(
                                            area,
                                            0,
                                            egui::Stroke::new(1.0, accent),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                }
                                top += placement.heights[row];
                            }
                            if reduced_rows.is_empty() {
                                ui.painter().rect_stroke(
                                    extent,
                                    0,
                                    egui::Stroke::new(2.0, accent),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("edit-table-selection:{table}"),
                                extent.intersect(ui.clip_rect()),
                            );
                        }
                        let hovered = ui
                            .input(|input| input.pointer.hover_pos())
                            .filter(|pointer| outer.expand(6.0).contains(*pointer))
                            .map(|pointer| {
                                cell_under(
                                    outer,
                                    &placement.widths,
                                    &placement.heights,
                                    &view.model,
                                    pointer,
                                )
                            });
                        let mut picked: Option<(bool, usize, bool, egui::Response)> = None;
                        let mut edge = outer.left();
                        let grip_top = reduced_rows.iter().fold(outer.top() + 0.5, |y, row| {
                            if (row.min - y).abs() < 0.01 {
                                row.max
                            } else {
                                y
                            }
                        });
                        for column in 0..columns {
                            if grip_top >= outer.bottom() - 1.0 {
                                break;
                            }
                            let width = placement.widths[column];
                            let rect = egui::Rect::from_center_size(
                                egui::pos2(edge + width / 2.0, grip_top + 3.5),
                                egui::vec2(28.0, 7.0),
                            );
                            edge += width;
                            let whole = ranges
                                .as_ref()
                                .is_some_and(|(r, c)| r.len() == rows && c.contains(&column));
                            if let Some(response) = grip(
                                ui,
                                id.with(("table-column-grip", table, column)),
                                rect,
                                hovered.is_some_and(|cell| cell.1 == column),
                                whole,
                                format!("edit-table-column-grip:{table}:{column}"),
                            ) {
                                let response = response.on_hover_text("Select column");
                                if response.clicked() || response.secondary_clicked() && !whole {
                                    picked = Some((true, column, true, response));
                                } else if response.context_menu_opened()
                                    || response.secondary_clicked()
                                {
                                    picked = picked.or(Some((true, column, false, response)));
                                }
                            }
                        }
                        let mut edge = outer.top();
                        for row in 0..rows {
                            let height = placement.heights[row];
                            let rect = egui::Rect::from_center_size(
                                egui::pos2(outer.left() + 4.0, edge + height / 2.0),
                                egui::vec2(7.0, 22.0),
                            );
                            edge += height;
                            let whole = ranges
                                .as_ref()
                                .is_some_and(|(r, c)| c.len() == columns && r.contains(&row));
                            if let Some(response) = grip(
                                ui,
                                id.with(("table-row-grip", table, row)),
                                rect,
                                hovered.is_some_and(|cell| cell.0 == row),
                                whole,
                                format!("edit-table-row-grip:{table}:{row}"),
                            ) {
                                let response = response.on_hover_text("Select row");
                                if response.clicked() || response.secondary_clicked() && !whole {
                                    picked = Some((false, row, true, response));
                                } else if response.context_menu_opened()
                                    || response.secondary_clicked()
                                {
                                    picked = picked.or(Some((false, row, false, response)));
                                }
                            }
                        }
                        if let Some((column_grip, line, select, response)) = picked {
                            if select {
                                let shift = ui.input(|input| input.modifiers.shift);
                                let anchor = chosen
                                    .filter(|_| shift)
                                    .map(|selection| selection.anchor)
                                    .unwrap_or(if column_grip { (0, line) } else { (line, 0) });
                                self.selection = Some(Selection {
                                    table,
                                    anchor: if column_grip {
                                        (0, anchor.1)
                                    } else {
                                        (anchor.0, 0)
                                    },
                                    head: if column_grip {
                                        (rows - 1, line)
                                    } else {
                                        (line, columns - 1)
                                    },
                                });
                                self.drag = None;
                                menu_focus = Some(if column_grip {
                                    (table, 0, line)
                                } else {
                                    (table, line, 0)
                                });
                            }
                            let current =
                                self.selection.filter(|selection| selection.table == table);
                            response.context_menu(|ui| {
                                crate::theme::menu_style(ui);
                                let Some(selection) = current else {
                                    return;
                                };
                                let (chosen_rows, chosen_columns) = selection.ranges(rows, columns);
                                if !column_grip && chosen_rows.len() == 1 {
                                    if let Some(action) =
                                        controls::row_menu(ui, &view.model, chosen_rows.start)
                                    {
                                        edit = Some((table, action));
                                        clear_selection = true;
                                        menu_focus = Some((table, chosen_rows.start, 0));
                                    }
                                    ui.separator();
                                }
                                let mut pick =
                                    |ui: &mut egui::Ui,
                                     label: &str,
                                     enabled: bool,
                                     value: Option<Action>| {
                                        let response =
                                            ui.add_enabled(enabled, egui::Button::new(label));
                                        crate::ui_probe::record(
                                            ui.ctx(),
                                            format!("table-action:{label}"),
                                            response.rect,
                                        );
                                        if response.clicked() {
                                            match value {
                                                Some(value) => {
                                                    let keep =
                                                        matches!(value, Action::Clear { .. });
                                                    edit = Some((table, value));
                                                    clear_selection |= !keep;
                                                }
                                                None => ui.ctx().copy_text(view.model.copy(
                                                    &tab.document.text,
                                                    chosen_rows.clone(),
                                                    chosen_columns.clone(),
                                                )),
                                            }
                                            menu_focus = Some((
                                                table,
                                                chosen_rows.start,
                                                chosen_columns.start,
                                            ));
                                            ui.close();
                                        }
                                    };
                                pick(ui, "Copy", true, None);
                                pick(
                                    ui,
                                    "Clear contents",
                                    true,
                                    Some(Action::Clear {
                                        rows: chosen_rows.clone(),
                                        columns: chosen_columns.clone(),
                                    }),
                                );
                                ui.separator();
                                if column_grip {
                                    pick(
                                        ui,
                                        "Insert column left",
                                        true,
                                        Some(Action::InsertColumn(chosen_columns.start)),
                                    );
                                    pick(
                                        ui,
                                        "Insert column right",
                                        true,
                                        Some(Action::InsertColumn(chosen_columns.end)),
                                    );
                                    pick(
                                        ui,
                                        if chosen_columns.len() > 1 {
                                            "Delete columns"
                                        } else {
                                            "Delete column"
                                        },
                                        chosen_columns.len() < columns,
                                        Some(Action::RemoveColumns(chosen_columns.clone())),
                                    );
                                    ui.separator();
                                    for (label, alignment) in [
                                        ("Align left", pulldown_cmark::Alignment::Left),
                                        ("Align center", pulldown_cmark::Alignment::Center),
                                        ("Align right", pulldown_cmark::Alignment::Right),
                                    ] {
                                        pick(
                                            ui,
                                            label,
                                            chosen_columns.len() == 1,
                                            Some(Action::Align {
                                                column: chosen_columns.start,
                                                alignment,
                                            }),
                                        );
                                    }
                                    pick(
                                        ui,
                                        "Sort ascending",
                                        chosen_columns.len() == 1,
                                        Some(Action::Sort {
                                            column: chosen_columns.start,
                                            descending: false,
                                        }),
                                    );
                                    pick(
                                        ui,
                                        "Sort descending",
                                        chosen_columns.len() == 1,
                                        Some(Action::Sort {
                                            column: chosen_columns.start,
                                            descending: true,
                                        }),
                                    );
                                } else {
                                    pick(
                                        ui,
                                        "Insert row above",
                                        true,
                                        Some(Action::InsertRow(chosen_rows.start)),
                                    );
                                    pick(
                                        ui,
                                        "Insert row below",
                                        true,
                                        Some(Action::InsertRow(chosen_rows.end)),
                                    );
                                    pick(
                                        ui,
                                        if chosen_rows.len() > 1 {
                                            "Delete rows"
                                        } else {
                                            "Delete row"
                                        },
                                        chosen_rows.start > 0,
                                        Some(Action::RemoveRows(chosen_rows.clone())),
                                    );
                                }
                            });
                        }
                        crate::table_layout::handles(
                            ui,
                            &tab.document.path,
                            table,
                            outer,
                            &placement.widths,
                            placement.available,
                            &reduced_rows,
                        );
                        let strip = egui::vec2(outer.width(), EDGE_SIZE);
                        let top = egui::Rect::from_min_size(
                            allocation.min,
                            egui::vec2(outer.width(), TOP_HEIGHT),
                        );
                        let titled = placement.title_height > 0.0;
                        let header_hovered = !egui::Popup::is_any_open(ui.ctx())
                            && (hovered.is_some_and(|cell| cell.0 == 0)
                                || ui.input(|i| {
                                    i.pointer
                                        .hover_pos()
                                        .is_some_and(|p| top.contains(p) || title_rect.contains(p))
                                }));
                        let mut row_button = top;
                        let mut title_button = top;
                        if !titled {
                            row_button.max.x = top.center().x;
                            title_button.min.x = top.center().x;
                        }
                        for edge in Edge::ALL {
                            let button = match edge {
                                Edge::Bottom => {
                                    egui::Rect::from_min_size(outer.left_bottom(), strip)
                                }
                                Edge::Right => egui::Rect::from_min_size(
                                    outer.right_top(),
                                    egui::vec2(EDGE_SIZE, outer.height()),
                                ),
                                Edge::Top => row_button,
                                Edge::Title if titled => continue,
                                Edge::Title => title_button,
                            };
                            if !edge_button(
                                ui,
                                edge.id(id, table),
                                table,
                                button,
                                edge,
                                header_hovered,
                            ) {
                                continue;
                            }
                            let (action, focus) = match edge {
                                Edge::Bottom => (Action::InsertRow(rows), (table, rows, 0)),
                                Edge::Right => (Action::InsertColumn(columns), (table, 0, columns)),
                                Edge::Top => (Action::InsertRow(0), (table, 0, 0)),
                                Edge::Title => {
                                    title_request = Some(table);
                                    continue;
                                }
                            };
                            insertion = Some((table, action));
                            menu_focus = Some(focus);
                            clear_selection = true;
                        }
                    });
            });
        }
        if follow.is_none() && edit.is_none() && insertion.is_none() {
            follow = self.link_click(ui, &link_cells, &events);
        } else {
            self.link_press = None;
            self.pending_link = None;
        }
        // A press outside every table ends the range; handles and menus keep it.
        let outside = ui.input(|input| {
            input.pointer.any_pressed()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|pointer| !table_areas.iter().any(|area| area.contains(pointer)))
        });
        if clear_selection || outside && !keep_selection && !egui::Popup::is_any_open(ui.ctx()) {
            self.selection = None;
        }
        if let Some((table, action)) = edit {
            self.apply(ui, tab, id, table, action);
            if separate_edit {
                checkpoint(ui.ctx(), id, &tab.document.text);
            }
        }
        if let Some((table, action)) = insertion {
            // A queued cell edit must reach the document before its structure
            // changes; refresh offsets rather than discarding that input.
            if let Some(model) = rustidian::editor::Markdown::parse(&tab.document.text)
                .tables
                .get(table)
            {
                self.views[table].model = model.clone();
                self.apply(ui, tab, id, table, action);
            }
        }
        if let Some(table) = title_request {
            checkpoint(ui.ctx(), id, &tab.document.text);
            self.title = Some(TitleEdit::new(table, &self.views[table].model.title));
            self.selection = None;
            self.focus = None;
            menu_focus = None;
            ui.memory_mut(|m| m.request_focus(TitleEdit::id(id, table)));
            ui.ctx().request_repaint();
        }
        if let Some((table, row, column)) = menu_focus
            && let Some(model) = rustidian::editor::Markdown::parse(&tab.document.text)
                .tables
                .get(table)
        {
            let row = row.min(model.rows.len() - 1);
            let key = (table, row, column.min(model.row_columns(row) - 1));
            if menu_restore {
                self.focus_restore = Some(key);
            } else {
                self.focus = Some(key);
            }
        }
        if let Some(((table, row, column), direction)) = navigation {
            let model = &self.views[table].model;
            let columns = model.row_columns(row);
            let rows = model.rows.len();
            let destination = match direction {
                TableAction::Previous if column > 0 => Some((table, row, column - 1)),
                TableAction::Previous if row > 0 => {
                    Some((table, row - 1, model.row_columns(row - 1) - 1))
                }
                TableAction::Next if column + 1 < columns => Some((table, row, column + 1)),
                TableAction::Next if row + 1 < rows => Some((table, row + 1, 0)),
                TableAction::Next => {
                    // A changed cell invalidates the original offsets; parse once before the insertion.
                    let models = rustidian::editor::Markdown::parse(&tab.document.text).tables;
                    if let Some(model) = models.get(table) {
                        self.views[table].model = model.clone();
                    }
                    self.apply(ui, tab, id, table, Action::InsertRow(rows));
                    Some((table, rows, 0))
                }
                TableAction::ArrowUp if row > 0 => Some((table, row - 1, column)),
                TableAction::ArrowDown if row + 1 < rows => Some((table, row + 1, column)),
                TableAction::ArrowUp | TableAction::ArrowDown => {
                    exit = placements
                        .iter()
                        .find(|placement| placement.ordinal == table)
                        .map(|placement| {
                            if direction == TableAction::ArrowUp {
                                placement.characters.start.saturating_sub(1)
                            } else {
                                placement.characters.end
                            }
                        });
                    None
                }
                TableAction::ArrowLeft if column > 0 => Some((table, row, column - 1)),
                TableAction::ArrowRight if column + 1 < columns => Some((table, row, column + 1)),
                TableAction::ArrowLeft | TableAction::ArrowRight => {
                    exit = placements
                        .iter()
                        .find(|placement| placement.ordinal == table)
                        .map(|placement| {
                            if direction == TableAction::ArrowLeft {
                                placement.characters.start.saturating_sub(1)
                            } else {
                                placement.characters.end
                            }
                        });
                    None
                }
                TableAction::Left if column > 0 => Some((table, row, column - 1)),
                TableAction::Right if column + 1 < columns => Some((table, row, column + 1)),
                TableAction::Up if row > 0 => Some((table, row - 1, column)),
                TableAction::Down if row + 1 < rows => Some((table, row + 1, column)),
                TableAction::Left
                | TableAction::Right
                | TableAction::Up
                | TableAction::Down
                | TableAction::Follow => None,
                TableAction::Previous => {
                    exit = Some(
                        placements
                            .iter()
                            .find(|placement| placement.ordinal == table)
                            .map_or(0, |placement| placement.characters.start.saturating_sub(1)),
                    );
                    None
                }
            };
            if destination.is_some() || exit.is_some() {
                checkpoint(ui.ctx(), id, &tab.document.text);
                self.selection = None;
            }
            self.focus = destination.map(|(table, row, column)| {
                let model = &self.views[table].model;
                (
                    table,
                    row,
                    if row < model.rows.len() {
                        column.min(model.row_columns(row) - 1)
                    } else {
                        column
                    },
                )
            });
            ui.ctx().request_repaint();
        }
        if let Some(character) = exit {
            self.exit = Some(character);
            self.focus = None;
            ui.ctx().request_repaint();
        }
        if let Some(error) = self.error.take() {
            crate::notices::report(ui.ctx(), error);
        }
        follow
    }

    fn link_click(
        &mut self,
        ui: &egui::Ui,
        cells: &[LinkCell],
        events: &[egui::Event],
    ) -> Option<String> {
        if self.link_press.is_none() && self.pending_link.is_none() && cells.is_empty() {
            return None;
        }
        let options = ui.ctx().options(|options| options.input_options);
        let now = ui.input(|input| input.time);
        let hit = |pos: egui::Pos2| {
            cells.iter().find(|cell| {
                let local = ui
                    .ctx()
                    .layer_transform_from_global(cell.layer)
                    .map_or(pos, |transform| transform * pos);
                cell.rect.contains(local) && ui.ctx().layer_id_at(pos) == Some(cell.layer)
            })
        };
        for event in events {
            match event {
                egui::Event::PointerMoved(pos) => {
                    if let Some(press) = &mut self.link_press {
                        press.moved |= press.origin.distance(*pos) > options.max_click_dist;
                    }
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers,
                } => {
                    let pending = self.pending_link.take();
                    self.link_press = hit(*pos)
                        .filter(|_| modifiers.matches_exact(egui::Modifiers::NONE))
                        .map(|cell| LinkPress {
                            key: cell.key,
                            origin: *pos,
                            moved: false,
                            double: pending.is_some_and(|previous| {
                                previous.key == cell.key
                                    && now <= previous.deadline
                                    && previous.position.distance(*pos) <= options.max_click_dist
                            }),
                        });
                }
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers,
                } => {
                    if let Some(press) = self.link_press.take()
                        && !press.double
                        && !press.moved
                        && press.origin.distance(*pos) <= options.max_click_dist
                        && modifiers.matches_exact(egui::Modifiers::NONE)
                        && let Some(cell) = hit(*pos).filter(|cell| cell.key == press.key)
                    {
                        // A single click opens after the double-click interval; a second
                        // press cancels navigation and leaves TextEdit to select the word.
                        self.pending_link = Some(PendingLink {
                            key: cell.key,
                            target: cell.target.clone(),
                            position: *pos,
                            deadline: now + options.max_double_click_delay,
                        });
                    }
                }
                egui::Event::PointerGone => self.link_press = None,
                egui::Event::PointerButton { .. }
                | egui::Event::Key { pressed: true, .. }
                | egui::Event::Text(_)
                | egui::Event::Paste(_)
                | egui::Event::Cut
                | egui::Event::Copy
                | egui::Event::Ime(_)
                | egui::Event::WindowFocused(false) => {
                    self.link_press = None;
                    self.pending_link = None;
                }
                _ => {}
            }
        }
        if let Some(pending) = &self.pending_link {
            if now >= pending.deadline {
                return self.pending_link.take().map(|link| link.target);
            }
            ui.ctx()
                .request_repaint_after_secs((pending.deadline - now) as f32);
        }
        None
    }

    /// While a cell range is selected, copy, cut, Delete/Backspace and Escape act on the range.
    fn selection_keys(&mut self, ui: &egui::Ui, tab: &mut Tab) {
        let Some(selection) = self.selection else {
            return;
        };
        let Some(view) = self.views.get(selection.table) else {
            self.selection = None;
            return;
        };
        let (rows, columns) = selection.ranges(view.cells.len(), view.model.alignments.len());
        let (mut copy, mut clear, mut cancel) = (false, false, false);
        let mut delete_key = false;
        ui.input_mut(|input| {
            input.events.retain(|event| match event {
                egui::Event::Copy => {
                    copy = true;
                    false
                }
                egui::Event::Cut => {
                    (copy, clear) = (true, true);
                    false
                }
                egui::Event::Key {
                    key: Key::Backspace | Key::Delete,
                    pressed: true,
                    ..
                } => {
                    (clear, delete_key) = (true, true);
                    false
                }
                egui::Event::Key {
                    key: Key::Escape,
                    pressed: true,
                    ..
                } => {
                    cancel = true;
                    false
                }
                egui::Event::Text(_) | egui::Event::Paste(_) => {
                    cancel = true;
                    true
                }
                _ => true,
            })
        });
        if copy {
            ui.ctx().copy_text(
                view.model
                    .copy(&tab.document.text, rows.clone(), columns.clone()),
            );
        }
        if clear
            && let Some(model) = rustidian::editor::Markdown::parse(&tab.document.text)
                .tables
                .get(selection.table)
        {
            self.views[selection.table].model = model.clone();
            self.draft = None;
            let id = self.owner.unwrap_or(egui::Id::NULL);
            // Delete or Backspace over whole body rows removes the rows, as Delete rows in
            // the menu does; the header row and partial ranges only lose their contents.
            let whole_rows = delete_key
                && rows.start > 0
                && columns.len() == self.views[selection.table].model.alignments.len();
            let action = if whole_rows {
                self.selection = None;
                Action::RemoveRows(rows)
            } else {
                Action::Clear { rows, columns }
            };
            self.apply(ui, tab, id, selection.table, action);
        }
        if cancel {
            self.selection = None;
        }
    }

    fn apply(&mut self, ui: &egui::Ui, tab: &mut Tab, id: egui::Id, table: usize, action: Action) {
        let structural = !matches!(action, Action::Cell { .. } | Action::SetTitle(_));
        if structural {
            checkpoint(ui.ctx(), id, &tab.document.text);
        }
        let before = tab.document.text.clone();
        let mut next_draft = None;
        let result = if let Action::Cell { row, column, text } = action {
            let key = (table, row, column);
            let tracked = self
                .draft
                .as_ref()
                .filter(|draft| draft.key == key)
                .map(|draft| &draft.cell);
            self.views[table]
                .model
                .edit_cell(&mut tab.document.text, row, column, text, tracked)
                .map(|cell| {
                    next_draft = Some(Draft { key, cell });
                })
        } else {
            self.views[table]
                .model
                .apply(&mut tab.document.text, action)
        };
        match result {
            Ok(()) => {
                self.draft = next_draft;
                self.error = None;
                if before != tab.document.text {
                    tab.edited();
                    if structural {
                        checkpoint(ui.ctx(), id, &tab.document.text);
                    } else {
                        feed_history(ui.ctx(), id, &tab.document.text);
                    }
                    ui.ctx().request_repaint();
                }
            }
            Err(error) => self.error = Some(error.into()),
        }
    }
}

fn feed_history(ctx: &egui::Context, id: egui::Id, text: &str) {
    let state = TextEditState::load(ctx, id).unwrap_or_default();
    state.feed_undo_state(ctx.input(|input| input.time), text);
    state.store(ctx, id);
}

pub(crate) fn checkpoint(ctx: &egui::Context, id: egui::Id, text: &str) {
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    let cursor = state.cursor.char_range().unwrap_or_default();
    let mut undoer = state.undoer();
    undoer.add_undo(&(cursor, text.to_owned()));
    state.set_undoer(undoer);
    state.store(ctx, id);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn table_navigation_preserves_the_text_after_each_action_for_its_destination() {
        let mut events = vec![
            egui::Event::Text("first".into()),
            key(Key::Tab, egui::Modifiers::NONE),
            egui::Event::Text("second".into()),
            key(Key::J, egui::Modifiers::COMMAND),
            egui::Event::Text("third".into()),
            key(Key::S, egui::Modifiers::COMMAND),
        ];
        let mut deferred = Vec::new();
        assert_eq!(
            take_action(&mut events, &mut deferred, (false, false), (false, false)),
            Some(TableAction::Next)
        );
        assert_eq!(events, vec![egui::Event::Text("first".into())]);
        assert_eq!(deferred.len(), 4);
        events = std::mem::take(&mut deferred);
        assert_eq!(
            take_action(&mut events, &mut deferred, (false, false), (false, false)),
            Some(TableAction::Down)
        );
        assert_eq!(events, vec![egui::Event::Text("second".into())]);
        assert_eq!(
            deferred,
            vec![
                egui::Event::Text("third".into()),
                key(Key::S, egui::Modifiers::COMMAND)
            ]
        );
    }

    #[test]
    fn boundary_arrow_keys_become_directional_table_actions() {
        for (key_value, vertical, horizontal, expected) in [
            (
                Key::ArrowUp,
                (true, false),
                (false, false),
                Some(TableAction::ArrowUp),
            ),
            (
                Key::ArrowDown,
                (false, true),
                (false, false),
                Some(TableAction::ArrowDown),
            ),
            (
                Key::ArrowLeft,
                (false, false),
                (true, false),
                Some(TableAction::ArrowLeft),
            ),
            (
                Key::ArrowRight,
                (false, false),
                (false, true),
                Some(TableAction::ArrowRight),
            ),
            (Key::ArrowUp, (false, true), (false, false), None),
            (Key::ArrowDown, (true, false), (false, false), None),
            (Key::ArrowLeft, (false, false), (false, true), None),
            (Key::ArrowRight, (false, false), (true, false), None),
        ] {
            let mut events = vec![
                key(key_value, egui::Modifiers::NONE),
                egui::Event::Text("after".into()),
            ];
            let original = events.clone();
            let mut deferred = Vec::new();
            assert_eq!(
                take_action(&mut events, &mut deferred, vertical, horizontal),
                expected
            );
            if expected.is_some() {
                assert!(events.is_empty());
                assert_eq!(deferred, vec![egui::Event::Text("after".into())]);
            } else {
                assert_eq!(events, original);
                assert!(deferred.is_empty());
            }
        }
    }

    #[test]
    fn command_arrow_keys_become_directional_table_movement_anywhere_in_a_cell() {
        for (key_value, expected) in [
            (Key::ArrowLeft, TableAction::Left),
            (Key::ArrowDown, TableAction::Down),
            (Key::ArrowUp, TableAction::Up),
            (Key::ArrowRight, TableAction::Right),
        ] {
            let mut events = vec![
                key(key_value, egui::Modifiers::COMMAND),
                egui::Event::Text("after".into()),
            ];
            let mut deferred = Vec::new();
            assert_eq!(
                take_action(&mut events, &mut deferred, (false, false), (false, false)),
                Some(expected)
            );
            assert!(events.is_empty());
            assert_eq!(deferred, vec![egui::Event::Text("after".into())]);
        }
    }

    #[test]
    fn command_hjkl_becomes_directional_table_movement() {
        for (key_value, expected) in [
            (Key::H, TableAction::Left),
            (Key::J, TableAction::Down),
            (Key::K, TableAction::Up),
            (Key::L, TableAction::Right),
        ] {
            let mut events = vec![
                key(key_value, egui::Modifiers::COMMAND),
                egui::Event::Text("after".into()),
            ];
            let mut deferred = Vec::new();
            assert_eq!(
                take_action(&mut events, &mut deferred, (false, false), (false, false)),
                Some(expected)
            );
            assert!(events.is_empty());
            assert_eq!(deferred, vec![egui::Event::Text("after".into())]);
        }
    }

    #[test]
    fn plain_hjkl_text_does_not_hide_a_following_table_action() {
        let mut events = vec![
            key(Key::H, egui::Modifiers::NONE),
            egui::Event::Text("h".into()),
            key(Key::Tab, egui::Modifiers::NONE),
            egui::Event::Text("after".into()),
        ];
        let mut deferred = Vec::new();
        assert_eq!(
            take_action(&mut events, &mut deferred, (false, false), (false, false)),
            Some(TableAction::Next)
        );
        assert_eq!(
            events,
            vec![
                key(Key::H, egui::Modifiers::NONE),
                egui::Event::Text("h".into())
            ]
        );
        assert_eq!(deferred, vec![egui::Event::Text("after".into())]);
    }

    #[test]
    fn both_enter_keys_stay_in_the_cell_input() {
        let mut events = vec![
            key(Key::Enter, egui::Modifiers::NONE),
            key(Key::Enter, egui::Modifiers::SHIFT),
        ];
        let original = events.clone();
        let mut deferred = Vec::new();
        assert_eq!(
            take_action(&mut events, &mut deferred, (false, false), (false, false)),
            None
        );
        assert_eq!(events, original);
        assert!(deferred.is_empty());
    }

    #[test]
    fn table_actions_use_exact_modifiers_and_never_skip_an_earlier_action() {
        for (key_value, modifiers, expected) in [
            (
                Key::Tab,
                egui::Modifiers::SHIFT,
                Some(TableAction::Previous),
            ),
            (
                Key::Enter,
                egui::Modifiers::COMMAND,
                Some(TableAction::Follow),
            ),
            (Key::Tab, egui::Modifiers::ALT, None),
            (Key::Enter, egui::Modifiers::NONE, None),
            (Key::Enter, egui::Modifiers::SHIFT, None),
            (
                Key::Enter,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                None,
            ),
        ] {
            let mut events = vec![
                key(key_value, modifiers),
                key(Key::Tab, egui::Modifiers::NONE),
            ];
            let original = events.clone();
            let mut deferred = Vec::new();
            assert_eq!(
                take_action(&mut events, &mut deferred, (false, false), (false, false)),
                expected
            );
            if expected.is_none() {
                assert_eq!(events, original);
                assert!(deferred.is_empty());
            }
            if expected == Some(TableAction::Follow) {
                assert_eq!(events, vec![key(Key::Tab, egui::Modifiers::NONE)]);
                assert!(deferred.is_empty());
            }
        }
    }
}
