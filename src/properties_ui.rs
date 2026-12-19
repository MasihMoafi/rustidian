use eframe::egui::{self, FontId, RichText, TextEdit};
use rustidian::{metadata, tab::Tab};
use serde_yaml_ng::Value;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    List,
    Number,
    Checkbox,
    Other,
}
impl Kind {
    fn icon(self, name: &str) -> crate::theme::Icon {
        use crate::theme::Icon;
        if name.eq_ignore_ascii_case("aliases") {
            return Icon::PropertyAliases;
        }
        if name.eq_ignore_ascii_case("tags") {
            return Icon::PropertyTags;
        }
        match self {
            Self::Text | Self::Other => Icon::PropertyText,
            Self::List => Icon::PropertyList,
            Self::Number => Icon::PropertyNumber,
            Self::Checkbox => Icon::PropertyCheckbox,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::List => "List",
            Self::Number => "Number",
            Self::Checkbox => "Checkbox",
            Self::Other => "Source",
        }
    }
}
struct Field {
    name: String,
    kind: Kind,
    text: String,
    items: Vec<String>,
    new_item: String,
    checked: bool,
    editing: bool,
    focus_edit: bool,
    editing_item: Option<usize>,
    focus_item: Option<usize>,
}
impl Field {
    fn new(name: String, value: &Value) -> Self {
        let is_string_list = value
            .as_sequence()
            .is_some_and(|values| values.iter().all(|value| value.as_str().is_some()));
        let kind = if value.is_bool() {
            Kind::Checkbox
        } else if value.is_number() {
            Kind::Number
        } else if is_string_list
            || matches!(name.as_str(), "aliases" | "tags" | "cssclasses")
                && (value.is_null() || value.is_string())
        {
            Kind::List
        } else if value.is_string() || value.is_null() {
            Kind::Text
        } else {
            Kind::Other
        };
        Self {
            name,
            kind,
            text: value.as_str().map(str::to_owned).unwrap_or_else(|| {
                if value.is_null() {
                    String::new()
                } else {
                    serde_yaml_ng::to_string(value)
                        .unwrap_or_default()
                        .trim()
                        .to_owned()
                }
            }),
            items: if let Some(values) = value.as_sequence() {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            } else {
                value
                    .as_str()
                    .map(|value| vec![value.into()])
                    .unwrap_or_default()
            },
            new_item: String::new(),
            checked: value.as_bool().unwrap_or(false),
            editing: false,
            focus_edit: false,
            editing_item: None,
            focus_item: None,
        }
    }
    fn value(&self) -> Result<Value, String> {
        match self.kind {
            Kind::Text => Ok(Value::String(self.text.clone())),
            Kind::Checkbox => Ok(Value::Bool(self.checked)),
            Kind::List => Ok(Value::Sequence(
                self.items.iter().cloned().map(Value::String).collect(),
            )),
            Kind::Number => match serde_yaml_ng::from_str(&self.text) {
                Ok(value @ Value::Number(_)) => Ok(value),
                _ => Err(format!("{} needs a number.", self.name)),
            },
            Kind::Other => Err("Edit this property in source mode.".into()),
        }
    }
}

/// What one Properties frame asks the document view to do.
#[derive(Default)]
pub struct Outcome {
    /// The user requests another property.
    pub add: bool,
    /// The user clicked a wikilink value; open this target like a body link.
    pub follow: Option<String>,
}

/// A property value that is nothing but one Obsidian wikilink.
struct WikiLink {
    /// The target handed to `follow_link_from`, identical to a body wikilink.
    target: String,
    /// The text shown to the reader: the alias when present, else the target.
    label: String,
}

/// Parse `[[Note]]`, `[[Note|label]]` and `[[Note#heading]]` the way a body
/// wikilink is parsed, returning `None` for any other value.
fn wiki_link(value: &str) -> Option<WikiLink> {
    let trimmed = value.trim();
    let (range, target) = rustidian::vault::wiki_spans(trimmed).into_iter().next()?;
    if range != (0..trimmed.len()) {
        return None;
    }
    let label = target
        .split_once('|')
        .map(|(_, label)| label)
        .unwrap_or(&target)
        .to_owned();
    Some(WikiLink { target, label })
}

