use eframe::egui::{self, Color32, FontId, Stroke};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

const EXPORTED_SCHEMES: [Palette; 8] = [
    Palette::Teal,
    Palette::LoveSpace,
    Palette::ElpisGold,
    Palette::Signature,
    Palette::Kanagawa,
    Palette::MidnightIce,
    Palette::Forest,
    Palette::Christmas,
];

fn hex(color: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b())
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Palette {
    LoveSpace,
    ElpisGold,
    Signature,
    Kanagawa,
    MidnightIce,
    Forest,
    Christmas,
    Custom,
    #[default]
    #[serde(other)]
    Teal,
}

impl Palette {
    pub fn name(self) -> &'static str {
        match self {
            Self::Teal => "Original teal",
            Self::LoveSpace => "Love Space",
            Self::ElpisGold => "Elpis Gold",
            Self::Signature => "Signature",
            Self::Kanagawa => "Kanagawa",
            Self::MidnightIce => "Midnight Ice",
            Self::Forest => "Forest",
            Self::Christmas => "Christmas",
            Self::Custom => "Custom",
        }
    }

    pub fn accent(self, dark: bool) -> Color32 {
        let rgb = match (self, dark) {
            (Self::Teal | Self::Custom, true) => [101, 183, 182],
            (Self::Teal | Self::Custom, false) => [14, 117, 124],
            (Self::LoveSpace, true) => [243, 121, 134],
            (Self::LoveSpace, false) => [184, 50, 72],
            (Self::ElpisGold, true) => [242, 169, 59],
            (Self::ElpisGold, false) => [126, 76, 0],
            (Self::Signature, true) => [250, 118, 107],
            (Self::Signature, false) => [177, 15, 75],
            (Self::Kanagawa, true) => [240, 192, 109],
            (Self::Kanagawa, false) => [144, 93, 20],
            (Self::MidnightIce, true) => [111, 140, 255],
            (Self::MidnightIce, false) => [52, 87, 213],
            (Self::Christmas, true) => [255, 121, 118],
            (Self::Christmas, false) => [172, 28, 47],
            (Self::Forest, true) => [116, 184, 141],
            (Self::Forest, false) => [35, 107, 67],
        };
        Color32::from_rgb(rgb[0], rgb[1], rgb[2])
    }

    pub fn background(self, dark: bool) -> Color32 {
        let rgb = match (self, dark) {
            (Self::Teal | Self::Custom, true) => [23, 27, 29],
            (Self::Teal | Self::Custom, false) => [247, 246, 242],
            // Love Space keeps its own quiet wine-tinted surface. The matchmaking
            // reference supplies interaction behavior, not a wholesale neutral skin.
            (Self::LoveSpace, true) => [29, 23, 27],
            (Self::LoveSpace, false) => [251, 245, 245],
            (Self::ElpisGold, true) => [28, 27, 23],
            (Self::ElpisGold, false) => [251, 248, 239],
            (Self::Signature, true) => [31, 31, 40],
            (Self::Signature, false) => [252, 245, 242],
            (Self::Kanagawa, true) => [31, 31, 40],
            (Self::Kanagawa, false) => [253, 249, 243],
            (Self::MidnightIce, true) => [17, 19, 24],
            (Self::MidnightIce, false) => [244, 247, 251],
            (Self::Christmas, true) => [14, 38, 33],
            (Self::Christmas, false) => [255, 249, 235],
            (Self::Forest, true) => [22, 29, 25],
            (Self::Forest, false) => [244, 248, 245],
        };
        Color32::from_rgb(rgb[0], rgb[1], rgb[2])
    }

    pub fn side(self, dark: bool) -> Color32 {
        if self == Self::Christmas {
            return if dark {
                Color32::from_rgb(8, 25, 22)
            } else {
                Color32::from_rgb(225, 236, 224)
            };
        }
        // Midnight Ice mirrors the Elpis Ice theme it is named for, whose
        // sidebar sits closer to the page than a uniform dimming would put it.
        if self == Self::MidnightIce {
            let rgb = if dark { [12, 14, 17] } else { [238, 240, 244] };
            return Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        }
        let background = self.background(dark);
        let scale = if dark { 0.77 } else { 0.94 };
        Color32::from_rgb(
            (f32::from(background.r()) * scale) as u8,
            (f32::from(background.g()) * scale) as u8,
            (f32::from(background.b()) * scale) as u8,
        )
    }

    /// Optional exact foreground (primary text) color. `None` keeps the shared
    /// default; themes with a strong surface tint can ask for a matched ink.
    pub fn foreground(self, _dark: bool) -> Option<Color32> {
        None
    }

    /// Optional exact muted text color, paired with `foreground`.
    pub fn muted(self, _dark: bool) -> Option<Color32> {
        None
    }

    pub(crate) fn colors(self, dark: bool) -> super::custom::Colors {
        super::custom::Colors {
            background: self.background(dark),
            sidebar: self.side(dark),
            accent: self.accent(dark),
            text: self.foreground(dark).unwrap_or(if dark {
                super::DARK_TEXT
            } else {
                Color32::from_rgb(37, 37, 36)
            }),
            muted: self.muted(dark).unwrap_or(if dark {
                super::DARK_MUTED
            } else {
                super::LIGHT_MUTED
            }),
        }
    }

    fn slug(self) -> &'static str {
        match self {
            Self::Teal => "original-teal",
            Self::LoveSpace => "love-space",
            Self::ElpisGold => "elpis-gold",
            Self::Signature => "signature",
            Self::Kanagawa => "kanagawa",
            Self::MidnightIce => "midnight-ice",
            Self::Forest => "forest",
            Self::Christmas => "christmas",
            Self::Custom => "custom",
        }
    }

    fn color_scheme_css(self) -> String {
        let mut css = format!(
            "/* Rustidian color scheme: {}.\n   Starting point for custom styling; edit a copy in theme.css. */\n",
            self.name()
        );
        for line in super::custom::TEMPLATE.lines() {
            let mut replaced = false;
            for (dark, label) in [(false, "light"), (true, "dark")] {
                let colors = self.colors(dark);
                for (role, color) in [
                    ("background", colors.background),
                    ("sidebar", colors.sidebar),
                    ("accent", colors.accent),
                    ("text", colors.text),
                    ("muted", colors.muted),
                ] {
                    let variable = format!("--{label}-{role}:");
                    if line.trim_start().starts_with(&variable) {
                        let indent = &line[..line.len() - line.trim_start().len()];
                        let _ = writeln!(css, "{indent}{variable} {};", hex(color));
                        replaced = true;
                    }
                }
            }
            if !replaced {
                css.push_str(line);
                css.push('\n');
            }
        }
        css
    }

    pub fn logo(self) -> (&'static str, &'static [u8]) {
        match self {
            Self::Forest => (
                "bytes://rustidian/forest.png",
                include_bytes!("../assets/brand/forest.png"),
            ),
            Self::Christmas => (
                "bytes://rustidian/christmas.png",
                include_bytes!("../assets/brand/christmas.png"),
            ),
            Self::Teal | Self::Custom => (
                "bytes://rustidian/original.png",
                include_bytes!("../assets/brand/rustidian.png"),
            ),
            Self::MidnightIce => (
                "bytes://rustidian/midnight-ice.png",
                include_bytes!("../assets/brand/midnight-ice.png"),
            ),
            Self::LoveSpace => (
                "bytes://rustidian/love-space.png",
                include_bytes!("../assets/brand/love-space.png"),
            ),
            Self::ElpisGold | Self::Kanagawa => (
                "bytes://rustidian/elpis-gold.png",
                include_bytes!("../assets/brand/elpis-gold.png"),
            ),
            Self::Signature => (
                "bytes://rustidian/signature.png",
                include_bytes!("../assets/brand/signature.png"),
            ),
        }
    }
}

