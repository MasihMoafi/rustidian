//! An editable draft belongs to its chat. The terminal transcript is read-only.
use super::*;

pub(super) fn item(ui: &mut egui::Ui, name: &str, key: &str, enabled: bool) -> bool {
    let button = ui.add_enabled(enabled, egui::Button::new(name).shortcut_text(key));
    ui_probe::record(ui.ctx(), format!("chat-menu:{name}"), button.rect);
    if button.clicked() {
        ui.close();
        true
    } else {
        false
    }
}

pub(super) fn id(number: usize) -> egui::Id {
    egui::Id::unique(("chat-draft", number))
}

const SEND: &str = "Send";

pub(super) fn send_size(ui: &mut egui::Ui) -> egui::Vec2 {
    let mut measure = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("measure-send")
            .invisible()
            .sizing_pass(),
    );
    measure.button(SEND).rect.size()
}

pub(super) fn show(ui: &mut egui::Ui, chat: &mut Chat, send_width: f32) {
    let Some(session) = chat.session.as_mut() else {
        return;
    };
    if session.exit().is_some() {
        return;
    }
    let id = id(chat.number);
    ui.horizontal(|ui| {
        let field = egui::TextEdit::singleline(&mut chat.draft)
            .id(id)
            .desired_width(ui.available_width() - ui.spacing().item_spacing.x - send_width)
            .hint_text("Write a message…")
            .show(ui);
        let response = field.response;
        ui_probe::record(ui.ctx(), "chat-draft", response.rect);
        if response.has_focus() {
            chat.selection = None;
        }
        // A secondary click can move the text cursor before the menu opens.
        // Keep the draft selection from the last editing frame through the click.
        let menu = response.context_menu_opened()
            || response.secondary_clicked()
            || ui.input(|i| i.pointer.secondary_down());
        if !menu && (response.has_focus() || response.changed()) {
            chat.draft_selection = field.state.cursor.char_range();
        }
        let range = chat
            .draft_selection
            .map(|r| r.as_sorted_char_range())
            .filter(|r| !r.is_empty());
        if let Some(selected) = &range {
            ui_probe::metric(
                ui.ctx(),
                "draft-selected",
                (selected.end.0 - selected.start.0) as f32,
            );
        }
        response.context_menu(|ui| {
            theme::menu_style(ui);
            let cut = item(ui, "Cut", "Ctrl+X", range.is_some());
            if cut || item(ui, "Copy", "Ctrl+C", range.is_some()) {
                if let Some(range) = &range {
                    let offset = |index| {
                        chat.draft
                            .char_indices()
                            .nth(index)
                            .map_or(chat.draft.len(), |(i, _)| i)
                    };
                    let (start, end) = (offset(range.start.0), offset(range.end.0));
                    ui.ctx().copy_text(chat.draft[start..end].to_string());
                    if cut {
                        chat.draft.replace_range(start..end, "");
                        let mut state = field.state.clone();
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(
                                egui::text::CCursor::new(range.start.0),
                            )));
                        chat.draft_selection = state.cursor.char_range();
                        state.store(ui.ctx(), id);
                    }
                }
                response.request_focus();
            }
            if item(ui, "Paste", "Ctrl+V", true) {
                let mut state = field.state.clone();
                state.cursor.set_char_range(chat.draft_selection);
                state.store(ui.ctx(), id);
                response.request_focus();
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            if item(ui, "Select all", "Ctrl+A", !chat.draft.is_empty()) {
                let mut state = field.state.clone();
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(chat.draft.chars().count()),
                    )));
                chat.draft_selection = state.cursor.char_range();
                state.store(ui.ctx(), id);
                response.request_focus();
            }
        });
        let send = ui.add_enabled(!chat.draft.trim().is_empty(), egui::Button::new(SEND));
        ui_probe::record(ui.ctx(), "chat-send", send.rect);
        if (send.clicked() || response.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
            && !chat.draft.trim().is_empty()
        {
            let text: String = chat.draft.chars().filter(|c| !c.is_control()).collect();
            if !text.trim().is_empty() {
                let mut bytes = pasted(&text, session.lock().screen().bracketed_paste());
                bytes.push(b'\r');
                session.write(bytes);
                chat.used = true;
                chat.draft.clear();
                chat.draft_selection = None;
                response.request_focus();
            }
        }
    });
}
