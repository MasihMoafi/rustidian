use super::*;

#[derive(Clone, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct EditorPreferences {
    pub reading_view: bool,
    pub source_mode: bool,
    pub show_mode: bool,
    pub inline_title: bool,
    pub readable_line_length: bool,
}

impl Default for EditorPreferences {
    fn default() -> Self {
        Self {
            reading_view: false,
            source_mode: false,
            show_mode: true,
            inline_title: true,
            readable_line_length: true,
        }
    }
}

impl EditorPreferences {
    pub fn apply(&self, tab: &mut Tab) {
        if !tab.document.is_image() && !tab.document.is_plain_text() {
            tab.set_view(if self.source_mode {
                View::Source
            } else {
                View::Live
            });
            if self.reading_view {
                tab.set_view(View::Read);
            }
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Page {
    #[default]
    Appearance,
    Interface,
    Editor,
    Files,
    Hotkeys,
    Plugins,
    Home,
    Daily,
    Templates,
    Unique,
    Recovery,
    ReadAloud,
}

impl Page {
    const ALL: [Self; 12] = [
        Self::Appearance,
        Self::Interface,
        Self::Editor,
        Self::Files,
        Self::Hotkeys,
        Self::Plugins,
        Self::Home,
        Self::Daily,
        Self::Templates,
        Self::Unique,
        Self::Recovery,
        Self::ReadAloud,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Interface => "Interface",
            Self::Editor => "Editor",
            Self::Files => "Files and links",
            Self::Hotkeys => "Hotkeys",
            Self::Plugins => "Plugins",
            Self::Home => "Home note",
            Self::Daily => "Daily notes",
            Self::Templates => "Templates",
            Self::Unique => "Unique note creator",
            Self::Recovery => "File recovery",
            Self::ReadAloud => "Read aloud",
        }
    }

    fn matches(self, query: &str) -> bool {
        let terms = match self {
            Self::Appearance => {
                "appearance base color scheme theme palette custom css colors variables stylesheet system dark light button outlines borders font text size interface monospace family"
            }
            Self::Interface => "interface zoom sidebar shortcuts toolbar",
            Self::Editor => {
                "editor editing files save autosave default view source live preview inline title readable line length status mode"
            }
            Self::Files => "files and links automatically update move folder trash default vault",
            Self::Hotkeys => "hotkeys keyboard shortcuts commands",
            Self::Plugins => {
                "plugins custom panel sidebar core features drawboard drawing excalidraw read aloud speech to text dictation whisper agent terminal enable disable add remove install uninstall"
            }
            Self::Home => "home note start dashboard path",
            Self::Daily => "daily notes date format folder template new file location",
            Self::Templates => "templates date time format folder location",
            Self::Unique => "unique notes prefix format folder template new file location",
            Self::Recovery => "file recovery snapshots history interval length days",
            Self::ReadAloud => {
                "read aloud voice speech tts dictation transcription whisper kokoro openrouter key account login"
            }
        };
        query.split_whitespace().all(|word| terms.contains(word))
    }
}

impl NotesApp {
    fn plugin_row(&mut self, ui: &mut egui::Ui, info: crate::plugins::PluginInfo) {
        use crate::plugin_packages as packages;
        let id = info.id;
        let installed = packages::installed_version(id)
            .filter(|_| !self.removed_plugins.iter().any(|existing| existing == id));
        let mut enabled = self.plugins.is_loaded(id);
        ui.add_space(theme::space::M);
        let heading = ui.horizontal(|ui| {
            ui.label(RichText::new(info.name).strong());
            if let Some(version) = &installed
                && ui.available_width() > 225.0
            {
                let release = version.split_once('-').map_or(version.as_str(), |(v, _)| v);
                if release.len() <= 10 {
                    ui.label(RichText::new(format!("v{release}")).small().weak())
                        .on_hover_text(version);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(version) = installed {
                    let more =
                        theme::icon_toggle(ui, Icon::More, &format!("Manage {}", info.name), false);
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("settings-plugin-more:{id}"),
                        more.rect,
                    );
                    egui::Popup::menu(&more).show(|ui| {
                        theme::menu_style(ui);
                        ui.set_width(230.0);
                        ui.spacing_mut().item_spacing.y = theme::space::XS;
                        ui.strong(info.name);
                        ui.weak(format!("Installed  {version}"));
                        // Build identifiers don't imply release order.
                        if let Some(available) = packages::bundled_version(id)
                            && available != version
                        {
                            ui.weak(format!("Bundled  {available}"));
                            ui.separator();
                            let replace = ui
                                .add_enabled(!enabled, egui::Button::new("Use bundled version"))
                                .on_disabled_hover_text(
                                    "Turn this plugin off before switching versions.",
                                );
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("settings-plugin-update:{id}"),
                                replace.rect,
                            );
                            if replace.clicked() {
                                match packages::activate_bundled(id) {
                                    Ok(()) => {
                                        self.status =
                                            "Switched to the bundled version. Enable it when ready."
                                                .into()
                                    }
                                    Err(error) => self.error = Some(error),
                                }
                                ui.close();
                            }
                        }
                        ui.separator();
                        let remove = theme::menu_item(ui, Icon::Trash, "Uninstall");
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("settings-plugin-delete:{id}"),
                            remove.rect,
                        );
                        if remove.clicked() {
                            self.set_plugin_installed(id, false);
                            ui.close();
                        }
                    });
                    let toggle = switch(ui, &mut enabled).on_hover_text(format!(
                        "{} {}",
                        if enabled { "Disable" } else { "Enable" },
                        info.name
                    ));
                    crate::ui_probe::record(ui.ctx(), format!("settings-plugin:{id}"), toggle.rect);
                    ui.weak(if enabled { "On" } else { "Off" });
                    if toggle.changed() {
                        self.set_plugin_enabled(id, enabled);
                    }
                } else {
                    let install = ui.button("Install");
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("settings-plugin-install:{id}"),
                        install.rect,
                    );
                    if install.clicked() {
                        self.set_plugin_installed(id, true);
                    }
                }
            });
        });
        reveal_match(ui, info.name, heading.response.rect);
        ui.label(RichText::new(info.description).size(13.0).weak());
        ui.add_space(theme::space::M);
    }

    pub(super) fn load_plugin(&mut self, id: &str) -> Result<(), String> {
        let plugin = crate::plugins::built_in_plugin(id)
            .ok_or_else(|| format!("Unknown built-in plugin: {id}"))?;
        self.plugins.load_built_in(plugin)?;
        if id == "read-aloud" {
            crate::read_aloud_service::install(&self.ctx);
        }
        Ok(())
    }

    fn unload_plugin(&mut self, id: &str) {
        if self.plugins.panel_tab(id) == Some(self.right_tab) {
            self.right_tab = 0;
        }
        self.plugins.unload(id);
        if id == "dictation" {
            self.dictation_target = None;
        }
        if matches!(
            (id, self.voice_fallback.as_ref()),
            ("dictation", Some(VoiceFallback::Dictation))
                | ("read-aloud", Some(VoiceFallback::Speech(_)))
        ) {
            self.voice_fallback = None;
        }
    }

    pub(crate) fn set_plugin_enabled(&mut self, id: &str, enabled: bool) {
        if self.removed_plugins.iter().any(|removed| removed == id) {
            self.error = Some("Install the plugin before enabling it.".into());
            return;
        }
        if self.plugins.is_loaded(id) == enabled {
            return;
        }
        if enabled && let Err(error) = self.load_plugin(id) {
            self.error = Some(format!("The plugin did not start: {error}"));
            return;
        }
        if let Err(error) = crate::plugin_settings::set_disabled(id, !enabled) {
            if enabled {
                self.plugins.unload(id);
            }
            self.error = Some(error);
            return;
        }
        if !enabled {
            self.unload_plugin(id);
        }
        self.status = if enabled {
            "Plugin enabled"
        } else {
            "Plugin disabled"
        }
        .into();
        self.error = None;
        self.persist_session();
        self.ctx.request_repaint();
    }

    pub(crate) fn set_plugin_installed(&mut self, id: &str, installed: bool) {
        if crate::plugins::catalog().any(|info| info.id == id) {
            let result = if installed {
                crate::plugin_packages::install_available(id)
            } else {
                // Persist the choice before touching a running service or its package.
                if let Err(error) = crate::plugin_settings::set_removed(id, true) {
                    self.error = Some(error);
                    return;
                }
                let result = crate::plugin_packages::uninstall(id);
                if result.is_err() {
                    let _ = crate::plugin_settings::set_removed(id, false);
                }
                result
            };
            if let Err(error) = result {
                self.error = Some(error);
                return;
            }
        }
        let was_loaded = self.plugins.is_loaded(id);
        if installed
            && !was_loaded
            && let Err(error) = self.load_plugin(id)
        {
            self.error = Some(format!("The plugin did not start: {error}"));
            return;
        }
        if let Err(error) = crate::plugin_settings::set_removed(id, !installed) {
            if installed && !was_loaded {
                self.plugins.unload(id);
            }
            self.error = Some(error);
            return;
        }
        if !installed && was_loaded {
            self.unload_plugin(id);
        }
        self.removed_plugins.retain(|removed| removed != id);
        if !installed {
            self.removed_plugins.push(id.to_owned());
            self.removed_plugins.sort();
        }
        self.status = if installed {
            "Plugin installed"
        } else {
            "Plugin uninstalled"
        }
        .into();
        self.error = None;
        self.persist_session();
        self.ctx.request_repaint();
    }

    fn settings_page_available(&self, page: Page) -> bool {
        page != Page::ReadAloud
            || self.plugins.is_loaded("read-aloud")
            || self.plugins.is_loaded("dictation")
    }

    fn settings_page_label(&self, page: Page) -> &'static str {
        if page == Page::ReadAloud && !self.plugins.is_loaded("read-aloud") {
            "Speech to text"
        } else {
            page.label()
        }
    }

    fn editor_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        group(ui, |ui| {
            changed |= choice(
                ui,
                "Default view for new tabs",
                "The default view that a new Markdown tab gets opened in.",
                "settings-default-view",
                &mut self.editor_preferences.reading_view,
                ["Editing view", "Reading view"],
            );
            ui.separator();
            changed |= choice(
                ui,
                "Default editing mode",
                "The default editing mode a new tab will start with.",
                "settings-editing-mode",
                &mut self.editor_preferences.source_mode,
                ["Live Preview", "Source mode"],
            );
            ui.separator();
            changed |= toggle(
                ui,
                "Show editing mode in status bar",
                "Show the editing mode in the status bar.",
                "settings-show-mode",
                &mut self.editor_preferences.show_mode,
            );
        });
        ui.add_space(crate::theme::space::XL);
        ui.strong("Display");
        ui.add_space(crate::theme::space::S);
        group(ui, |ui| {
            changed |= toggle(
                ui,
                "Inline title",
                "Display the filename as an editable title inline with the file contents.",
                "settings-inline-title",
                &mut self.editor_preferences.inline_title,
            );
            ui.separator();
            changed |= toggle(
                ui,
                "Readable line length",
                "Limit maximum line length. Less content fits onscreen, but long blocks of text are more readable.",
                "settings-readable-line-length",
                &mut self.editor_preferences.readable_line_length,
            );
        });
        ui.add_space(crate::theme::space::XL);
        ui.strong("Saving");
        ui.add_space(crate::theme::space::S);
        group(ui, |ui| {
            changed |= toggle(
                ui,
                "Autosave",
                "Save changes after 600 ms without typing.",
                "settings-autosave",
                &mut self.autosave_enabled,
            );
        });
        changed
    }

    fn custom_theme_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, reveal: bool) {
        if reveal {
            ui.scroll_to_cursor(Some(Align::Min));
        }
        ui.add_space(crate::theme::space::XL);
        ui.strong("Custom theme");
        ui.add_space(crate::theme::space::XS);
        ui.weak("Paste a theme or edit colors, fonts and spacing. Enable full CSS below for selectors, layout and animation in Reading view.");
        if let Some(path) = theme::custom::path() {
            ui.weak(format!("Saved as {}", path.display()));
        }
        ui.add_space(crate::theme::space::S);
        group(ui, |ui| {
            let draft_id = egui::Id::unique("settings-custom-theme-css-draft");
            let source_revision_id = draft_id.with("source-revision");
            let source_revision = theme::custom::revision(ctx);
            let mut css = match (
                ctx.data(|data| data.get_temp::<String>(draft_id)),
                ctx.data(|data| data.get_temp::<u64>(source_revision_id)),
            ) {
                (Some(css), Some(revision)) if revision == source_revision => css,
                _ => {
                    ctx.data_mut(|data| {
                        data.remove::<std::sync::Arc<Result<theme::custom::ParseReport, String>>>(
                            draft_id.with("validation"),
                        )
                    });
                    let css = theme::custom::css_text();
                    ctx.data_mut(|data| {
                        data.insert_temp(draft_id, css.clone());
                        data.insert_temp(source_revision_id, source_revision);
                    });
                    css
                }
            };
            let editor = ScrollArea::vertical()
                .id_salt("theme-css-scroll")
                .max_height(150.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add(
                        TextEdit::multiline(&mut css)
                            .id(draft_id.with("editor"))
                            .font(egui::FontId::monospace(13.0))
                            .desired_width(f32::INFINITY)
                            .desired_rows(8)
                            .margin(crate::theme::space::margin(
                                crate::theme::space::S,
                                crate::theme::space::S,
                            )),
                    )
                });
            let response = editor.inner;
            crate::ui_probe::record(ctx, "settings-theme-css", editor.inner_rect);
            if response.has_focus() {
                crate::ui_probe::record(ctx, "settings-theme-css-focused", response.rect);
            }
            if response.changed() {
                ctx.data_mut(|data| data.insert_temp(draft_id, css.clone()));
            }
            // Full Obsidian themes are hundreds of kilobytes. Parse once per
            // edit rather than once per frame.
            let validation_id = draft_id.with("validation");
            let validation = ctx
                .data(|data| {
                    data.get_temp::<std::sync::Arc<Result<theme::custom::ParseReport, String>>>(
                        validation_id,
                    )
                })
                .filter(|_| !response.changed())
                .unwrap_or_else(|| {
                    let validation = std::sync::Arc::new(theme::custom::analyze(&css));
                    ctx.data_mut(|data| data.insert_temp(validation_id, validation.clone()));
                    validation
                });
            let fatal = validation.as_ref().as_ref().err();
            if let Some(error) = &fatal {
                ui.add_space(crate::theme::space::XS);
                let error_label = ui.colored_label(ui.visuals().error_fg_color, error.as_str());
                crate::ui_probe::record(ctx, "settings-theme-css-error", error_label.rect);
            } else if let Ok(report) = validation.as_ref().as_ref()
                && !report.warnings.is_empty()
            {
                ui.add_space(crate::theme::space::XS);
                let first = &report.warnings[0];
                let detail = if report.warnings.len() == 1 {
                    first.clone()
                } else {
                    format!(
                        "{} ({} unsupported color values skipped)",
                        first,
                        report.warnings.len()
                    )
                };
                let warning = ui.weak(detail);
                crate::ui_probe::record(ctx, "settings-theme-css-warning", warning.rect);
            }
            ui.add_space(crate::theme::space::M);
            ui.horizontal_wrapped(|ui| {
                let apply = ui.add_enabled(fatal.is_none(), egui::Button::new("Apply theme"));
                crate::ui_probe::record(ctx, "settings-theme-css-apply", apply.rect);
                if apply.clicked() {
                    match theme::custom::write(&css) {
                        Ok(custom) => {
                            theme::custom::replace(ctx, custom);
                            theme::apply_appearance(ctx, self.appearance);
                            self.status = "Custom theme applied".into();
                            self.error = None;
                        }
                        Err(error) => {
                            self.error = Some(format!("Custom theme wasn’t saved: {error}"));
                        }
                    }
                }
                ui.weak("Applies immediately to all vaults.");
            });
        });
        let mut options = crate::css_reader::Options::read(ctx);
        let before = options;
        group(ui, |ui| {
            toggle(
                ui,
                "Full CSS in Reading view",
                "Uses an isolated Chrome, Chromium or Brave process. Only local fonts and embedded resources load.",
                "settings-css-reader",
                &mut options.enabled,
            );
            if options.enabled {
                ui.separator();
                toggle(
                    ui,
                    "Reduce motion",
                    "Turn off theme animations and transitions in Reading view.",
                    "settings-css-reduce",
                    &mut options.reduce_motion,
                );
            }
        });
        if options != before {
            if let Err(error) = options.save(ctx) {
                self.error = Some(format!("Reading preferences weren’t saved: {error}"));
            } else {
                self.css_reader.stop();
            }
        }
    }

    pub(super) fn settings_ui(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        close: &mut bool,
        recovery_action: &mut Option<bool>,
    ) {
        theme::dialog_style(ui);
        ui.style_mut().spacing.slider_width = 120.0;
        let width = (ctx.content_rect().width() - 48.0).clamp(360.0, 900.0);
        let height = (ctx.content_rect().height() - 100.0).clamp(260.0, 672.0);
        ui.set_width(width);
        let before = (
            self.dark,
            self.appearance,
            self.palette,
            self.ui_zoom,
            self.document_font_size,
            self.fonts.clone(),
            self.editor_preferences.clone(),
            self.autosave_enabled,
            self.note_aids.clone(),
            self.recovery_config.clone(),
            self.always_update_links,
            self.confirm_trash,
            self.home_note.clone(),
            self.home_note_vault.clone(),
        );
        let mut changed = false;
        ui.horizontal_top(|ui| {
            egui::Frame::new()
                .fill(ui.visuals().panel_fill)
                .inner_margin(crate::theme::space::margin(crate::theme::space::M, crate::theme::space::M))
                .show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(if width < 600.0 { 152.0 } else { 188.0 });
                        ui.spacing_mut().item_spacing.y = crate::theme::space::XS;
                        ui.set_min_height(height - 24.0);
                        let input = ui
                            .scope(|ui| {
                                let border = ui.visuals().widgets.noninteractive.bg_stroke.color;
                                ui.visuals_mut().extreme_bg_color = ui.visuals().window_fill;
                                ui.visuals_mut().widgets.inactive.bg_stroke =
                                    Stroke::new(1.0, border);
                                ui.add(
                                    crate::theme::text_field(
                                        TextEdit::singleline(&mut self.dialog_input)
                                            .hint_text("Search settings…"),
                                    )
                                    .desired_width(f32::INFINITY),
                                )
                            })
                            .inner;
                        crate::ui_probe::record(ctx, "dialog-input", input.rect);
                        if self.dialog_focus {
                            input.request_focus();
                            self.dialog_focus = false;
                        }
                        if input.has_focus() {
                            crate::ui_probe::record(ctx, "dialog-input-focused", input.rect);
                        }
                        let query = self.dialog_input.to_lowercase();
                        if (!self.settings_page.matches(&query)
                            || !self.settings_page_available(self.settings_page))
                            && let Some(page) = Page::ALL.into_iter().find(|page| {
                                self.settings_page_available(*page) && page.matches(&query)
                            })
                        {
                            self.settings_page = page;
                        }
                        ui.add_space(crate::theme::space::M);
                        ScrollArea::vertical()
                            .id_salt("settings-navigation")
                            .max_height(height - 60.0)
                            .show(ui, |ui| {
                                for page in Page::ALL {
                                    if page == Page::Appearance {
                                        ui.weak("Options");
                                        ui.add_space(crate::theme::space::XS);
                                    }
                                    if self.settings_page_available(page) && page.matches(&query) {
                                        let label = self.settings_page_label(page);
                                        let response = navigation_row(
                                            ui,
                                            page,
                                            label,
                                            page == self.settings_page,
                                        );
                                        crate::ui_probe::record(
                                            ctx,
                                            format!("settings-page:{label}"),
                                            response.rect,
                                        );
                                        if response.clicked() {
                                            self.settings_page = page;
                                        }
                                    }
                                }
                            });
                    });
                });
            ui.add_space(crate::theme::space::L);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - 24.0).max(140.0));
                ui.set_min_height(height);
                ui.add_space(crate::theme::space::XL);
                let button = theme::dialog_header(
                    ui,
                    self.settings_page_label(self.settings_page),
                    "Close settings",
                );
                crate::ui_probe::record(ctx, "settings-close", button.rect);
                *close |= button.clicked();
                ui.add_space(crate::theme::space::M);
                let query = self.dialog_input.to_lowercase();
                if !self.settings_page_available(self.settings_page)
                    || !self.settings_page.matches(&query)
                {
                    ui.weak("No settings found.");
                    return;
                }
                ctx.data_mut(|data| data.insert_temp(egui::Id::unique("settings-query"), query.clone()));
                let controls_top = ui.cursor().top();
                if self.settings_page == Page::Appearance {
                            group(ui, |ui| {
                                let mut outlines = theme::button_outlines(ctx);
                                if toggle(ui, "Button outlines", "Draw borders around buttons. Keyboard focus remains visible with outlines off.", "settings-button-outlines", &mut outlines) {
                                    match theme::set_button_outlines(ctx, outlines) {
                                        Ok(()) => theme::apply_appearance(ctx, self.appearance),
                                        Err(error) => self.error = Some(format!("Button outlines weren’t saved: {error}")),
                                    }
                                }
                            });
                }
                let fixed_controls_height = ui.cursor().top() - controls_top;
                let content = ScrollArea::vertical()
                    .id_salt(("settings-content", self.settings_page as u8))
                    .max_height((height - 100.0 - fixed_controls_height).max(80.0))
                    .show(ui, |ui| {
                        if self.settings_page == Page::Editor {
                            changed |= self.editor_settings(ui);
                            return;
                        }
                        if self.settings_page == Page::Appearance {
                            let palette_changed =
                                theme::palette::picker(ui, &mut self.palette, self.dark);
                            changed |= palette_changed;
                            if let Some(directory) = theme::palette::color_scheme_directory() {
                                ui.weak(format!(
                                    "Built-in scheme starting points are saved in {}",
                                    directory.display()
                                ));
                                ui.add_space(theme::space::S);
                            }
                            if self.palette == theme::palette::Palette::Custom {
                                self.custom_theme_controls(ui, ctx, palette_changed);
                            }
                        }
                        group(ui, |ui| match self.settings_page {
                            Page::Appearance => {
                                changed |=
                                    row(
                                        ui,
                                        "Base color scheme",
                                        "Follow your system or choose a light or dark appearance.",
                                        |ui| {
                                            let before = self.appearance;
                                            let response = egui::ComboBox::from_id_salt(
                                                "settings-color-scheme",
                                            )
                                            .icon(theme::combo_chevron)
                                            .selected_text(self.appearance.label())
                                            .show_ui(ui, |ui| {
                                                theme::menu_style(ui);
                                                for appearance in [theme::Appearance::System, theme::Appearance::Dark, theme::Appearance::Light] {
                                                    let label = appearance.label();
                                                    let response = ui.selectable_value(
                                                        &mut self.appearance,
                                                        appearance,
                                                        label,
                                                    );
                                                    crate::ui_probe::record(
                                                        ctx,
                                                        format!("settings-theme:{}", label),
                                                        response.rect,
                                                    );
                                                }
                                            });
                                            crate::ui_probe::record(
                                                ctx,
                                                "settings-dark",
                                                response.response.rect,
                                            );
                                            self.appearance != before
                                        },
                                    );
                                ui.separator();
                                changed |= row(
                                    ui,
                                    "Font size",
                                    "Font size in pixels that affects editing and reading views.",
                                    |ui| {
                                        let response = theme::slider(
                                            ui,
                                            egui::Slider::new(&mut self.document_font_size, 10..=30),
                                        );
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-font-size",
                                            response.rect,
                                        );
                                        response.changed()
                                    },
                                );
                                ui.separator();
                                let mut math_percent = theme::preferences::math_percent(ctx);
                                if row(ui, "Math size", "Size of formulas relative to the surrounding text. Applies to editing and reading views.", |ui| {
                                    let response = theme::slider(ui, egui::Slider::new(&mut math_percent, 80..=200).step_by(10.0).suffix("%"));
                                    crate::ui_probe::record(ctx, "settings-math-size", response.rect);
                                    response.changed()
                                }) && let Err(error) = theme::preferences::set_math_percent(ctx, math_percent) {
                                    self.error = Some(format!("Math size wasn’t saved: {error}"));
                                }
                                for (title, description, id, value, mono) in [
                                    (
                                        "Interface font",
                                        "Font for menus, sidebars and dialogs.",
                                        "settings-interface-font",
                                        &mut self.fonts.interface,
                                        false,
                                    ),
                                    (
                                        "Text font",
                                        "Font for editing and reading views.",
                                        "settings-text-font",
                                        &mut self.fonts.text,
                                        false,
                                    ),
                                    (
                                        "Monospace font",
                                        "Font for code blocks and inline code.",
                                        "settings-monospace-font",
                                        &mut self.fonts.monospace,
                                        true,
                                    ),
                                ] {
                                    ui.separator();
                                    let missing = self.missing_fonts.iter().any(|name| name == &*value);
                                    if missing {
                                        crate::notices::once(ctx, ("missing-font", &*value), format!("Could not load {value}. Using the default font."));
                                    }
                                    changed |= row(ui, title, description, |ui| {
                                        font_choice(ui, id, value, mono)
                                    });
                                }
                            }
                            Page::Interface => {
                                changed |= row(
                                    ui,
                                    "Zoom level",
                                    "Scale the interface and document together.",
                                    |ui| {
                                        let id = egui::Id::unique("zoom-draft");
                                        let draft = ctx.data(|d| d.get_temp::<f32>(id));
                                        let mut percent = draft.unwrap_or(self.ui_zoom * 100.0);
                                        let response = theme::slider(ui,
                                            egui::Slider::new(&mut percent, 75.0..=150.0)
                                                .step_by(5.0).fixed_decimals(0).suffix("%"));
                                        // Right-to-left settings rows put the value field to the left of the rail.
                                        let mut rail = response.rect;
                                        rail.min.x = rail.max.x - ui.spacing().slider_width;
                                        crate::ui_probe::record(ctx, "settings-zoom", rail);
                                        crate::ui_probe::metric(ctx, "interface-zoom", ctx.zoom_factor());
                                        if ctx.input(|i| i.pointer.primary_down())
                                            && (draft.is_some() || response.changed() || response.is_pointer_button_down_on()) {
                                            ctx.data_mut(|d| d.insert_temp(id, percent));
                                            false
                                        } else {
                                            if draft.is_some() { ctx.data_mut(|d| d.remove::<f32>(id)); }
                                            let commit = response.changed() || draft.is_some();
                                            if commit { self.ui_zoom = percent / 100.0; }
                                            commit
                                        }
                                    },
                                );
                                ui.separator();
                                ui.label("Sidebar shortcuts");
                                ui.weak("Drag shortcuts to reorder them. Right-click any shortcut to customize the sidebar.");
                                for (id, title) in theme::preferences::SHORTCUTS.into_iter().chain(theme::preferences::EXTRA_SHORTCUTS) {
                                    let mut visible = theme::preferences::shortcut_visible(ctx, id);
                                    let response = ui.checkbox(&mut visible, title);
                                    crate::ui_probe::record(ctx, format!("settings-shortcut:{id}"), response.rect);
                                    if response.changed() && let Err(error) = theme::preferences::set_shortcut_visible(ctx, id, visible) {
                                        self.error = Some(format!("Sidebar shortcut wasn’t saved: {error}"));
                                    }
                                }
                            }
                            Page::Editor => unreachable!(),
                            Page::Files => {
                                changed |= toggle(
                                    ui,
                                    "Automatically update internal links",
                                    "Update links when moving or renaming files.",
                                    "settings-update-move-links",
                                    &mut self.always_update_links,
                                );
                                ui.separator();
                                changed |= toggle(
                                    ui,
                                    "Confirm before moving to Trash",
                                    "Show a confirmation before moving files or folders to the system Trash.",
                                    "settings-confirm-trash",
                                    &mut self.confirm_trash,
                                );
                                ui.separator();
                                let current_root = self.vault.as_ref().map(|vault| vault.root.clone());
                                let mut set_default = None;
                                let mut clear_default = false;
                                let detail = match (&self.env_default_vault, &self.saved_default_vault) {
                                    (Some(env), _) => format!("Environment override: {}", env.display()),
                                    (None, Some(saved)) => saved.display().to_string(),
                                    (None, None) => "Not set (reopens last opened vault)".to_string(),
                                };
                                row(ui, "Default vault", &detail, |ui| {
                                    if self.saved_default_vault.is_some() {
                                        let clear = ui.button("Clear");
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-default-vault-clear",
                                            clear.rect,
                                        );
                                        if clear.clicked() {
                                            clear_default = true;
                                        }
                                    }
                                    if let Some(root) = &current_root
                                        && self.saved_default_vault.as_deref()
                                            != Some(root.as_path())
                                    {
                                        let use_current = ui.button("Use current");
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-default-vault-current",
                                            use_current.rect,
                                        );
                                        if use_current.clicked() {
                                            set_default = Some(root.clone());
                                        }
                                    }
                                    false
                                });
                                if let Some(root) = set_default {
                                    match rustidian::vaults::set_default_vault(&root) {
                                        Ok(saved) => {
                                            self.saved_default_vault = Some(saved);
                                            self.vault_manager.refresh();
                                            self.status = "Default vault saved".into();
                                            self.error = None;
                                        }
                                        Err(error) => self.error = Some(error),
                                    }
                                } else if clear_default {
                                    match rustidian::vaults::clear_default_vault() {
                                        Ok(()) => {
                                            self.saved_default_vault = None;
                                            self.vault_manager.refresh();
                                            self.status = "Default vault cleared".into();
                                            self.error = None;
                                        }
                                        Err(error) => self.error = Some(error),
                                    }
                                }
                            }
                            Page::Hotkeys => {
                                let before_voice = self.voice.clone();
                                row(ui, "Move within a table", "", |ui| {
                                    ui.weak("Ctrl+arrow keys or Ctrl+H/J/K/L");
                                    false
                                });
                                ui.separator();
                                for command in rustidian::commands::ranked("", Scope::Editor) {
                                    if !self.plugin_command_available(command.name) {
                                        continue;
                                    }
                                    if command.name == "Read aloud: toggle floating button" {
                                        voice_shortcut_text(
                                            ui,
                                            command.name,
                                            "Hide or show the floating read aloud button.",
                                            "settings-hotkey-floating-read-aloud",
                                            &mut self.voice.toggle_floating_button_shortcut,
                                            "Ctrl+R",
                                        );
                                        ui.separator();
                                    } else if !command.shortcut.is_empty() {
                                        row(ui, command.name, "", |ui| {
                                            if command.shortcut == "Delete" {
                                                ui.weak("Delete");
                                            } else {
                                                hotkeys::edit(ui, command);
                                            }
                                            false
                                        });
                                        ui.separator();
                                    }
                                }
                                if self.voice != before_voice
                                    && let Some(base) = rustidian::voice_account::state_base()
                                    && let Err(error) = self.voice.save(&base)
                                    && !super::voice_ui::reload_voice_settings_on_conflict(
                                        &mut self.voice,
                                        &error,
                                    )
                                {
                                    self.voice = before_voice;
                                }
                            }
                            Page::Plugins => {
                                self.import_controls(ui);
                                ui.separator();
                                if self.importing() { ui.disable(); }
                                let panel = crate::plugins::SIDEBAR;
                                if !self.removed_plugins.iter().any(|id| id == panel.id) {
                                    self.plugin_row(ui, panel);
                                    ui.separator();
                                }
                                for info in crate::plugins::BUILT_IN_PLUGINS {
                                    self.plugin_row(ui, info);
                                    ui.separator();
                                }
                            }
                            Page::Home => {
                                changed |= text(
                                    ui,
                                    "Home note",
                                    "One existing Markdown note opened by the ribbon button, Ctrl+Alt+H and the command palette from every vault. Use a vault-relative path in this vault; .md is optional.",
                                    "settings-home-note",
                                    &mut self.home_note,
                                    "Notes/Home",
                                );
                            }
                            Page::Daily => {
                                changed |= text(
                                    ui,
                                    "Date format",
                                    "How daily note file names are formatted.",
                                    "settings-daily-format",
                                    &mut self.note_aids.daily.format,
                                    "YYYY-MM-DD",
                                );
                                ui.separator();
                                changed |= text(
                                    ui,
                                    "New file location",
                                    "Folder for new daily notes.",
                                    "settings-daily-folder",
                                    &mut self.note_aids.daily.folder,
                                    "Vault folder",
                                );
                                ui.separator();
                                changed |= text(
                                    ui,
                                    "Template file location",
                                    "A note to use as the daily template.",
                                    "settings-daily-template",
                                    &mut self.note_aids.daily.template,
                                    "Optional template note",
                                );
                            }
                            Page::Templates => {
                                changed |= text(
                                    ui,
                                    "Template folder location",
                                    "Folder containing your templates.",
                                    "settings-template-folder",
                                    &mut self.note_aids.templates.folder,
                                    "Choose a vault folder",
                                );
                                ui.separator();
                                changed |= text(
                                    ui,
                                    "Date format",
                                    "Format for the date variable.",
                                    "settings-template-date",
                                    &mut self.note_aids.templates.date_format,
                                    "YYYY-MM-DD",
                                );
                                ui.separator();
                                changed |= text(
                                    ui,
                                    "Time format",
                                    "Format for the time variable.",
                                    "settings-template-time",
                                    &mut self.note_aids.templates.time_format,
                                    "HH:mm",
                                );
                            }
                            Page::Unique => {
                                changed |= text(
                                    ui,
                                    "New file location",
                                    "Folder for unique notes.",
                                    "settings-unique-folder",
                                    &mut self.note_aids.unique.folder,
                                    "Vault folder",
                                );
                                ui.separator();
                                changed |= text(
                                    ui,
                                    "Template file location",
                                    "A note to use as the template.",
                                    "settings-unique-template",
                                    &mut self.note_aids.unique.template,
                                    "Optional template note",
                                );
                                ui.separator();
                                changed |= text(
                                    ui,
                                    "Unique prefix format",
                                    "Date format for unique note names.",
                                    "settings-unique-format",
                                    &mut self.note_aids.unique.format,
                                    "YYYYMMDDHHmm",
                                );
                            }
                            Page::ReadAloud => self.voice_settings(ui),
                            Page::Recovery => {
                                changed |= row(
                                    ui,
                                    "Snapshot interval",
                                    "Minutes between recovery snapshots.",
                                    |ui| {
                                        let response = ui.add(
                                            egui::DragValue::new(
                                                &mut self.recovery_config.interval_minutes,
                                            )
                                            .range(0.0..=f64::MAX)
                                            .speed(0.1),
                                        );
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-recovery-interval",
                                            response.rect,
                                        );
                                        response.changed()
                                    },
                                );
                                ui.separator();
                                changed |=
                                    row(ui, "History length", "Days to keep snapshots.", |ui| {
                                        let response = ui.add(
                                            egui::DragValue::new(
                                                &mut self.recovery_config.keep_days,
                                            )
                                            .range(1.0..=f64::MAX),
                                        );
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-recovery-days",
                                            response.rect,
                                        );
                                        response.changed()
                                    });
                                ui.separator();
                                row(
                                    ui,
                                    "Snapshots",
                                    "Review or clear the saved recovery history.",
                                    |ui| {
                                        let ready = !self.recovery_manager.active();
                                        let clear =
                                            ui.add_enabled(ready, egui::Button::new("Clear"));
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-recovery-clear",
                                            clear.rect,
                                        );
                                        if clear.clicked() {
                                            *recovery_action = Some(true);
                                        }
                                        let view = ui.add_enabled(ready, egui::Button::new("View"));
                                        crate::ui_probe::record(
                                            ctx,
                                            "settings-recovery-view",
                                            view.rect,
                                        );
                                        if ready {
                                            crate::ui_probe::record(
                                                ctx,
                                                "settings-recovery-view-ready",
                                                view.rect,
                                            );
                                        }
                                        if view.clicked() {
                                            *recovery_action = Some(false);
                                        }
                                        false
                                    },
                                );
                            }
                        });
                        if self.settings_page == Page::Hotkeys {
                            ui.add_space(crate::theme::space::M);
                            ui.weak("Click a shortcut and press a new combination. Escape cancels.");
                        }
                    });
                crate::ui_probe::record(ctx, "settings-viewport", content.inner_rect);
            });
        });
        if changed {
            if self.fonts != before.5 {
                self.missing_fonts = theme::set_fonts(ctx, &self.fonts);
            }
            theme::palette::select(ctx, self.palette);
            theme::apply_appearance(ctx, self.appearance);
            self.dark = ctx.theme() == egui::Theme::Dark;
            if let Err(error) = self.write_session() {
                (
                    self.dark,
                    self.appearance,
                    self.palette,
                    self.ui_zoom,
                    self.document_font_size,
                    self.fonts,
                    self.editor_preferences,
                    self.autosave_enabled,
                    self.note_aids,
                    self.recovery_config,
                    self.always_update_links,
                    self.confirm_trash,
                    self.home_note,
                    self.home_note_vault,
                ) = before;
                self.error = Some(format!("Settings weren’t saved: {error}"));
                self.missing_fonts = theme::set_fonts(ctx, &self.fonts);
                theme::palette::select(ctx, self.palette);
                theme::apply_appearance(ctx, self.appearance);
            } else {
                if self.palette != before.2 {
                    theme::palette::remember(self.palette);
                }
                if self.appearance != before.1 {
                    theme::palette::remember_appearance(self.appearance);
                }
                self.settings_saved();
                if self.home_note != before.12 {
                    self.save_home_note();
                }
            }
            ctx.set_zoom_factor(self.ui_zoom);
            ctx.request_repaint();
        }
    }
}

