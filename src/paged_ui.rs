use eframe::egui::{self, RichText, ScrollArea, TextEdit};
use rustidian::{paged::Pages, tab::Tab};

pub fn show(ui: &mut egui::Ui, tab: &mut Tab) -> bool {
    tab.document.finish_loading();
    if let Some(load) = tab.document.loading() {
        if let Some(Err(error)) = load.result.get() {
            ui.label(format!("Cannot open this file. {error}"));
        } else {
            ui.label("Opening file…");
            if let Some(text) = load.preview.get() {
                ScrollArea::vertical().show(ui, |ui| {
                    ui.label(RichText::new(text).monospace());
                });
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(32));
        }
        return true;
    }
    let text = &tab.document.text;
    if tab.pages.is_none()
        && (text.len() < rustidian::paged::THRESHOLD
            || rustidian::excalidraw::is_drawing(&tab.document.path, text))
    {
        return false;
    }
    let id = ui
        .scope_id()
        .with(("large-file", tab.id(), tab.editor_path()));
    let pages = tab.pages.get_or_insert_with(|| Pages::new(text));
    if pages.ends.last() != Some(&text.len()) {
        *pages = Pages::new(text);
    }
    let last = pages.ends.len() - 1;
    ui.add_space(crate::theme::space::S);
    ui.horizontal_wrapped(|ui| {
        ui.add_space(crate::theme::space::S);
        let current = pages.index;
        for (name, label, target) in [
            ("first", "First", 0),
            ("previous", "Previous", current.saturating_sub(1)),
            ("next", "Next", (current + 1).min(last)),
            ("last", "Last", last),
        ] {
            let button = ui.add_enabled(target != current, egui::Button::new(label));
            crate::ui_probe::record(ui.ctx(), format!("large-file-{name}"), button.rect);
            if button.clicked() {
                pages.index = target;
            }
        }
        ui.weak(format!(
            "Page {} of {} · Plain text",
            pages.index + 1,
            last + 1
        ));
    });
    ui.add_space(crate::theme::space::S);
    let index = pages.index;
    let start = if index == 0 { 0 } else { pages.ends[index - 1] };
    let end = pages.ends[index];
    let Some(slice) = text.get(start..end) else {
        tab.pages = None;
        ui.ctx().request_repaint();
        return true;
    };
    let mut page = slice.to_owned();
    let font = egui::FontId::monospace(crate::theme::document_size(ui, 16.0));
    let changed = ScrollArea::vertical()
        .id_salt(id.with(index))
        .show(ui, |ui| {
            let response = ui.add(
                TextEdit::multiline(&mut page)
                    .id(id.with(("text", index)))
                    .font(font)
                    .frame(egui::Frame::NONE.inner_margin(crate::theme::space::S))
                    .desired_rows(12)
                    .desired_width(f32::INFINITY),
            );
            crate::ui_probe::record(
                ui.ctx(),
                "large-file-editor",
                response.rect.intersect(ui.clip_rect()),
            );
            response.changed()
        })
        .inner;
    if changed {
        tab.document.text.replace_range(start..end, &page);
        for boundary in &mut pages.ends[index..] {
            *boundary = *boundary - (end - start) + page.len();
        }
        tab.edited();
    }
    true
}
