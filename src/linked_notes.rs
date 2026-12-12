//! Both directions share a reading view. Keep the source span for incoming
//! jumps and the original destination (including its fragment) for outgoing ones.
use crate::{theme, ui_probe};
use eframe::egui::{self, RichText};
use rustidian::vault::LinkedMention;

fn reference(ui: &mut egui::Ui, mention: &LinkedMention) -> egui::Response {
    let muted = egui::TextFormat {
        font_id: egui::FontId::proportional(12.0),
        color: ui.visuals().weak_text_color(),
        ..Default::default()
    };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (ui.available_width() - 12.0).max(24.0);
    job.append(&format!("{}  ", mention.line), 0.0, muted.clone());
    let body = egui::TextFormat {
        color: ui.visuals().text_color(),
        ..muted
    };
    job.append(&mention.before, 0.0, body.clone());
    job.append(
        &mention.label().replace(['\r', '\n'], " "),
        0.0,
        egui::TextFormat {
            color: theme::accent(ui),
            ..body.clone()
        },
    );
    job.append(&mention.after, 0.0, body);
    ui.add(egui::Button::new(job).frame_when_inactive(false))
}

pub(super) fn incoming(ui: &mut egui::Ui, mentions: Vec<LinkedMention>) -> Option<LinkedMention> {
    let count = ui.label(
        RichText::new(format!("Links to this note  ·  {}", mentions.len()))
            .size(13.0)
            .strong(),
    );
    ui_probe::record(
        ui.ctx(),
        format!("backlink-count:{}", mentions.len()),
        count.rect,
    );
    if mentions.is_empty() {
        ui.label(
            RichText::new("No other note links here yet.")
                .size(12.0)
                .weak(),
        );
    }
    let mut previous_source = None;
    let mut selected = None;
    for mention in mentions {
        let first = previous_source.as_ref() != Some(&mention.path);
        let source = mention.path.display();
        if first {
            ui.add_space(theme::space::S);
            ui.label(
                RichText::new(rustidian::paths::display_path(&mention.path))
                    .size(13.0)
                    .strong(),
            );
            previous_source = Some(mention.path.clone());
        }
        let row = reference(ui, &mention).on_hover_text(source.to_string());
        let label = mention.label().replace(['\r', '\n'], " ");
        ui_probe::record(ui.ctx(), format!("backlink-label:{label}"), row.rect);
        ui_probe::record(
            ui.ctx(),
            format!("backlink-mention:{source}:{}", mention.range.start),
            row.rect,
        );
        if first {
            ui_probe::record(ui.ctx(), format!("backlink:{source}"), row.rect);
        }
        if theme::link_clicked(&row) {
            selected = Some(mention);
        }
        ui.add_space(theme::space::XS);
    }
    selected
}

pub(super) fn outgoing(ui: &mut egui::Ui, links: Vec<(String, LinkedMention)>) -> Option<String> {
    ui.label(
        RichText::new(format!("Links from this note  ·  {}", links.len()))
            .size(13.0)
            .strong(),
    );
    ui.add_space(theme::space::S);
    if links.is_empty() {
        ui.label(RichText::new("Link a note by typing [[.").size(12.0).weak());
    }
    let mut selected = None;
    for (target, mention) in links {
        let row = reference(ui, &mention).on_hover_text(&target);
        ui_probe::record(ui.ctx(), format!("outgoing:{target}"), row.rect);
        if theme::link_clicked(&row) {
            selected = Some(target);
        }
        ui.add_space(theme::space::XS);
    }
    selected
}