fn row(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    control: impl FnOnce(&mut egui::Ui) -> bool,
) -> bool {
    ui.add_space(crate::theme::space::M);
    // One label column and one control column, so every control starts on the same
    // left edge whatever its label's length.
    let label_width =
        (ui.available_width() - theme::space::SETTINGS_CONTROL_WIDTH - ui.spacing().item_spacing.x)
            .max(100.0);
    let changed = ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(label_width, 0.0),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_min_width(label_width);
                ui.spacing_mut().item_spacing.y = crate::theme::space::XS;
                ui.label(title);
                if !description.is_empty() {
                    ui.label(RichText::new(description).size(13.0).weak());
                }
            },
        );
        ui.with_layout(Layout::right_to_left(Align::Center), control)
            .inner
    });
    reveal_match(ui, title, changed.response.rect);
    ui.add_space(crate::theme::space::M);
    changed.inner
}

/// The settings row layout, for the Read aloud page (`voice_ui`).
pub(super) fn voice_row(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    control: impl FnOnce(&mut egui::Ui) -> bool,
) -> bool {
    row(ui, title, description, control)
}

pub(super) fn voice_toggle(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    id: &str,
    value: &mut bool,
) -> bool {
    toggle(ui, title, description, id, value)
}

pub(super) fn voice_shortcut_text(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    id: &str,
    value: &mut String,
    hint: &str,
) -> bool {
    text(ui, title, description, id, value, hint)
}

