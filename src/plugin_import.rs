use super::*;
use crate::plugin_packages;
use rustidian::native_picker::{Kind, Picker};

#[derive(Default)]
pub(super) struct Import {
    picker: Picker,
    path: String,
    expanded: bool,
    pending: Option<std::thread::JoinHandle<Result<String, String>>>,
    message: String,
}

impl NotesApp {
    pub(super) fn poll_import(&mut self, ctx: &egui::Context) {
        let import = &mut self.plugin_import;
        if let Some(result) = import.picker.poll() {
            match result {
                Ok(Some(folder)) => import.path = folder.to_string_lossy().into_owned(),
                Ok(None) => {}
                Err(error) => self.error = Some(error),
            }
        }
        if import.pending.as_ref().is_some_and(|job| job.is_finished()) {
            let job = import.pending.take().unwrap();
            match job
                .join()
                .unwrap_or_else(|_| Err("Plugin installer stopped".into()))
            {
                Ok(id) => {
                    let fresh = self.removed_plugins.iter().any(|old| old == &id);
                    self.removed_plugins.retain(|old| old != &id);
                    import.path.clear();
                    import.expanded = false;
                    let name = crate::plugins::catalog()
                        .find(|info| info.id == id)
                        .map_or(id.as_str(), |info| info.name);
                    self.status = format!("Installed {name}.");
                    if fresh && let Err(error) = self.load_plugin(&id) {
                        self.error = Some(error);
                    }
                }
                Err(error) => import.message = error,
            }
            ctx.request_repaint();
        } else if import.pending.is_some() || import.picker.active() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    pub(super) fn import_controls(&mut self, ui: &mut egui::Ui) {
        let import = &mut self.plugin_import;
        if import.pending.is_some() {
            ui.label("Checking and installing package…");
            return;
        }
        if !import.message.is_empty() {
            ui.label(&import.message);
        }
        let enabled = crate::plugins::catalog()
            .filter(|info| self.plugins.is_loaded(info.id))
            .count();
        let button = ui
            .horizontal(|ui| {
                ui.weak(format!("{enabled} enabled"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if import.expanded {
                        theme::button(ui, "Cancel", theme::Kind::Ghost)
                    } else {
                        theme::button(ui, "Install from folder…", theme::Kind::Outline)
                    }
                })
                .inner
            })
            .inner;
        crate::ui_probe::record(ui.ctx(), "plugin-import", button.rect);
        if button.clicked() {
            import.expanded = !import.expanded;
            import.message.clear();
            import.picker.cancel();
            import.path.clear();
        }
        if !import.expanded {
            return;
        }
        ui.add_space(theme::space::S);
        ui.weak("Choose the plugin folder containing plugin.json.");
        ui.add_space(theme::space::XS);
        ui.horizontal(|ui| {
            let path = ui.add(
                theme::text_field(egui::TextEdit::singleline(&mut import.path))
                    .desired_width((ui.available_width() - 116.0).max(60.0))
                    .hint_text("Package folder"),
            );
            crate::ui_probe::record(ui.ctx(), "plugin-import-path", path.rect);
            if path.changed() {
                import.message.clear();
            }
            let browse = theme::button(ui, "Browse…", theme::Kind::Outline);
            crate::ui_probe::record(ui.ctx(), "plugin-browse", browse.rect);
            if browse.clicked()
                && let Err(error) =
                    import
                        .picker
                        .start(Kind::Folder, None, "Choose a Rustidian plugin folder")
            {
                self.error = Some(error);
            }
        });
        if import.path.trim().is_empty() {
            return;
        }
        ui.add_space(theme::space::S);
        let path = PathBuf::from(import.path.trim());
        let meta = match plugin_packages::manifest(&path) {
            Ok(meta) => meta,
            Err(error) => {
                ui.weak(format!("Cannot open package. {error}"));
                return;
            }
        };
        let Some(info) = crate::plugins::catalog().find(|info| info.id == meta.id) else {
            ui.label("This package needs a feature this version of Rustidian does not support.");
            return;
        };
        if self.plugins.is_loaded(info.id) {
            ui.label(format!("Disable {} below before updating it.", info.name));
            return;
        }
        ui.strong(format!("{}  ·  {}", info.name, meta.version));
        if info.id == crate::plugins::SIDEBAR.id {
            ui.label(format!("Program: {}", meta.executable));
            ui.weak("One custom panel can be active. A different panel replaces the previous selection.");
        }
        ui.weak("Plugins run with your permissions. Only install packages you trust.");
        ui.add_space(theme::space::S);
        let confirm = theme::button(ui, "Trust and install", theme::Kind::Primary);
        crate::ui_probe::record(ui.ctx(), "plugin-confirm", confirm.rect);
        if confirm.clicked() {
            import.message.clear();
            import.pending = Some(std::thread::spawn(move || {
                let current = plugin_packages::manifest(&path)?;
                if current != meta {
                    return Err("Package changed. Review it again.".into());
                }
                plugin_packages::install_with_settings(&path, |id| {
                    crate::plugin_settings::set_removed(id, false)
                })
            }));
            ui.ctx().request_repaint();
        }
    }
    pub(super) fn importing(&self) -> bool {
        self.plugin_import.pending.is_some()
    }
}