fn id() -> egui::Id {
    egui::Id::unique("rustidian-palette")
}

pub fn current(ctx: &egui::Context) -> Palette {
    ctx.data(|data| data.get_temp(id()).unwrap_or_default())
}

/// The palette belongs to the app, not to one vault: every vault, folder and file opens in the
/// palette chosen last. One small file beside the per-vault sessions holds it.
pub fn global_file(state_base: &std::path::Path) -> std::path::PathBuf {
    rustidian::paths::app_directory(state_base).join("palette")
}

pub(super) fn state_base() -> Option<std::path::PathBuf> {
    rustidian::paths::state_base()
}

/// Where the built-in schemes are exported for copying into a custom theme.
pub fn color_scheme_directory() -> Option<std::path::PathBuf> {
    state_base().map(|base| rustidian::paths::app_directory(&base).join("color-schemes"))
}

/// Write each built-in scheme once. Existing files belong to the user: they may
/// be edited examples, so upgrades never overwrite them.
pub fn export_color_schemes() -> Result<Option<std::path::PathBuf>, String> {
    let Some(base) = state_base() else {
        return Ok(None);
    };
    export_color_schemes_in(&base)
        .map(Some)
        .map_err(|error| format!("Cannot export the built-in color schemes: {error}"))
}

fn export_color_schemes_in(state_base: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    let directory = rustidian::paths::app_directory(state_base).join("color-schemes");
    std::fs::create_dir_all(&directory)?;
    for palette in EXPORTED_SCHEMES {
        let path = directory.join(format!("{}.css", palette.slug()));
        match std::fs::symlink_metadata(&path) {
            Ok(_) => continue,
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
            Err(_) => {}
        }
        let temporary = directory.join(format!("{}.css.tmp", palette.slug()));
        std::fs::write(&temporary, palette.color_scheme_css())?;
        if let Err(error) = std::fs::rename(&temporary, &path) {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }
    }
    Ok(directory)
}