/// Searching settings scrolls the first matching row into view, once per query.
fn reveal_match(ui: &egui::Ui, title: &str, rect: egui::Rect) {
    let (query, shown): (String, Option<String>) = ui.ctx().data(|data| {
        (
            data.get_temp(egui::Id::unique("settings-query"))
                .unwrap_or_default(),
            data.get_temp(egui::Id::unique("settings-query-shown")),
        )
    });
    let title = title.to_lowercase();
    if query.is_empty()
        || shown.as_deref() == Some(query.as_str())
        || !query.split_whitespace().all(|word| title.contains(word))
    {
        return;
    }
    ui.scroll_to_rect(rect, Some(Align::Center));
    ui.ctx()
        .data_mut(|data| data.insert_temp(egui::Id::unique("settings-query-shown"), query));
}

/// An installed font family, or the default (empty), with a search field.
fn font_choice(ui: &mut egui::Ui, id: &str, value: &mut String, mono: bool) -> bool {
    let before = value.clone();
    let search_id = egui::Id::unique(id).with("search");
    let response = egui::ComboBox::from_id_salt(id)
        .icon(theme::combo_chevron)
        .width(theme::space::SETTINGS_CONTROL_WIDTH)
        .height(320.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .selected_text(if value.is_empty() {
            "Default"
        } else {
            value.as_str()
        })
        .show_ui(ui, |ui| {
            theme::menu_style(ui);
            // Each opening starts with an empty, focused search.
            let opened = ui
                .data_mut(|data| data.remove_temp::<bool>(search_id.with("opened")))
                .is_some();
            let mut search: String = if opened {
                String::new()
            } else {
                ui.data(|data| data.get_temp(search_id)).unwrap_or_default()
            };
            let field = ui.add(
                egui::TextEdit::singleline(&mut search)
                    .align(egui::Align2::LEFT_CENTER)
                    .hint_text("Search fonts")
                    .desired_width(f32::INFINITY),
            );
            if opened {
                field.request_focus();
            }
            crate::ui_probe::record(ui.ctx(), format!("{id}-search"), field.rect);
            ui.data_mut(|data| data.insert_temp(search_id, search.clone()));
            let search = search.to_lowercase();
            let names = std::iter::once("").chain(
                theme::fonts::installed(mono)
                    .iter()
                    .map(String::as_str)
                    .filter(|name| name.to_lowercase().contains(&search)),
            );
            for name in names {
                let label = if name.is_empty() { "Default" } else { name };
                let response = ui.selectable_label(*value == name, label);
                crate::ui_probe::record(ui.ctx(), format!("{id}:{label}"), response.rect);
                if response.clicked() {
                    *value = name.to_owned();
                    ui.close();
                }
            }
        });
    if response.response.clicked() {
        ui.data_mut(|data| data.insert_temp(search_id.with("opened"), true));
    }
    crate::ui_probe::record(ui.ctx(), id, response.response.rect);
    *value != before
}

fn toggle(ui: &mut egui::Ui, title: &str, description: &str, id: &str, value: &mut bool) -> bool {
    row(ui, title, description, |ui| {
        let response = switch(ui, value);
        crate::ui_probe::record(ui.ctx(), id, response.rect);
        response.changed()
    })
}

fn text(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    id: &str,
    value: &mut String,
    hint: &str,
) -> bool {
    row(ui, title, description, |ui| {
        let response = ui
            .scope(|ui| {
                let border = ui.visuals().widgets.noninteractive.bg_stroke.color;
                ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, border);
                ui.add(
                    crate::theme::text_field(
                        TextEdit::singleline(value).id_salt(id).hint_text(hint),
                    )
                    .desired_width(ui.available_width()),
                )
            })
            .inner;
        crate::ui_probe::record(ui.ctx(), id, response.rect);
        response.changed()
    })
}

