//! Shared ordering and visibility for shortcut buttons and panel tabs.
use super::*;
use theme::preferences::{read, write};

type Item = (&'static str, &'static str);
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
struct Layout {
    order: Vec<String>,
    hidden: Vec<String>,
}

pub(super) struct Strip {
    group: &'static str,
    items: Vec<Item>,
    layout: Layout,
    pub visible: Vec<&'static str>,
}

impl Strip {
    pub fn new(ctx: &egui::Context, group: &'static str, mut items: Vec<Item>) -> Self {
        let layout = read(ctx, group, Layout::default());
        items.sort_by_key(|(id, _)| {
            layout
                .order
                .iter()
                .position(|name| name == id)
                .unwrap_or(usize::MAX)
        });
        let visible: Vec<_> = items
            .iter()
            .filter(|(id, _)| {
                if group == "ribbon" {
                    theme::preferences::shortcut_visible(ctx, id)
                } else {
                    !layout.hidden.iter().any(|name| name == id)
                }
            })
            .map(|(id, _)| *id)
            .collect();
        Self {
            group,
            items,
            layout,
            visible,
        }
    }

    pub fn attach(
        &self,
        app: &mut NotesApp,
        ui: &egui::Ui,
        response: &egui::Response,
        id: &'static str,
    ) {
        let group = self.group;
        let vertical = group == "ribbon";
        let ctx = ui.ctx();
        let pointer_id = egui::Id::unique(("sidebar-press", group));
        let (press, release, cancel, pointer) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.key_pressed(Key::Escape),
                i.pointer.interact_pos(),
            )
        });
        if cancel || press && response.is_pointer_button_down_on() {
            ctx.data_mut(|d| {
                d.remove::<String>(pointer_id);
                if !cancel {
                    d.insert_temp(pointer_id, id.to_owned());
                }
            });
        }
        let mut move_item = None;
        let index = self.visible.iter().position(|v| *v == id).unwrap();
        if let Some(source) = ctx.data(|d| d.get_temp::<String>(pointer_id))
            && source != id
            && pointer.is_some_and(|p| response.rect.contains(p))
            && let Some(from) = self.visible.iter().position(|v| *v == source)
        {
            let r = response.rect;
            let edge = match (vertical, from < index) {
                (true, true) => [r.left_bottom(), r.right_bottom()],
                (true, false) => [r.left_top(), r.right_top()],
                (false, true) => [r.right_top(), r.right_bottom()],
                (false, false) => [r.left_top(), r.left_bottom()],
            };
            ui.painter()
                .line_segment(edge, Stroke::new(2.0, theme::accent(ui)));
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            if release {
                move_item = Some((from, index));
            }
        }
        if release && index + 1 == self.visible.len() {
            ctx.data_mut(|d| d.remove::<String>(pointer_id));
        }
        response.context_menu(|ui| {
            theme::menu_style(ui);
            ui.set_min_width(166.0);
            if matches!(id, "agent" | "drawing") {
                match plugin_items(ui, id) {
                    Some(PluginAction::Disable) => app.set_plugin_enabled(id, false),
                    Some(PluginAction::Remove) => app.set_plugin_installed(id, false),
                    None => {}
                }
                ui.separator();
            }
            ui.strong(if vertical {
                "Sidebar shortcuts"
            } else {
                "Customize sidebar"
            });
            for (target, label) in [
                (
                    index.checked_sub(1),
                    if vertical { "Move up" } else { "Move left" },
                ),
                (
                    Some(index + 1),
                    if vertical { "Move down" } else { "Move right" },
                ),
            ] {
                if let Some(to) = target.filter(|to| *to < self.visible.len()) {
                    let button = ui.button(label);
                    crate::ui_probe::record(ctx, format!("{group}-move:{id}:{to}"), button.rect);
                    if button.clicked() {
                        move_item = Some((index, to));
                        ui.close();
                    }
                }
            }
            ui.separator();
            self.visibility_menu(app, ui);
        });
        if let Some((from, to)) = move_item {
            let mut keys: Vec<_> = self.items.iter().map(|(key, _)| key.to_string()).collect();
            let start = keys.iter().position(|v| v == self.visible[from]).unwrap();
            let end = keys.iter().position(|v| v == self.visible[to]).unwrap();
            let item = keys.remove(start);
            keys.insert(end, item);
            let mut layout = self.layout.clone();
            layout.order = keys;
            if let Err(e) = write(ctx, group, layout) {
                app.error = Some(e.to_string());
            }
        }
    }

    pub fn restore_if_empty(&self, app: &mut NotesApp, ui: &mut egui::Ui) {
        if self.visible.is_empty() {
            let more = theme::icon_toggle(ui, Icon::More, "Show hidden items", false);
            crate::ui_probe::record(ui.ctx(), format!("{}-restore", self.group), more.rect);
            egui::Popup::menu(&more).show(|ui| {
                theme::menu_style(ui);
                self.visibility_menu(app, ui);
            });
        }
    }

    fn visibility_menu(&self, app: &mut NotesApp, ui: &mut egui::Ui) {
        use theme::preferences::{EXTRA_SHORTCUTS, SHORTCUTS, set_shortcut_visible};
        let ctx = ui.ctx().clone();
        let vertical = self.group == "ribbon";
        let prefix = if vertical { "sidebar" } else { self.group };
        let mut toggle = |ui: &mut egui::Ui, key: &str, title: &str| {
            let mut visible = self.visible.contains(&key);
            let button = ui.add_sized(
                [ui.available_width().min(190.0), theme::space::CONTROL_SM],
                egui::Checkbox::new(&mut visible, title),
            );
            crate::ui_probe::record(&ctx, format!("{prefix}-toggle:{key}"), button.rect);
            if button.changed() {
                let result = if vertical {
                    set_shortcut_visible(&ctx, key, visible)
                } else {
                    let mut layout = self.layout.clone();
                    layout.hidden.retain(|name| name != key);
                    if !visible {
                        layout.hidden.push(key.to_owned());
                    }
                    write(&ctx, self.group, layout)
                };
                if let Err(error) = result {
                    app.error = Some(error.to_string());
                }
                ui.close();
            }
        };
        let extra = |key| EXTRA_SHORTCUTS.iter().any(|(id, _)| *id == key);
        for &(key, title) in &self.items {
            if !vertical || !extra(key) || self.visible.contains(&key) {
                toggle(ui, key, title);
            }
        }
        if vertical
            && self
                .items
                .iter()
                .any(|(key, _)| extra(key) && !self.visible.contains(key))
        {
            let add = ui.menu_button("Add shortcut", |ui| {
                theme::menu_style(ui);
                ui.set_min_width(140.0);
                for &(key, title) in &self.items {
                    if extra(key) && !self.visible.contains(&key) {
                        toggle(ui, key, title);
                    }
                }
            });
            crate::ui_probe::record(&ctx, "sidebar-add", add.response.rect);
        }
        ui.separator();
        let reset = ui.button("Reset layout");
        crate::ui_probe::record(&ctx, format!("{prefix}-reset"), reset.rect);
        if reset.clicked() {
            if vertical {
                for (key, _) in SHORTCUTS.into_iter().chain(EXTRA_SHORTCUTS) {
                    let default = SHORTCUTS.iter().any(|(id, _)| *id == key);
                    if theme::preferences::shortcut_visible(&ctx, key) != default
                        && let Err(error) = set_shortcut_visible(&ctx, key, default)
                    {
                        app.error = Some(error.to_string());
                    }
                }
            }
            if let Err(e) = write(&ctx, self.group, Layout::default()) {
                app.error = Some(e.to_string());
            }
            ui.close();
        }
    }
}