pub fn read_global(state_base: &std::path::Path) -> Option<Palette> {
    serde_json::from_slice(&std::fs::read(global_file(state_base)).ok()?).ok()
}

pub fn write_global(state_base: &std::path::Path, palette: Palette) -> std::io::Result<()> {
    let path = global_file(state_base);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, serde_json::to_vec(&palette)?)?;
    std::fs::rename(temporary, path)
}

/// The palette to open with: the app-wide choice, or this session's own the first time (which
/// then becomes the app-wide choice, so an existing palette is kept when upgrading).
pub fn open_with(session: Palette) -> Palette {
    let Some(base) = state_base() else {
        return session;
    };
    read_global(&base).unwrap_or_else(|| {
        let _ = write_global(&base, session);
        session
    })
}

/// The app-wide palette for a vault that has no saved session yet; teal until one is chosen.
pub fn app_wide() -> Palette {
    state_base()
        .and_then(|base| read_global(&base))
        .unwrap_or_default()
}

/// Light, dark or system also belongs to the app: switching vault never changes it (5 Nov).
fn appearance_file(state_base: &std::path::Path) -> std::path::PathBuf {
    rustidian::paths::app_directory(state_base).join("appearance")
}

fn read_appearance(state_base: &std::path::Path) -> Option<super::Appearance> {
    serde_json::from_slice(&std::fs::read(appearance_file(state_base)).ok()?).ok()
}

fn write_appearance(
    state_base: &std::path::Path,
    appearance: super::Appearance,
) -> std::io::Result<()> {
    let path = appearance_file(state_base);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, serde_json::to_vec(&appearance)?)?;
    std::fs::rename(temporary, path)
}

/// The appearance to open with: the app-wide choice, or this session's own the first time.
pub fn open_appearance_with(session: super::Appearance) -> super::Appearance {
    let Some(base) = state_base() else {
        return session;
    };
    read_appearance(&base).unwrap_or_else(|| {
        let _ = write_appearance(&base, session);
        session
    })
}

/// The app-wide appearance for a vault that has no saved session yet.
pub fn app_wide_appearance() -> super::Appearance {
    state_base()
        .and_then(|base| read_appearance(&base))
        .unwrap_or_default()
}

/// Remember an appearance chosen by the user for every vault.
pub fn remember_appearance(appearance: super::Appearance) {
    if let Some(base) = state_base() {
        let _ = write_appearance(&base, appearance);
    }
}

/// Remember a palette chosen in Settings for every vault.
pub fn remember(palette: Palette) {
    if let Some(base) = state_base() {
        let _ = write_global(&base, palette);
    }
}

pub fn select(ctx: &egui::Context, palette: Palette) {
    let previous = ctx.data(|data| data.get_temp::<Palette>(id()));
    ctx.data_mut(|data| data.insert_temp(id(), palette));
    if previous != Some(palette) {
        // Decode only on selection; inactive themes add no startup image work.
        if let Ok(image) = image::load_from_memory(palette.logo().1) {
            let image = image.thumbnail(128, 128).into_rgba8();
            let (width, height) = image.dimensions();
            ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(std::sync::Arc::new(
                egui::IconData {
                    rgba: image.into_raw(),
                    width,
                    height,
                },
            ))));
        }
        #[cfg(target_os = "linux")]
        if let Err(error) = sync_launcher_icon(palette) {
            eprintln!("Cannot update Rustidian's launcher icon: {error}");
        }
    }
}