fn navigation_row(ui: &mut egui::Ui, page: Page, label: &str, selected: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), theme::space::ROW),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, label)
    });
    if selected || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(
            rect,
            theme::radius::ROW,
            if selected {
                ui.visuals().selection.bg_fill
            } else {
                theme::hover_fill(ui)
            },
        );
    }
    theme::control_feedback(ui, &response);
    let icon = match page {
        Page::Appearance => Icon::Appearance,
        Page::Interface => Icon::SidebarLeft,
        Page::Editor => Icon::Edit,
        Page::Files => Icon::Files,
        Page::Hotkeys => Icon::Commands,
        Page::Plugins => Icon::Agent,
        Page::Home => Icon::Home,
        Page::Daily => Icon::DailyNote,
        Page::Templates => Icon::Templates,
        Page::Unique => Icon::NewNote,
        Page::Recovery => Icon::Recovery,
        Page::ReadAloud => Icon::Reading,
    };
    theme::icon_image(icon, ui.visuals().weak_text_color()).paint_at(
        ui,
        egui::Rect::from_center_size(
            egui::pos2(rect.left() + 16.0, rect.center().y),
            egui::vec2(16.0, 16.0),
        ),
    );
    ui.painter().text(
        egui::pos2(rect.left() + 32.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        ui.visuals().text_color(),
    );
    response
}