#[derive(Default)]
pub struct Properties {
    path: PathBuf,
    header: String,
    fields: Vec<Field>,
    error: Option<String>,
}

impl Properties {
    pub fn show(&mut self, ui: &mut egui::Ui, tab: &mut Tab) -> Outcome {
        ui.scope(|ui| {
            crate::theme::interface_style(ui);
            self.show_contents(ui, tab)
        })
        .inner
    }

    fn show_contents(&mut self, ui: &mut egui::Ui, tab: &mut Tab) -> Outcome {
        let parsed = match metadata::frontmatter(&tab.document.text) {
            Ok(Some(parsed)) => parsed,
            Ok(None) => return Outcome::default(),
            Err(error) => {
                crate::notices::once(ui.ctx(), ("properties", &tab.document.path), error);
                return Outcome::default();
            }
        };
        let header = &tab.document.text[parsed.range];
        if self.path != tab.document.path || self.header != header {
            self.path = tab.document.path.clone();
            self.header = header.into();
            self.error = None;
            self.fields = parsed
                .values
                .iter()
                .filter_map(|(name, value)| {
                    name.as_str().map(|name| Field::new(name.into(), value))
                })
                .collect();
        }
        let open_id = ui.scope_id().with(("properties-open", &tab.document.path));
        let mut open = ui
            .ctx()
            .data_mut(|data| data.get_temp::<bool>(open_id).unwrap_or(true));
        ui.add_space(12.0);
        let heading = ui
            .scope(|ui| {
                ui.spacing_mut().button_padding = egui::Vec2::ZERO;
                ui.add(egui::Button::new(RichText::new("Properties")).frame_when_inactive(false))
            })
            .inner;
        crate::ui_probe::record(ui.ctx(), "properties:toggle", heading.rect);
        if heading.clicked() {
            open = !open;
            ui.ctx().data_mut(|data| data.insert_temp(open_id, open));
        }
        if !open {
            ui.add_space(16.0);
            return Outcome::default();
        }
        ui.add_space(14.0);
        let mut changed = None;
        let mut removed = None;
        let mut follow = None;
        const ROW_H: f32 = crate::theme::space::CONTROL;
        let value_width = (ui.available_width() - 166.0).max(120.0);
        egui::Grid::new(ui.scope_id().with(("properties", &tab.document.path)))
            .num_columns(3)
            .min_col_width(0.0)
            .spacing(egui::vec2(
                crate::theme::space::XS,
                crate::theme::space::XS / 2.0,
            ))
            .min_row_height(ROW_H)
            .show(ui, |ui| {
                for field in &mut self.fields {
                    let mut kind = field.kind;
                    // The grid centres each cell in its row; a tall row (wrapped tags) would
                    // leave a free-height icon cell at the top, so the icon takes the same
                    // fixed, centred `space::CONTROL` cell as the name beside it.
                    let type_button = ui
                        .allocate_ui_with_layout(
                            egui::vec2(crate::theme::space::CONTROL_SM, ROW_H),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().button_padding =
                                    egui::vec2(crate::theme::space::XS, crate::theme::space::XS);
                                ui.spacing_mut().interact_size.x = 0.0;
                                ui.visuals_mut().widgets.inactive.weak_bg_fill =
                                    egui::Color32::TRANSPARENT;
                                let image = crate::theme::icon_image(
                                    kind.icon(&field.name),
                                    ui.visuals().weak_text_color(),
                                );
                                ui.menu_image_button(image, |ui| {
                                    for candidate in
                                        [Kind::Text, Kind::List, Kind::Number, Kind::Checkbox]
                                    {
                                        ui.selectable_value(&mut kind, candidate, candidate.name());
                                    }
                                    if ui.button("Remove property").clicked() {
                                        removed = Some(field.name.clone());
                                    }
                                })
                            },
                        )
                        .inner;
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("property:{}:type", field.name),
                        type_button.response.rect,
                    );
                    type_button
                        .response
                        .on_hover_text(format!("{} property", kind.name()));
                    let label = ui.allocate_ui_with_layout(
                        egui::vec2(136.0, ROW_H),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.set_min_width(136.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&field.name)
                                        .size(crate::theme::document_size(ui, 18.0))
                                        .weak(),
                                )
                                .truncate(),
                            )
                        },
                    );
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("property:{}:name", field.name),
                        label.inner.rect,
                    );
                    let mut edited = false;
                    if kind != field.kind {
                        if kind == Kind::List && field.kind != Kind::List {
                            field.items = if field.text.is_empty() {
                                Vec::new()
                            } else {
                                vec![field.text.clone()]
                            };
                        }
                        if kind == Kind::Text && field.kind == Kind::List {
                            field.text = field.items.join(", ");
                        }
                        if kind == Kind::Text && field.kind == Kind::Checkbox {
                            field.text = field.checked.to_string();
                        }
                        field.kind = kind;
                        edited = true;
                    }
                    match field.kind {
                        Kind::Text | Kind::Number => {
                            let link = if field.kind == Kind::Text && !field.editing {
                                wiki_link(&field.text)
                            } else {
                                None
                            };
                            let mut edit_clicked = false;
                            // The same fixed, centred cell as the name, so both share one line.
                            let input = ui
                                .allocate_ui_with_layout(
                                    egui::vec2(value_width, ROW_H),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| {
                                        if let Some(link) = &link {
                                            let response = ui.add(egui::Link::new(
                                                RichText::new(&link.label).size(
                                                    crate::theme::document_size(ui, 18.0),
                                                ),
                                            ));
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("property:{}:value", field.name),
                                                response.rect,
                                            );
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("property:{}:link", field.name),
                                                response.rect,
                                            );
                                            if crate::theme::link_clicked(&response) {
                                                follow = Some(link.target.clone());
                                            }
                                            let edit = crate::theme::compact_icon_button(
                                                ui,
                                                crate::theme::Icon::Edit,
                                                "Edit property",
                                            );
                                            crate::ui_probe::record(
                                                ui.ctx(),
                                                format!("property:{}:edit", field.name),
                                                edit.rect,
                                            );
                                            edit_clicked = edit.clicked();
                                            return None;
                                        }
                                        Some(ui.add(
                                            TextEdit::singleline(&mut field.text)
                                                .id_salt((&tab.document.path, &field.name))
                                                .font(FontId::proportional(
                                                    crate::theme::document_size(ui, 18.0),
                                                ))
                                                .frame(egui::Frame::NONE)
                                                .desired_width(value_width)
                                                .margin(egui::Margin::symmetric(4, 0))
                                                .hint_text(if field.kind == Kind::Number {
                                                    "Number"
                                                } else {
                                                    "Empty"
                                                }),
                                        ))
                                    },
                                )
                                .inner;
                            if let Some(input) = input {
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    format!("property:{}:value", field.name),
                                    input.rect,
                                );
                                if field.focus_edit {
                                    input.request_focus();
                                    field.focus_edit = false;
                                }
                                edited |= input.changed();
                                if field.editing && input.lost_focus() {
                                    field.editing = false;
                                }
                            } else if edit_clicked {
                                field.editing = true;
                                field.focus_edit = true;
                            }
                        }
                        Kind::Checkbox => {
                            let input = crate::theme::checkbox(ui, &mut field.checked);
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("property:{}:value", field.name),
                                input.rect,
                            );
                            edited |= input.changed();
                        }
                        Kind::List => {
                            let tags = field.name.eq_ignore_ascii_case("tags");
                            // A row that fits takes the same fixed, centred 33.5 px cell as the name and icon;
                            // the wrapped layout alone sits its chips below that centre line.
                            let fits = {
                                let font =
                                    FontId::proportional(crate::theme::document_size(ui, 18.0));
                                let chips: f32 = ui.fonts_mut(|fonts| {
                                    field
                                        .items
                                        .iter()
                                        .map(|value| {
                                            let link = wiki_link(value);
                                            let shown = link.as_ref().map_or_else(
                                                || value.clone(),
                                                |link| link.label.clone(),
                                            );
                                            let edit = if link.is_some() {
                                                crate::theme::space::CONTROL_SM
                                            } else {
                                                0.0
                                            };
                                            fonts
                                                .layout_no_wrap(
                                                    shown,
                                                    font.clone(),
                                                    egui::Color32::WHITE,
                                                )
                                                .size()
                                                .x
                                                .max(20.0)
                                                + 42.0
                                                + edit
                                        })
                                        .sum()
                                });
                                // The add field shrinks to the room left (at least 48 px) rather than
                                // pushing a fitting row into the taller wrapped layout.
                                chips + 56.0 <= value_width
                            };
                            let mut editing_item = field.editing_item;
                            let mut focus_item = field.focus_item.take();
                            let mut row = |ui: &mut egui::Ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let mut remove = None;
                                for (index, value) in field.items.iter_mut().enumerate() {
                                    let fill = if tags {
                                        crate::theme::accent(ui).gamma_multiply(0.09)
                                    } else {
                                        egui::Color32::TRANSPARENT
                                    };
                                    let chip = egui::Frame::NONE
                                        .fill(fill)
                                        .corner_radius(crate::theme::radius::CONTROL)
                                        .inner_margin(if tags {
                                            crate::theme::space::margin(
                                                crate::theme::space::S,
                                                crate::theme::space::XS / 2.0,
                                            )
                                        } else {
                                            egui::Margin::ZERO
                                        })
                                        .show(ui, |ui| {
                                            ui.with_layout(
                                                egui::Layout::left_to_right(egui::Align::Center),
                                                |ui| {
                                                    let editing_this =
                                                        editing_item == Some(index);
                                                    let link = if editing_this {
                                                        None
                                                    } else {
                                                        wiki_link(value)
                                                    };
                                                    let mut edit_clicked = false;
                                                    if let Some(link) = &link {
                                                        let response = ui.add(egui::Link::new(
                                                            RichText::new(&link.label).size(
                                                                crate::theme::document_size(
                                                                    ui, 18.0,
                                                                ),
                                                            ),
                                                        ));
                                                        crate::ui_probe::record(
                                                            ui.ctx(),
                                                            format!(
                                                                "property:{}:item:{index}:text",
                                                                field.name
                                                            ),
                                                            response.rect,
                                                        );
                                                        crate::ui_probe::record(
                                                            ui.ctx(),
                                                            format!(
                                                                "property:{}:item:{index}:link",
                                                                field.name
                                                            ),
                                                            response.rect,
                                                        );
                                                        if crate::theme::link_clicked(&response) {
                                                            follow = Some(link.target.clone());
                                                        }
                                                        let edit = crate::theme::compact_icon_button(
                                                            ui,
                                                            crate::theme::Icon::Edit,
                                                            "Edit value",
                                                        );
                                                        crate::ui_probe::record(
                                                            ui.ctx(),
                                                            format!(
                                                                "property:{}:item:{index}:edit",
                                                                field.name
                                                            ),
                                                            edit.rect,
                                                        );
                                                        edit_clicked = edit.clicked();
                                                    } else {
                                                        let width = ui
                                                            .fonts_mut(|fonts| {
                                                                fonts
                                                                    .layout_no_wrap(
                                                                        value.clone(),
                                                                        FontId::proportional(
                                                                            crate::theme::document_size(
                                                                                ui, 18.0,
                                                                            ),
                                                                        ),
                                                                        ui.visuals().text_color(),
                                                                    )
                                                                    .size()
                                                                    .x
                                                                    + 4.0
                                                            })
                                                            .clamp(24.0, value_width.max(24.0));
                                                        let mut input = TextEdit::singleline(value)
                                                            .id_salt((
                                                                &tab.document.path,
                                                                &field.name,
                                                                index,
                                                            ))
                                                            .font(FontId::proportional(
                                                                crate::theme::document_size(
                                                                    ui, 18.0,
                                                                ),
                                                            ))
                                                            .frame(egui::Frame::NONE)
                                                            .margin(egui::Margin::symmetric(2, 0))
                                                            .desired_width(width);
                                                        if tags {
                                                            input = input.text_color(
                                                                crate::theme::accent(ui),
                                                            );
                                                        }
                                                        let text = ui.add(input);
                                                        if focus_item == Some(index) {
                                                            text.request_focus();
                                                            focus_item = None;
                                                        }
                                                        edited |= text.changed();
                                                        if editing_this && text.lost_focus() {
                                                            editing_item = None;
                                                        }
                                                        crate::ui_probe::record(
                                                            ui.ctx(),
                                                            format!(
                                                                "property:{}:item:{index}:text",
                                                                field.name
                                                            ),
                                                            text.rect,
                                                        );
                                                    }
                                                    if edit_clicked {
                                                        editing_item = Some(index);
                                                        focus_item = Some(index);
                                                    }
                                                    ui.spacing_mut().button_padding =
                                                        egui::vec2(2.0, 0.0);
                                                    let cross = crate::theme::compact_icon_button(
                                                        ui,
                                                        crate::theme::Icon::Trash,
                                                        "Remove value",
                                                    );
                                                    crate::ui_probe::record(
                                                        ui.ctx(),
                                                        format!(
                                                            "property:{}:item:{index}:remove",
                                                            field.name
                                                        ),
                                                        cross.rect,
                                                    );
                                                    if cross.clicked() {
                                                        remove = Some(index);
                                                    }
                                                },
                                            );
                                        });
                                    crate::ui_probe::record(
                                        ui.ctx(),
                                        format!("property:{}:item:{index}", field.name),
                                        chip.response.rect,
                                    );
                                }
                                if let Some(index) = remove {
                                    field.items.remove(index);
                                    if editing_item == Some(index) {
                                        editing_item = None;
                                        focus_item = None;
                                    }
                                    edited = true;
                                }
                                let entry = ui.add(
                                    TextEdit::singleline(&mut field.new_item)
                                        .id_salt((&tab.document.path, &field.name, "new-item"))
                                        .font(FontId::proportional(crate::theme::document_size(
                                            ui, 18.0,
                                        )))
                                        .frame(egui::Frame::NONE)
                                        .margin(egui::Margin::symmetric(4, 0))
                                        .desired_width(
                                            (ui.available_width() - 4.0).clamp(48.0, 140.0),
                                        )
                                        .hint_text(if field.items.is_empty() {
                                            "Empty"
                                        } else {
                                            ""
                                        }),
                                );
                                crate::ui_probe::record(
                                    ui.ctx(),
                                    format!("property:{}:add", field.name),
                                    entry.rect,
                                );
                                if entry.lost_focus()
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter))
                                    && !field.new_item.trim().is_empty()
                                {
                                    field.items.push(
                                        std::mem::take(&mut field.new_item).trim().to_owned(),
                                    );
                                    edited = true;
                                    entry.request_focus();
                                }
                            };
                            if fits {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(value_width, ROW_H),
                                    egui::Layout::left_to_right(egui::Align::Center),
                                    |ui| row(ui),
                                );
                            } else {
                                ui.horizontal_wrapped(|ui| row(ui));
                            }
                            field.editing_item = editing_item;
                            field.focus_item = focus_item;
                        }
                        Kind::Other => {
                            ui.label(
                                RichText::new("Edit this value in Source mode")
                                    .size(13.0)
                                    .weak(),
                            );
                        }
                    }
                    if edited {
                        match field.value() {
                            Ok(value) => {
                                changed = Some((field.name.clone(), value));
                                self.error = None;
                            }
                            Err(error) => self.error = Some(error),
                        }
                    }
                    ui.end_row();
                }
            });
        let removed_name = removed.clone();
        let result = if let Some(name) = removed {
            Some(metadata::remove_property(&mut tab.document.text, &name))
        } else {
            changed
                .map(|(name, value)| metadata::set_property(&mut tab.document.text, &name, value))
        };
        if let Some(result) = result {
            match result {
                Ok(()) => {
                    tab.edited();
                    if let Some(name) = removed_name {
                        self.fields.retain(|field| field.name != name);
                    }
                    if let Ok(Some(parsed)) = metadata::frontmatter(&tab.document.text) {
                        self.header = tab.document.text[parsed.range].into();
                    }
                }
                Err(error) => self.error = Some(error),
            }
        }
        if let Some(error) = self.error.take() {
            crate::notices::report(ui.ctx(), error);
        }
        ui.add_space(crate::theme::space::L);
        let add = ui
            .scope(|ui| {
                ui.spacing_mut().button_padding =
                    egui::vec2(crate::theme::space::S, crate::theme::space::XS);
                let fill = crate::theme::hover_fill(ui);
                ui.add(
                    egui::Button::new("+ Add property")
                        .fill(fill)
                        .corner_radius(crate::theme::radius::CONTROL)
                        .min_size(egui::vec2(0.0, crate::theme::space::CONTROL_SM)),
                )
            })
            .inner
            .clicked();
        ui.add_space(crate::theme::space::XL);
        Outcome { add, follow }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
    use std::collections::BTreeMap;

    fn note(text: &str) -> Tab {
        let mut document = rustidian::vault::Document::new(PathBuf::from("Notes/Source.md"));
        document.text = text.to_owned();
        Tab::new(document)
    }

    struct Frame {
        outcome: Outcome,
        texts: Vec<String>,
    }

    fn frame(
        ctx: &egui::Context,
        properties: &mut Properties,
        tab: &mut Tab,
        events: Vec<Event>,
    ) -> Frame {
        let mut outcome = Outcome::default();
        let output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0))),
                events,
                ..Default::default()
            },
            |ui| outcome = properties.show(ui, tab),
        );
        let texts = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        output.drop_without_applying_deltas();
        Frame { outcome, texts }
    }

    fn rect(bounds: &BTreeMap<String, [f32; 4]>, name: &str) -> Rect {
        let b = bounds.get(name).unwrap_or_else(|| {
            panic!(
                "missing probe {name}; recorded {:?}",
                bounds.keys().collect::<Vec<_>>()
            )
        });
        Rect::from_min_max(Pos2::new(b[0], b[1]), Pos2::new(b[2], b[3]))
    }

    fn button(at: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn click_at(
        ctx: &egui::Context,
        properties: &mut Properties,
        tab: &mut Tab,
        at: Pos2,
    ) -> Frame {
        frame(ctx, properties, tab, vec![Event::PointerMoved(at)]);
        frame(ctx, properties, tab, vec![button(at, true)]);
        frame(ctx, properties, tab, vec![button(at, false)])
    }

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn properties_panel_renders_wikilink_value_as_a_link_label() {
        let ctx = egui::Context::default();
        let mut properties = Properties::default();
        let mut tab = note("---\ngoals:\n  - '[[Target Note]]'\n---\n\nBody\n");
        let rendered = frame(&ctx, &mut properties, &mut tab, vec![]);
        assert!(
            rendered.texts.iter().any(|text| text == "Target Note"),
            "expected the wikilink label, got {:?}",
            rendered.texts
        );
        assert!(
            !rendered.texts.iter().any(|text| text == "[[Target Note]]"),
            "raw wikilink markup must not be shown as the value"
        );
    }

    #[test]
    fn properties_panel_list_wikilink_click_opens_the_target() {
        let ctx = egui::Context::default();
        let mut properties = Properties::default();
        let mut tab = note("---\ngoals:\n  - '[[Target Note]]'\n---\n\nBody\n");
        frame(&ctx, &mut properties, &mut tab, vec![]);
        let bounds = crate::ui_probe::take(&ctx);
        let at = rect(&bounds, "property:goals:item:0:link").center();
        let clicked = click_at(&ctx, &mut properties, &mut tab, at);
        assert_eq!(clicked.outcome.follow.as_deref(), Some("Target Note"));
    }

    #[test]
    fn properties_panel_text_wikilink_click_opens_the_target() {
        let ctx = egui::Context::default();
        let mut properties = Properties::default();
        let mut tab = note("---\ngoal: '[[Target Note]]'\n---\n\nBody\n");
        frame(&ctx, &mut properties, &mut tab, vec![]);
        let bounds = crate::ui_probe::take(&ctx);
        let at = rect(&bounds, "property:goal:link").center();
        let clicked = click_at(&ctx, &mut properties, &mut tab, at);
        assert_eq!(clicked.outcome.follow.as_deref(), Some("Target Note"));
    }

    #[test]
    fn properties_panel_wikilink_forms_match_body_links() {
        let folder = tempfile::tempdir().unwrap();
        let target_text = "# Target Note\n\n## Details\n\nBody\n";
        std::fs::write(folder.path().join("Target Note.md"), target_text).unwrap();
        let mut vault = rustidian::vault::Vault::open(folder.path()).unwrap();
        let from = PathBuf::from("Notes/Source.md");
        let forms = [
            ("[[Target Note]]", "Target Note", "Target Note"),
            (
                "[[Target Note|Shown Label]]",
                "Shown Label",
                "Target Note|Shown Label",
            ),
            (
                "[[Target Note#Details]]",
                "Target Note#Details",
                "Target Note#Details",
            ),
            ("[[Missing Note]]", "Missing Note", "Missing Note"),
        ];
        for (value, shown, target) in forms {
            // Body control probe: the target a body wikilink with this exact text yields.
            assert_eq!(
                rustidian::editor::sole_link(value).as_deref(),
                Some(target),
                "body control probe for {value}"
            );

            let ctx = egui::Context::default();
            let mut properties = Properties::default();
            let mut tab = note(&format!("---\ngoal: '{value}'\n---\n\nBody\n"));
            let rendered = frame(&ctx, &mut properties, &mut tab, vec![]);
            assert!(
                rendered.texts.iter().any(|text| text == shown),
                "{value} should display {shown}, got {:?}",
                rendered.texts
            );
            let bounds = crate::ui_probe::take(&ctx);
            let at = rect(&bounds, "property:goal:link").center();
            let clicked = click_at(&ctx, &mut properties, &mut tab, at);
            assert_eq!(
                clicked.outcome.follow.as_deref(),
                Some(target),
                "{value} target"
            );

            // The same form as a Kind::List item.
            let ctx = egui::Context::default();
            let mut properties = Properties::default();
            let mut tab = note(&format!("---\ngoals:\n  - '{value}'\n---\n\nBody\n"));
            let rendered = frame(&ctx, &mut properties, &mut tab, vec![]);
            assert!(
                rendered.texts.iter().any(|text| text == shown),
                "list {value} should display {shown}, got {:?}",
                rendered.texts
            );
            let bounds = crate::ui_probe::take(&ctx);
            let at = rect(&bounds, "property:goals:item:0:link").center();
            let clicked = click_at(&ctx, &mut properties, &mut tab, at);
            assert_eq!(
                clicked.outcome.follow.as_deref(),
                Some(target),
                "list {value} target"
            );

            match value {
                "[[Target Note#Details]]" => {
                    assert_eq!(
                        vault.resolve_destination(&from, target),
                        Some(PathBuf::from("Target Note.md"))
                    );
                    assert!(
                        rustidian::structure::find_anchor(target_text, "Details").is_some(),
                        "the #Details fragment resolves to the heading"
                    );
                }
                "[[Missing Note]]" => {
                    assert_eq!(vault.resolve_destination(&from, target), None);
                    assert_eq!(
                        vault.open_link(&from, target).unwrap().path,
                        PathBuf::from("Missing Note.md"),
                        "unresolved target creates the note like a body link"
                    );
                }
                _ => {
                    assert_eq!(
                        vault.resolve_destination(&from, target),
                        Some(PathBuf::from("Target Note.md")),
                        "{value} opens Target Note"
                    );
                }
            }
        }
    }

    #[test]
    fn properties_panel_wikilink_edit_path_still_updates_yaml() {
        let ctx = egui::Context::default();
        let mut properties = Properties::default();
        let mut tab = note("---\ngoals:\n  - '[[Target Note]]'\n---\n\nBody\n");
        frame(&ctx, &mut properties, &mut tab, vec![]);
        let bounds = crate::ui_probe::take(&ctx);
        let edit = rect(&bounds, "property:goals:item:0:edit").center();
        click_at(&ctx, &mut properties, &mut tab, edit);
        // Entering edit mode focuses the value's TextEdit on the following frame.
        frame(&ctx, &mut properties, &mut tab, vec![]);
        frame(&ctx, &mut properties, &mut tab, vec![]);

        // While editing, clicking the value edits text and never follows the link.
        let bounds = crate::ui_probe::take(&ctx);
        let text = rect(&bounds, "property:goals:item:0:text").center();
        let clicked = click_at(&ctx, &mut properties, &mut tab, text);
        assert!(
            clicked.outcome.follow.is_none(),
            "links must not open while editing"
        );

        let command = Modifiers::COMMAND;
        frame(
            &ctx,
            &mut properties,
            &mut tab,
            vec![Event::ModifiersChanged(command)],
        );
        frame(&ctx, &mut properties, &mut tab, vec![key(Key::A, command)]);
        frame(
            &ctx,
            &mut properties,
            &mut tab,
            vec![Event::Text("[[Renamed Note]]".into())],
        );
        let finished = frame(
            &ctx,
            &mut properties,
            &mut tab,
            vec![key(Key::Enter, Modifiers::NONE)],
        );
        assert!(finished.outcome.follow.is_none());

        let parsed = metadata::frontmatter(&tab.document.text)
            .unwrap()
            .expect("frontmatter remains");
        assert_eq!(
            parsed.values[Value::String("goals".into())],
            Value::Sequence(vec![Value::String("[[Renamed Note]]".into())])
        );
        assert!(tab.document.text.ends_with("\n\nBody\n"));

        let after = frame(&ctx, &mut properties, &mut tab, vec![]);
        assert!(
            after.texts.iter().any(|text| text == "Renamed Note"),
            "the panel should re-render the edited link, got {:?}",
            after.texts
        );
    }

    #[test]
    fn properties_panel_plain_text_value_still_edits_yaml() {
        let ctx = egui::Context::default();
        let mut properties = Properties::default();
        let mut tab = note("---\nstatus: draft\n---\n\nBody\n");
        frame(&ctx, &mut properties, &mut tab, vec![]);
        let bounds = crate::ui_probe::take(&ctx);
        let value = rect(&bounds, "property:status:value").center();
        click_at(&ctx, &mut properties, &mut tab, value);
        let command = Modifiers::COMMAND;
        frame(
            &ctx,
            &mut properties,
            &mut tab,
            vec![Event::ModifiersChanged(command)],
        );
        frame(&ctx, &mut properties, &mut tab, vec![key(Key::A, command)]);
        frame(
            &ctx,
            &mut properties,
            &mut tab,
            vec![Event::Text("published".into())],
        );
        frame(
            &ctx,
            &mut properties,
            &mut tab,
            vec![key(Key::Enter, Modifiers::NONE)],
        );
        let parsed = metadata::frontmatter(&tab.document.text)
            .unwrap()
            .expect("frontmatter remains");
        assert_eq!(
            parsed.values[Value::String("status".into())].as_str(),
            Some("published")
        );
    }
}
