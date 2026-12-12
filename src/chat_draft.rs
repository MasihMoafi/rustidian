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

pub(super) fn show(ui: &mut egui::Ui, chat: &mut Chat) {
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
            .desired_width((ui.available_width() - 64.0).max(46.0))
            .hint_text("Write a message…")
            .show(ui);
        let response = field.response;
        ui_probe::record(ui.ctx(), "chat-draft", response.rect);
        if response.has_focus() {
            chat.selection = None;
        }
        let range = field
            .state
            .cursor
            .char_range()
            .map(|r| r.as_sorted_char_range())
            .filter(|r| !r.is_empty());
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
                        state.store(ui.ctx(), id);
                    }
                }
                response.request_focus();
            }
            if item(ui, "Paste", "Ctrl+V", true) {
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
                state.store(ui.ctx(), id);
                response.request_focus();
            }
        });
        let send = ui.add_enabled(!chat.draft.trim().is_empty(), egui::Button::new("Send"));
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
                response.request_focus();
            }
        }
    });
}
