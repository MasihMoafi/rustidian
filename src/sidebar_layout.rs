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
        let mut visible: Vec<_> = items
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
        if visible.is_empty()
            && let Some((id, _)) = items.first()
        {
            visible.push(*id);
        }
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
        let mut layout = self.layout.clone();
        let mut changed = false;
        response.context_menu(|ui| {
            theme::menu_style(ui);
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
            for &(key, title) in &self.items {
                if vertical && matches!(key, "home-note" | "commands") {
                    continue;
                }
                let mut visible = self.visible.contains(&key);
                let toggle = ui.add_enabled(
                    vertical || !visible || self.visible.len() > 1,
                    egui::Checkbox::new(&mut visible, title),
                );
                let prefix = if vertical { "sidebar" } else { group };
                crate::ui_probe::record(ctx, format!("{prefix}-toggle:{key}"), toggle.rect);
                if toggle.changed() {
                    if vertical {
                        if let Err(e) = theme::preferences::set_shortcut_visible(ctx, key, visible)
                        {
                            app.error = Some(e.to_string());
                        }
                    } else {
                        layout.hidden.retain(|name| name != key);
                        if !visible {
                            layout.hidden.push(key.to_owned());
                        }
                        changed = true;
                    }
                    ui.close();
                }
            }
            if ui.button("Reset layout").clicked() {
                layout = Layout::default();
                if vertical {
                    for (key, _) in theme::preferences::OPTIONAL_SHORTCUTS {
                        if let Err(e) = theme::preferences::set_shortcut_visible(ctx, key, true) {
                            app.error = Some(e.to_string());
                        }
                    }
                }
                changed = true;
                ui.close();
            }
        });
        if let Some((from, to)) = move_item {
            let mut keys: Vec<_> = self.items.iter().map(|(key, _)| key.to_string()).collect();
            let start = keys.iter().position(|v| v == self.visible[from]).unwrap();
            let end = keys.iter().position(|v| v == self.visible[to]).unwrap();
            let item = keys.remove(start);
            keys.insert(end, item);
            layout.order = keys;
            changed = true;
        }
        if changed && let Err(e) = write(ctx, group, layout) {
            app.error = Some(e.to_string());
        }
    }
}