/// Shows the palette's logo in the dock by replacing the themed `rustidian`
/// icon. Launcher files are never edited: GNOME reloads a changed entry and
/// then loses track of the running window (no running mark, no raise).
#[cfg(target_os = "linux")]
fn sync_launcher_icon(palette: Palette) -> std::io::Result<()> {
    use std::{io::Write, path::PathBuf};
    let Some(data) = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
    else {
        return Ok(());
    };
    let theme = data.join("icons/hicolor");
    let icon = theme.join("256x256/apps/rustidian.png");
    if std::fs::read(&icon).ok().as_deref() == Some(palette.logo().1) {
        return Ok(());
    }
    let parent = icon.parent().expect("The icon path has a parent");
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(palette.logo().1)?;
    file.persist(&icon)?;
    // Icon themes rescan only when the theme folder's time changes.
    std::fs::File::open(&theme)?.set_modified(std::time::SystemTime::now())
}

pub fn picker(ui: &mut egui::Ui, selected: &mut Palette, dark: bool) -> bool {
    let before = *selected;
    ui.strong("Palette");
    ui.add_space(crate::theme::space::S);
    egui::ScrollArea::vertical()
        .id_salt("theme-cards")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let columns = if ui.available_width() >= 620.0 {
                5.0
            } else {
                4.0
            };
            let width = ((ui.available_width() - (columns - 1.0) * ui.spacing().item_spacing.x)
                / columns)
                .clamp(112.0, 210.0);
            ui.horizontal_wrapped(|ui| {
                for palette in [
                    Palette::Teal,
                    Palette::LoveSpace,
                    Palette::ElpisGold,
                    Palette::Signature,
                    Palette::Kanagawa,
                    Palette::MidnightIce,
                    Palette::Forest,
                    Palette::Christmas,
                    Palette::Custom,
                ] {
                    let (rect, response) =
                        ui.allocate_exact_size(egui::vec2(width, 154.0), egui::Sense::click());
                    let active = *selected == palette;
                    let colors = super::palette_colors(ui.ctx(), palette, dark);
                    let accent = colors.accent;
                    let background = colors.background;
                    ui.painter()
                        .rect_filled(rect, super::radius::CARD, background);
                    ui.painter().rect_stroke(
                        rect,
                        super::radius::CARD,
                        Stroke::new(
                            if active || response.has_focus() {
                                2.0
                            } else {
                                1.0
                            },
                            if active || response.hovered() || response.has_focus() {
                                accent
                            } else {
                                ui.visuals().widgets.noninteractive.bg_stroke.color
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    let (uri, bytes) = palette.logo();
                    egui::Image::from_bytes(uri, bytes).paint_at(
                        ui,
                        egui::Rect::from_center_size(
                            egui::pos2(rect.center().x, rect.top() + 32.0),
                            egui::vec2(44.0, 44.0),
                        ),
                    );
                    let foreground = if palette == Palette::Custom {
                        colors.text
                    } else if dark {
                        Color32::from_rgb(233, 229, 220)
                    } else {
                        Color32::from_rgb(34, 42, 43)
                    };
                    ui.painter().text(
                        egui::pos2(rect.center().x, rect.top() + 65.0),
                        egui::Align2::CENTER_TOP,
                        palette.name(),
                        FontId::proportional(13.0),
                        foreground,
                    );
                    let swatches = match palette {
                        Palette::Signature => [
                            Color32::from_rgb(207, 18, 89),
                            Color32::from_rgb(250, 118, 107),
                            Color32::from_rgb(255, 216, 115),
                            colors.sidebar,
                        ],
                        _ => [
                            accent,
                            accent.gamma_multiply(0.7),
                            foreground,
                            colors.sidebar,
                        ],
                    };
                    let gap = super::space::XS;
                    let swatch_width = (width - 2.0 * super::space::M - 3.0 * gap) / 4.0;
                    for (index, color) in swatches.into_iter().enumerate() {
                        let swatch = egui::Rect::from_min_size(
                            rect.min
                                + egui::vec2(
                                    super::space::M + index as f32 * (swatch_width + gap),
                                    91.0,
                                ),
                            egui::vec2(swatch_width, 18.0),
                        );
                        ui.painter().rect_filled(swatch, 3, color);
                    }
                    ui.painter().text(
                        egui::pos2(rect.center().x, rect.top() + 128.0),
                        egui::Align2::CENTER_CENTER,
                        if active { "Selected" } else { "Use palette" },
                        FontId::proportional(12.0),
                        accent,
                    );
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("settings-palette:{}", palette.name()),
                        rect,
                    );
                    if response.clicked()
                        || response.has_focus()
                            && ui.input(|input| input.key_pressed(egui::Key::Enter))
                    {
                        *selected = palette;
                    }
                }
            });
        });
    ui.add_space(crate::theme::space::M);
    before != *selected
}