fn switch(ui: &mut egui::Ui, value: &mut bool) -> egui::Response {
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(40.0, 22.0), egui::Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Switch, ui.is_enabled(), *value, "")
    });
    let fill = if *value {
        theme::accent(ui)
    } else {
        Color32::from_gray(if ui.visuals().dark_mode { 63 } else { 190 })
    };
    ui.painter().rect_filled(rect, 11, fill);
    ui.painter().circle_filled(
        egui::pos2(
            if *value {
                rect.right() - 11.0
            } else {
                rect.left() + 11.0
            },
            rect.center().y,
        ),
        9.0,
        Color32::WHITE,
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            13,
            Stroke::new(1.0, theme::accent(ui)),
            egui::StrokeKind::Outside,
        );
    }
    response
}

fn choice(
    ui: &mut egui::Ui,
    title: &str,
    description: &str,
    id: &str,
    value: &mut bool,
    labels: [&str; 2],
) -> bool {
    row(ui, title, description, |ui| {
        let before = *value;
        let response = egui::ComboBox::from_id_salt(id)
            .icon(theme::combo_chevron)
            .selected_text(labels[usize::from(*value)])
            .show_ui(ui, |ui| {
                theme::menu_style(ui);
                for (i, label) in labels.into_iter().enumerate() {
                    let r = ui.selectable_value(value, i == 1, label);
                    crate::ui_probe::record(ui.ctx(), format!("{id}:{label}"), r.rect);
                }
            });
        crate::ui_probe::record(ui.ctx(), id, response.response.rect);
        *value != before
    })
}

fn group<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(theme::radius::CARD)
        .inner_margin(crate::theme::space::margin(crate::theme::space::XL, 0.0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            contents(ui)
        })
        .inner
}