#[cfg(test)]
mod global_tests {
    use super::*;

    #[test]
    fn the_chosen_palette_is_kept_for_every_vault() {
        let base = tempfile::tempdir().unwrap();
        assert!(read_global(base.path()).is_none());
        write_global(base.path(), Palette::LoveSpace).unwrap();
        assert!(read_global(base.path()) == Some(Palette::LoveSpace));
        write_global(base.path(), Palette::Signature).unwrap();
        assert!(read_global(base.path()) == Some(Palette::Signature));
        assert!(!global_file(base.path()).with_extension("tmp").exists());
    }

    #[test]
    fn light_dark_or_system_is_kept_for_every_vault() {
        use crate::theme::Appearance;
        let base = tempfile::tempdir().unwrap();
        assert!(read_appearance(base.path()).is_none());
        write_appearance(base.path(), Appearance::Dark).unwrap();
        assert_eq!(read_appearance(base.path()), Some(Appearance::Dark));
        write_appearance(base.path(), Appearance::Light).unwrap();
        assert_eq!(read_appearance(base.path()), Some(Appearance::Light));
    }

    #[test]
    fn love_space_keeps_its_rose_readable_on_its_surfaces() {
        fn contrast(first: Color32, second: Color32) -> f32 {
            let luminance = |color: Color32| {
                let linear = |channel: u8| {
                    let value = f32::from(channel) / 255.0;
                    if value <= 0.04045 {
                        value / 12.92
                    } else {
                        ((value + 0.055) / 1.055).powf(2.4)
                    }
                };
                0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
            };
            let (high, low) = (
                luminance(first).max(luminance(second)),
                luminance(first).min(luminance(second)),
            );
            (high + 0.05) / (low + 0.05)
        }
        for dark in [false, true] {
            let accent = Palette::LoveSpace.accent(dark);
            for surface in [
                Palette::LoveSpace.background(dark),
                Palette::LoveSpace.side(dark),
            ] {
                assert!(
                    contrast(accent, surface) >= 4.5,
                    "Love Space accent on {surface:?}, dark {dark}: {}",
                    contrast(accent, surface)
                );
            }
        }
    }

    #[test]
    fn exported_schemes_round_trip_to_their_runtime_colors() {
        for palette in EXPORTED_SCHEMES {
            let theme = crate::theme::custom::parse(&palette.color_scheme_css())
                .unwrap_or_else(|error| panic!("{} did not parse: {error}", palette.name()));
            for dark in [false, true] {
                assert_eq!(
                    theme.colors(dark),
                    palette.colors(dark),
                    "{} dark={dark}",
                    palette.name()
                );
            }
        }
    }

    #[test]
    fn scheme_export_writes_missing_files_without_overwriting_edits() {
        let base = tempfile::tempdir().unwrap();
        let directory = export_color_schemes_in(base.path()).unwrap();
        let names: Vec<_> = EXPORTED_SCHEMES
            .iter()
            .map(|palette| format!("{}.css", palette.slug()))
            .collect();
        for name in &names {
            assert!(directory.join(name).is_file(), "{name} was not exported");
        }
        assert_eq!(std::fs::read_dir(&directory).unwrap().count(), names.len());

        let teal = directory.join("original-teal.css");
        let edited = b"/* an edited starting point */\n:root { --accent: #123456; }\n";
        std::fs::write(&teal, edited).unwrap();
        let forest = directory.join("forest.css");
        std::fs::remove_file(&forest).unwrap();
        export_color_schemes_in(base.path()).unwrap();
        assert_eq!(std::fs::read(&teal).unwrap(), edited);
        assert!(crate::theme::custom::parse(&std::fs::read_to_string(&forest).unwrap()).is_ok());
        assert!(!directory.join("forest.css.tmp").exists());
    }

    #[test]
    fn a_damaged_file_means_no_choice_not_a_crash() {
        let base = tempfile::tempdir().unwrap();
        let path = global_file(base.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"{not json").unwrap();
        assert!(read_global(base.path()).is_none());
    }
}
