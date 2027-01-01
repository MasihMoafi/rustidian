use eframe::egui::{self, Color32, FontFamily, FontId, Stroke, TextStyle, Visuals};

#[path = "emoji_glyphs.rs"]
mod emoji_glyphs;

#[path = "palette.rs"]
pub mod palette;

#[path = "theme/custom.rs"]
pub mod custom;

#[path = "fonts.rs"]
pub mod fonts;
#[cfg(target_os = "macos")]
#[path = "macos_font.rs"]
mod macos_font;
#[path = "theme/preferences.rs"]
pub mod preferences;
#[path = "system_theme.rs"]
mod system_theme;
pub use system_theme::SystemTheme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Dark,
    Light,
}

impl Appearance {
    pub fn from_dark(dark: bool) -> Self {
        if dark { Self::Dark } else { Self::Light }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }

    fn preference(self) -> egui::ThemePreference {
        match self {
            Self::System => egui::ThemePreference::System,
            Self::Dark => egui::ThemePreference::Dark,
            Self::Light => egui::ThemePreference::Light,
        }
    }
}

pub const ACCENT: Color32 = Color32::from_rgb(101, 183, 182);
pub const DARK_BG: Color32 = Color32::from_rgb(23, 27, 29);
pub const DARK_SIDE: Color32 = Color32::from_rgb(17, 21, 23);
pub const DARK_TEXT: Color32 = Color32::from_rgb(230, 224, 211);
pub const DARK_MUTED: Color32 = Color32::from_rgb(155, 165, 165);
pub const LIGHT_MUTED: Color32 = Color32::from_rgb(101, 112, 113);
pub const DARK_FAINT: Color32 = Color32::from_rgb(104, 115, 117);
pub const DEFAULT_DOCUMENT_FONT_SIZE: u8 = 18;

pub(crate) fn palette_colors(
    ctx: &egui::Context,
    palette: palette::Palette,
    dark: bool,
) -> custom::Colors {
    if palette == palette::Palette::Custom {
        return custom::current(ctx).colors(dark);
    }
    palette.colors(dark)
}

/// The one spacing scale for the app chrome: every gap, margin and padding is one of
/// these. Note text keeps Obsidian's em-based typography (`preview.rs`), not this scale.
/// `tests/spacing_scale.rs` fails on a raw spacing number outside this module.
pub mod space {
    // Shared with the separately compiled Drawboard theme.
    #[allow(dead_code)]
    pub const XXS: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const S: f32 = 8.0;
    pub const M: f32 = 12.0;
    pub const L: f32 = 16.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;
    /// Keeps content inside a 1 px border.
    pub const HAIRLINE: f32 = 1.0;
    /// Left and right inset of every pane, sidebar and bar.
    pub const INSET: f32 = M;
    /// Height of a navigation or list item in a sidebar.
    pub const ROW: f32 = 28.0;
    /// Height of a compact button, chip or icon control.
    pub const CONTROL_SM: f32 = 28.0;
    /// Height of every button, text field and toggle in a row of controls.
    pub const CONTROL: f32 = 32.0;
    /// Small inline icon size (e.g. margin indicators, chip close icons).
    pub const ICON_SM: f32 = 14.0;
    /// Standard toolbar and button icon size.
    pub const ICON: f32 = 16.0;
    /// A visible gutter beside every scrollable list, document and menu.
    pub const SCROLL_GAP: f32 = S;
    pub const SCROLL_WIDTH: f32 = 6.0;
    pub const SETTINGS_CONTROL_WIDTH: f32 = 180.0;
    pub const PLAYER_MIN_WIDTH: f32 = 220.0;
    pub const PLAYER_MAX_WIDTH: f32 = 400.0;

    pub fn margin(horizontal: f32, vertical: f32) -> eframe::egui::Margin {
        eframe::egui::Margin::symmetric(horizontal as i8, vertical as i8)
    }
}

pub mod radius {
    pub const ROW: u8 = 4;
    pub const CONTROL: u8 = 6;
    pub const CARD: u8 = 8;
    pub const DIALOG: u8 = 10;
}

/// Mix opaque surface colors without tying them to a widget's hover/focus state.
fn blend(surface: Color32, foreground: Color32, amount: f32) -> Color32 {
    let surface = surface.to_srgba_unmultiplied();
    let foreground = foreground.to_srgba_unmultiplied();
    let channel =
        |a: u8, b: u8| (f32::from(a) * (1.0 - amount) + f32::from(b) * amount).round() as u8;
    Color32::from_rgb(
        channel(surface[0], foreground[0]),
        channel(surface[1], foreground[1]),
        channel(surface[2], foreground[2]),
    )
}

/// Keep a theme color usable as an opaque surface fill: a translucent CSS
/// value composites over `base` instead of leaving a window or panel
/// see-through. Semantically translucent colors (selection, highlights, text)
/// never go through here.
fn opaque(base: Color32, color: Color32) -> Color32 {
    if color.a() == 255 {
        color
    } else {
        blend(base, color, f32::from(color.a()) / 255.0)
    }
}

/// Keep inherited text readable on imported highlights in either appearance.
/// Explicit document foreground colors are handled by the caller.
pub fn highlight_text(ui: &egui::Ui, foreground: Color32, highlight: [u8; 4]) -> Color32 {
    let [red, green, blue, alpha] = highlight;
    let background = blend(
        ui.visuals().panel_fill,
        Color32::from_rgb(red, green, blue),
        f32::from(alpha) / 255.0,
    );
    let luminance = |color: Color32| {
        let channel = |value: u8| {
            let value = f32::from(value) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        channel(color.r()) * 0.2126 + channel(color.g()) * 0.7152 + channel(color.b()) * 0.0722
    };
    let background = luminance(background);
    let text = luminance(foreground);
    if (background.max(text) + 0.05) / (background.min(text) + 0.05) >= 4.5 {
        foreground
    } else if background > 0.179 {
        Color32::from_rgb(30, 30, 30)
    } else {
        Color32::WHITE
    }
}

/// A horizontal bar of controls: shared height, inset and gap, everything centred on one line.
pub fn control_row<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::NONE
        .inner_margin(space::margin(space::S, space::XS))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), space::CONTROL),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().interact_size.y = space::CONTROL;
                    ui.spacing_mut().item_spacing.x = space::S;
                    add(ui)
                },
            )
            .inner
        })
        .inner
}

/// A single-line field at the shared control height and inset.
pub fn text_field(field: egui::TextEdit<'_>) -> egui::TextEdit<'_> {
    field
        .margin(space::margin(space::S, space::XS))
        .min_size(egui::vec2(0.0, space::CONTROL))
        .align(egui::Align2::LEFT_CENTER)
        .font(FontId::proportional(14.0))
}

pub fn sidebar_scroll() -> egui::ScrollArea {
    egui::ScrollArea::vertical().auto_shrink([false, false])
}

fn interface_fonts(style: &mut egui::Style) {
    for (kind, font) in [
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::proportional(14.0)),
        (TextStyle::Small, FontId::proportional(12.0)),
        (
            TextStyle::Heading,
            FontId::new(18.0, FontFamily::Name("semibold".into())),
        ),
        (TextStyle::Monospace, FontId::monospace(14.0)),
    ] {
        style.text_styles.insert(kind, font);
    }
}

pub fn interface_style(ui: &mut egui::Ui) {
    interface_fonts(ui.style_mut());
}

/// A shared compact slider; document typography must not resize its thumb.
pub fn slider(ui: &mut egui::Ui, slider: egui::Slider<'_>) -> egui::Response {
    ui.scope(|ui| {
        let dark = ui.visuals().dark_mode;
        let style = ui.style_mut();
        style.spacing.interact_size.y = space::L;
        style.spacing.button_padding = egui::vec2(space::XS, 0.0);
        style.spacing.slider_rail_height = 4.0;
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(13.0));
        for (visuals, fill, outline) in [
            (&mut style.visuals.widgets.inactive, 66, 170),
            (&mut style.visuals.widgets.hovered, 108, 190),
            (&mut style.visuals.widgets.active, 128, 200),
        ] {
            visuals.bg_fill = Color32::from_gray(if dark { fill } else { 230 - fill / 2 });
            visuals.fg_stroke = Stroke::new(
                1.0,
                Color32::from_gray(if dark { outline } else { 230 - outline }),
            );
            visuals.expansion = 0.0;
        }
        ui.add(
            slider
                .handle_shape(egui::style::HandleShape::Circle)
                .trailing_fill(true),
        )
    })
    .inner
}

/// Apply document typography inside its own UI, leaving window controls unchanged.
pub fn document_style(ui: &mut egui::Ui, size: u8) {
    let size = custom::font_size(ui.ctx(), f32::from(size));
    let scale = size / f32::from(DEFAULT_DOCUMENT_FONT_SIZE);
    let style = ui.style_mut();
    for (kind, base) in [
        (TextStyle::Body, 18.0),
        (TextStyle::Heading, 32.436),
        (TextStyle::Monospace, 16.0),
    ] {
        if let Some(font) = style.text_styles.get_mut(&kind) {
            font.family = match kind {
                TextStyle::Heading => fonts::text("bold"),
                TextStyle::Monospace => FontFamily::Monospace,
                _ => fonts::text("regular"),
            };
            font.size = if kind == TextStyle::Body {
                size
            } else {
                base * scale
            };
        }
    }
    crate::ui_probe::metric(ui.ctx(), "document-font-size", size);
    crate::ui_probe::metric(ui.ctx(), "document-line-height", document_line_height(ui));
}

pub fn document_layout(ui: &egui::Ui, pane: f32, readable: bool) -> custom::DocumentLayout {
    custom::document_layout(ui, pane, readable)
}

pub fn document_leading(ui: &egui::Ui) -> f32 {
    custom::leading(ui)
}

pub fn document_line_height(ui: &egui::Ui) -> f32 {
    TextStyle::Body.resolve(ui.style()).size * document_leading(ui)
}

pub fn document_size(ui: &egui::Ui, size: f32) -> f32 {
    size * (TextStyle::Body.resolve(ui.style()).size / f32::from(DEFAULT_DOCUMENT_FONT_SIZE))
}

pub fn prose_size(ui: &egui::Ui, heading: u8) -> f32 {
    document_size(
        ui,
        match heading {
            1 => 32.436,
            2 => 28.836,
            3 => 25.632,
            4.. => 22.788,
            _ => 18.0,
        },
    )
}

pub fn link_clicked(response: &egui::Response) -> bool {
    response.clicked() || response.clicked_by(egui::PointerButton::Middle)
}

pub fn hover_fill(ui: &egui::Ui) -> Color32 {
    ui.visuals().widgets.hovered.weak_bg_fill
}

/// Paint the current response without waiting for another layout pass.
pub fn control_feedback(ui: &egui::Ui, response: &egui::Response) {
    if response.enabled() && (response.hovered() || response.is_pointer_button_down_on()) {
        ui.painter()
            .rect_filled(response.rect, radius::ROW, hover_fill(ui));
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect,
            radius::ROW,
            Stroke::new(1.0, interactive(ui)),
            egui::StrokeKind::Inside,
        );
    }
}

/// Keep CSS-like fractional row spacing after egui's per-row pixel rounding.
pub fn set_line_height(galley: &mut std::sync::Arc<egui::Galley>, line_height: f32) {
    let shaped = std::sync::Arc::make_mut(galley);
    let mut height = 0.0;
    shaped.mesh_bounds = egui::Rect::NOTHING;
    for row in &mut shaped.rows {
        row.pos.y = height;
        std::sync::Arc::make_mut(&mut row.row).size.y = line_height;
        shaped.mesh_bounds |= row.visuals.mesh_bounds.translate(row.pos.to_vec2());
        height += line_height;
    }
    shaped.rect.max.y = height;
}

pub fn accent(ui: &egui::Ui) -> Color32 {
    ui.visuals().hyperlink_color
}

/// Resting-state grab and selection affordances (table grips, drag handles):
/// present enough to be discovered, quiet enough not to read as text.
pub fn subtle_control(ui: &egui::Ui) -> Color32 {
    let visuals = ui.visuals();
    blend(
        visuals.window_fill,
        visuals.text_color(),
        if visuals.dark_mode { 0.42 } else { 0.16 },
    )
}

pub fn table_border(ui: &egui::Ui) -> Stroke {
    if let Some(color) = role_color(ui, |roles| roles.table.border) {
        return Stroke::new(1.0, color);
    }
    if ui.visuals().dark_mode {
        ui.visuals().widgets.noninteractive.bg_stroke
    } else {
        Stroke::new(
            1.0,
            blend(ui.visuals().window_fill(), ui.visuals().text_color(), 0.08),
        )
    }
}

pub fn marker(ui: &egui::Ui) -> Color32 {
    // Obsidian marks list markers with its faint text role.
    if let Some(color) = role_color(ui, |roles| roles.interface.faint) {
        return color;
    }
    if ui.visuals().dark_mode {
        DARK_FAINT
    } else {
        ui.visuals().weak_text_color()
    }
}

pub fn interactive(ui: &egui::Ui) -> Color32 {
    if palette::current(ui.ctx()) != palette::Palette::Teal {
        return accent(ui);
    }
    if ui.visuals().dark_mode {
        Color32::from_rgb(23, 127, 131)
    } else {
        Color32::from_rgb(14, 117, 124)
    }
}

/// Optional roles declared by the active custom theme for one appearance.
/// `None` for every built-in palette, so callers keep the color they derive
/// today. The precedence everywhere is: an explicit document, HTML or link
/// style first, then this semantic role, then the derived default.
pub fn custom_roles(ctx: &egui::Context, dark: bool) -> Option<custom::ColorRoles> {
    (palette::current(ctx) == palette::Palette::Custom).then(|| custom::current(ctx).roles(dark))
}

/// The custom theme's `--code-*` syntax colors, for the syntax pass to fold
/// over its own palette. `None` outside the Custom palette.
pub fn custom_syntax(ctx: &egui::Context, dark: bool) -> Option<custom::SyntaxColors> {
    custom_roles(ctx, dark).map(|roles| roles.syntax)
}

/// A role color from the active custom theme, or `None` when no theme role
/// covers it (every built-in palette included).
fn role_color(
    ui: &egui::Ui,
    pick: impl FnOnce(&custom::ColorRoles) -> Option<Color32>,
) -> Option<Color32> {
    custom_roles(ui.ctx(), ui.visuals().dark_mode).and_then(|roles| pick(&roles))
}

/// A role color or the document's plain text when the theme leaves it unset.
fn role_text(ui: &egui::Ui, pick: impl FnOnce(&custom::ColorRoles) -> Option<Color32>) -> Color32 {
    role_color(ui, pick).unwrap_or_else(|| ui.visuals().text_color())
}

/// Bold inline text: the theme's `--bold`/`--bold-color` role, else plain text.
pub fn bold_text(ui: &egui::Ui) -> Color32 {
    role_text(ui, |roles| roles.document.bold)
}

/// Italic inline text: the theme's `--italic`/`--italic-color` role.
pub fn italic_text(ui: &egui::Ui) -> Color32 {
    role_text(ui, |roles| roles.document.italic)
}

/// The strikethrough line: the theme's `--strikethrough` role, else a line in
/// the exact text color it crosses out.
pub fn strikethrough(ui: &egui::Ui, fallback: Color32) -> Stroke {
    Stroke::new(
        1.0,
        role_color(ui, |roles| roles.document.strikethrough).unwrap_or(fallback),
    )
}

pub fn inline_code_text(ui: &egui::Ui) -> Color32 {
    role_text(ui, |roles| {
        roles
            .interface
            .inline_code_text
            .or(roles.interface.code_text)
    })
}

pub fn inline_code_background(ui: &egui::Ui) -> Color32 {
    role_color(ui, |roles| roles.interface.inline_code_background)
        .unwrap_or(ui.visuals().code_bg_color)
}

/// Blockquote body text: the theme's `--blockquote-text`/`--blockquote-color`
/// role, else plain text like Obsidian's default.
pub fn blockquote_text(ui: &egui::Ui) -> Color32 {
    role_text(ui, |roles| roles.blockquote.text)
}

/// The bar beside a blockquote: the theme's `--blockquote-border` role, else
/// the accent bar Obsidian draws by default.
pub fn blockquote_border(ui: &egui::Ui) -> Stroke {
    Stroke::new(
        1.0,
        role_color(ui, |roles| roles.blockquote.border).unwrap_or_else(|| interactive(ui)),
    )
}

/// A blockquote background when the theme declares one (`None` is the
/// Obsidian default: the quote sits on the page surface).
pub fn blockquote_background(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.blockquote.background)
}

pub fn table_text(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.table.text)
}

pub fn table_header_text(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.table.header_text)
}

pub fn table_header_background(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.table.header_background)
}

pub fn table_header_hover(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.table.header_hover)
}

/// Alternating row background (`--table-row-alt-*`); the owner composites or
/// falls back when the theme leaves it unset.
pub fn table_row_alt(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.table.row_alt)
}

pub fn table_row_hover(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.table.row_hover)
}

/// The default `==highlight==` background; `None` keeps the document's
/// built-in highlight.
pub fn highlight(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.document.highlight)
}

pub fn graph_text(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.graph.text)
}

pub fn graph_line(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.graph.line)
}

pub fn graph_node(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.graph.node)
}

pub fn graph_unresolved(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.graph.unresolved)
}

pub fn graph_tag(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.graph.tag)
}

pub fn graph_attachment(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.graph.attachment)
}

pub fn graph_focused(ui: &egui::Ui) -> Option<Color32> {
    role_color(ui, |roles| roles.graph.focused)
}

pub fn heading(ui: &egui::Ui, level: u8) -> Color32 {
    if let Some(color) = role_color(ui, |roles| {
        let document = roles.document;
        match level {
            1 => document.h1,
            2 => document.h2,
            3 => document.h3,
            4 => document.h4,
            5 => document.h5,
            _ => document.h6,
        }
    }) {
        return color;
    }
    if palette::current(ui.ctx()) != palette::Palette::Teal {
        return blend(
            ui.visuals().text_color(),
            accent(ui),
            match level {
                2 => 0.5,
                3 => 0.35,
                _ => 0.0,
            },
        );
    }
    match (ui.visuals().dark_mode, level) {
        (true, 1) => Color32::from_rgb(244, 240, 232),
        (true, 2) => Color32::from_rgb(217, 231, 228),
        (true, 3) => Color32::from_rgb(183, 207, 203),
        (false, 1) => Color32::from_rgb(37, 37, 36),
        (false, 2) => Color32::from_rgb(40, 87, 90),
        _ => ui.visuals().text_color(),
    }
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    apply_appearance(ctx, Appearance::from_dark(dark));
}

/// App-wide control styling, independent of the open vault.
pub fn button_outlines(ctx: &egui::Context) -> bool {
    let id = egui::Id::unique("button-outlines");
    if let Some(value) = ctx.data(|data| data.get_temp::<bool>(id)) {
        return value;
    }
    let value = button_outlines_path()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice::<bool>(&bytes).ok())
        .unwrap_or(true);
    ctx.data_mut(|data| data.insert_temp(id, value));
    value
}

fn button_outlines_path() -> Option<std::path::PathBuf> {
    palette::state_base().map(|base| rustidian::paths::app_directory(&base).join("button-outlines"))
}

pub fn set_button_outlines(ctx: &egui::Context, enabled: bool) -> std::io::Result<()> {
    use std::io::Write;
    let path = button_outlines_path()
        .ok_or_else(|| std::io::Error::other("No settings directory is available"))?;
    let parent = path.parent().expect("settings path has a parent");
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(if enabled { b"true" } else { b"false" })?;
    file.persist(&path)?;
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique("button-outlines"), enabled));
    ctx.request_repaint();
    Ok(())
}

#[derive(Debug)]
struct ButtonOutlineStyle {
    enabled: bool,
}

impl egui::theme::StyleProvider<egui::widget_style::ButtonStyle> for ButtonOutlineStyle {
    fn style(
        &mut self,
        args: &egui::widget_style::StyleArgs<'_>,
    ) -> egui::widget_style::ButtonStyle {
        let mut style: egui::widget_style::ButtonStyle = egui::theme::DefaultStyle.style(args);
        if !self.enabled && args.state != egui::widget_style::WidgetState::Active {
            // Preserve padding and hover fill, and keep keyboard focus visible.
            // Checkbox and text-field borders retain their normal styles.
            style.atom_layout.frame.stroke.color = Color32::TRANSPARENT;
        }
        style
    }
}

/// Apply the host's choice without writing settings from an independent plugin.
pub fn apply_button_outlines(ctx: &egui::Context, enabled: bool) {
    let applied = egui::Id::unique("applied-button-outlines");
    if ctx.data(|data| data.get_temp::<bool>(applied)) != Some(enabled) {
        ctx.replace_widget_theme::<egui::widget_style::ButtonStyle>(ButtonOutlineStyle { enabled });
        ctx.data_mut(|data| {
            data.insert_temp(applied, enabled);
            data.insert_temp(egui::Id::unique("button-outlines"), enabled);
        });
    }
}

pub fn apply_appearance(ctx: &egui::Context, appearance: Appearance) {
    apply_button_outlines(ctx, button_outlines(ctx));
    ctx.set_theme(appearance.preference());
    palette::select(ctx, palette::current(ctx));
    configure_input(ctx);
    for dark in [false, true] {
        apply_style(ctx, dark);
    }
}

/// Use the same wheel behavior in the host and independent native surfaces.
pub fn configure_input(ctx: &egui::Context) {
    ctx.options_mut(|options| {
        options.input_options.line_scroll_speed = 150.0;
        options.input_options.wheel_smoothing = false;
    });
}

fn apply_style(ctx: &egui::Context, dark: bool) {
    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.panel_fill = if dark {
        DARK_SIDE
    } else {
        Color32::from_rgb(233, 235, 231)
    };
    visuals.extreme_bg_color = if dark {
        DARK_SIDE
    } else {
        Color32::from_rgb(227, 230, 226)
    };
    visuals.window_fill = if dark {
        DARK_BG
    } else {
        Color32::from_rgb(247, 246, 242)
    };
    visuals.override_text_color = Some(if dark {
        DARK_TEXT
    } else {
        Color32::from_rgb(37, 37, 36)
    });
    visuals.code_bg_color = if dark {
        Color32::from_rgb(27, 32, 35)
    } else {
        Color32::from_rgb(240, 239, 234)
    };
    visuals.hyperlink_color = if dark {
        ACCENT
    } else {
        Color32::from_rgb(14, 117, 124)
    };
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(23, 127, 131, 82);
    visuals.selection.stroke = Stroke::new(1.0, visuals.hyperlink_color);
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_fill = if dark {
        Color32::from_rgb(27, 32, 35)
    } else {
        Color32::from_rgb(240, 239, 234)
    };
    visuals.widgets.hovered.weak_bg_fill = if dark {
        Color32::from_rgb(34, 41, 44)
    } else {
        Color32::from_rgb(220, 230, 225)
    };
    visuals.widgets.active.weak_bg_fill = Color32::from_rgba_unmultiplied(23, 127, 131, 40);
    visuals.widgets.hovered.bg_fill = visuals.widgets.hovered.weak_bg_fill;
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.active.bg_fill = visuals.widgets.active.weak_bg_fill;
    let palette = palette::current(ctx);
    let mut colors = palette_colors(ctx, palette, dark);
    let interface = custom_roles(ctx, dark).map(|roles| roles.interface);
    if interface.is_some() {
        // Window and panel fills stay opaque: a translucent CSS surface would
        // make the native window see-through, so it composites over the
        // palette-derived surface it replaces.
        colors.background = opaque(palette.background(dark), colors.background);
        colors.sidebar = opaque(palette.side(dark), colors.sidebar);
    }
    if palette != palette::Palette::Teal {
        let accent = colors.accent;
        visuals.panel_fill = colors.sidebar;
        visuals.extreme_bg_color = visuals.panel_fill;
        visuals.window_fill = colors.background;
        visuals.code_bg_color = visuals.panel_fill;
        visuals.hyperlink_color = accent;
        visuals.selection.bg_fill = accent.gamma_multiply(0.20);
        visuals.selection.stroke = Stroke::new(1.0, accent);
    }
    if palette == palette::Palette::Custom {
        visuals.override_text_color = Some(colors.text);
    } else if let Some(foreground) = palette.foreground(dark) {
        visuals.override_text_color = Some(foreground);
    }
    let background = visuals.window_fill;
    let foreground = visuals.text_color();
    // Chrome uses the same opaque surfaces in every palette. Accent-tinted
    // translucent fills made tabs and menus change temperature on hover.
    // Match the restrained shadcn/Material interaction pattern: a quiet neutral
    // wash on hover, a slightly deeper wash while pressed, never a tint of the whole surface.
    let (mut hover, mut pressed) = if palette == palette::Palette::LoveSpace {
        // Love Spot/shadcn interaction colors: a light neutral accent in light
        // mode and a lifted neutral accent in dark mode. They are interaction
        // states only; Love Space's own surface color stays visible underneath.
        (
            if dark {
                Color32::from_rgb(38, 38, 38)
            } else {
                Color32::from_rgb(245, 245, 245)
            },
            if dark {
                Color32::from_rgb(51, 51, 51)
            } else {
                Color32::from_rgb(229, 229, 229)
            },
        )
    } else {
        (
            blend(
                visuals.panel_fill,
                foreground,
                if dark { 0.09 } else { 0.055 },
            ),
            blend(
                visuals.panel_fill,
                foreground,
                if dark { 0.15 } else { 0.10 },
            ),
        )
    };
    let mut border = Stroke::new(1.0, blend(visuals.panel_fill, foreground, 0.52));
    if let Some(interface) = interface {
        // Roles the theme declared replace the derived interaction colors one
        // for one; anything left unset keeps the derived color above.
        if let Some(color) = interface.hover {
            hover = color;
        }
        if let Some(color) = interface.pressed {
            pressed = color;
        }
        if let Some(color) = interface.border {
            border = Stroke::new(1.0, color);
        }
        if let Some(color) = interface.error {
            visuals.error_fg_color = color;
        }
        if let Some(color) = interface.selection {
            visuals.selection.bg_fill = color;
        }
        if let Some(color) = interface.caret {
            visuals.text_cursor.stroke.color = color;
        }
        if let Some(color) = interface.code_background {
            visuals.code_bg_color = opaque(visuals.panel_fill, color);
        }
    }
    visuals.widgets.inactive.bg_fill = visuals.panel_fill;
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = border;
    visuals.widgets.hovered.bg_fill = hover;
    visuals.widgets.hovered.weak_bg_fill = hover;
    visuals.widgets.hovered.bg_stroke = border;
    visuals.widgets.active.bg_fill = pressed;
    visuals.widgets.active.weak_bg_fill = pressed;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, visuals.hyperlink_color);
    visuals.widgets.open.bg_fill = hover;
    visuals.widgets.open.weak_bg_fill = hover;
    visuals.widgets.open.bg_stroke = border;
    visuals.window_stroke = border;
    visuals.weak_text_color = Some(if palette == palette::Palette::Custom {
        colors.muted
    } else {
        palette
            .muted(dark)
            .unwrap_or_else(|| blend(background, foreground, 0.80))
    });
    visuals.faint_bg_color = blend(background, Color32::WHITE, if dark { 0.025 } else { 0.42 });
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(
        1.0,
        interface
            .and_then(|interface| interface.border)
            .unwrap_or_else(|| blend(background, foreground, 0.15)),
    );
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(radius::CONTROL);
        widget.expansion = 0.0;
        widget.fg_stroke = Stroke::new(1.0, foreground);
    }
    // The same track and thumb serve every ScrollArea. Keep text/focus colors
    // independent; light handles darken on hover, dark handles brighten.
    let handle_color = interface
        .and_then(|interface| interface.scroll_handle)
        .unwrap_or_else(|| blend(background, foreground, if dark { 0.8 } else { 0.55 }));
    let track_color = interface
        .and_then(|interface| interface.scroll_track)
        .unwrap_or_else(|| blend(background, foreground, 0.1));
    ctx.style_mut_of(egui::Theme::from_dark_mode(dark), |style| {
        style.visuals = visuals;
        style.animation_time = 0.12;
        style.scroll_animation = egui::style::ScrollAnimation::none();
        interface_fonts(style);
        style.spacing.item_spacing = egui::vec2(space::S, space::S);
        style.spacing.button_padding = egui::vec2(space::M, space::S);
        style.spacing.window_margin = space::margin(space::XL, space::XL);
        style.spacing.scroll = egui::style::ScrollStyle {
            bar_width: space::SCROLL_WIDTH,
            floating_width: space::SCROLL_WIDTH,
            floating_allocated_width: space::SCROLL_WIDTH + space::SCROLL_GAP,
            bar_inner_margin: space::SCROLL_GAP,
            handle_min_length: 36.0,
            handle_color: Some(handle_color),
            track_color: Some(track_color),
            dormant_background_opacity: 0.08,
            active_background_opacity: 0.12,
            interact_background_opacity: 0.20,
            dormant_handle_opacity: if dark { 0.50 } else { 0.31 },
            active_handle_opacity: if dark { 0.52 } else { 0.35 },
            interact_handle_opacity: if dark { 0.62 } else { 0.48 },
            ..egui::style::ScrollStyle::thin()
        };
        style.visuals.window_corner_radius = egui::CornerRadius::same(radius::DIALOG);
        // Fractional horizontal glyph positions defeat the stem alignment that
        // hinting just made. Prefer integer-sharp text on ordinary Linux DPIs;
        // the logical advances and caret positions remain unchanged.
        style.text_options.subpixel_binning = false;
    });
}

pub fn install_fonts(ctx: &egui::Context) {
    set_fonts(ctx, &fonts::Fonts::default());
}

fn font_theme_key(ctx: &egui::Context) -> Option<(u64, bool)> {
    (palette::current(ctx) == palette::Palette::Custom)
        .then(|| (custom::revision(ctx), ctx.theme() == egui::Theme::Dark))
}

type AppliedFonts = (Option<(u64, bool)>, fonts::Fonts, [bool; 3]);

fn applied_fonts_id() -> egui::Id {
    egui::Id::unique("applied-font-families")
}

/// Reload the atlas only when a switch actually changes a family.
pub fn refresh_theme_fonts(ctx: &egui::Context, chosen: &fonts::Fonts, missing: &mut Vec<String>) {
    let key = font_theme_key(ctx);
    let mut cached = ctx.data(|d| d.get_temp::<AppliedFonts>(applied_fonts_id()));
    if cached
        .as_ref()
        .is_none_or(|(previous, _, _)| *previous != key)
    {
        let (effective, flags) = fonts::with_theme(chosen, &custom::font_families(ctx));
        if cached.as_ref().is_none_or(|(_, old, _)| old != &effective) {
            *missing = install_families(ctx, &effective);
        }
        let entry = (key, effective, flags);
        ctx.data_mut(|d| d.insert_temp(applied_fonts_id(), entry.clone()));
        cached = Some(entry);
    }
    if let Some((_, effective, flags)) = cached {
        for ((key, name), active) in [
            ("custom-font-text", effective.text),
            ("custom-font-interface", effective.interface),
            ("custom-font-monospace", effective.monospace),
        ]
        .into_iter()
        .zip(flags)
        {
            crate::ui_probe::metric(
                ctx,
                key,
                if active && !missing.contains(&name) {
                    1.
                } else {
                    0.
                },
            );
        }
    }
}

/// Install Rustidian's fonts with the chosen families in front; returns the
/// chosen names that could not be loaded.
pub fn set_fonts(ctx: &egui::Context, chosen: &fonts::Fonts) -> Vec<String> {
    let (effective, flags) = fonts::with_theme(chosen, &custom::font_families(ctx));
    let key = font_theme_key(ctx);
    let missing = install_families(ctx, &effective);
    ctx.data_mut(|d| d.insert_temp(applied_fonts_id(), (key, effective, flags)));
    missing
}

fn install_families(ctx: &egui::Context, chosen: &fonts::Fonts) -> Vec<String> {
    let mut fonts = egui::FontDefinitions::empty();
    for (name, bytes) in [
        ("ubuntu-light", crate::font_assets::ubuntu_light()),
        ("hack", crate::font_assets::hack_regular()),
    ] {
        fonts
            .font_data
            .insert(name.into(), egui::FontData::from_blob(bytes, 0).into());
    }
    fonts.font_data.insert(
        "egui-icons".into(),
        egui::FontData::from_blob(crate::font_assets::egui_icons(), 0)
            .tweak(egui::FontTweak {
                scale: 0.90,
                ..Default::default()
            })
            .into(),
    );
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .extend(["ubuntu-light".into(), "egui-icons".into()]);
    fonts
        .families
        .get_mut(&FontFamily::Monospace)
        .unwrap()
        .extend(["hack".into(), "ubuntu-light".into(), "egui-icons".into()]);
    for (name, bytes) in [
        ("inter", crate::font_assets::inter_regular()),
        ("semibold", crate::font_assets::inter_semibold()),
        ("bold", crate::font_assets::inter_bold()),
        ("italic", crate::font_assets::inter_italic()),
        ("mono", crate::font_assets::dejavu_mono()),
        ("arabic", crate::font_assets::arabic_regular()),
        ("arabic-bold", crate::font_assets::arabic_bold()),
    ] {
        fonts
            .font_data
            .insert(name.into(), egui::FontData::from_blob(bytes, 0).into());
        fonts
            .families
            .insert(FontFamily::Name(name.into()), vec![name.into()]);
    }
    for face in rustidian::excalidraw::fonts::FACES {
        fonts.font_data.insert(
            face.name.into(),
            egui::FontData::from_static(face.bytes).into(),
        );
        fonts.families.insert(
            FontFamily::Name(face.name.into()),
            vec![face.name.into(), "arabic".into()],
        );
    }
    for (name, fallback) in [
        ("inter", "arabic"),
        ("italic", "arabic"),
        ("semibold", "arabic-bold"),
        ("bold", "arabic-bold"),
    ] {
        fonts
            .families
            .get_mut(&FontFamily::Name(name.into()))
            .unwrap()
            .push(fallback.into());
    }
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .insert(0, "inter".into());
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .insert(1, "arabic".into());
    fonts
        .families
        .get_mut(&FontFamily::Monospace)
        .unwrap()
        .insert(0, "mono".into());
    fonts.font_data.insert(
        "emoji".into(),
        egui::FontData::from_static(include_bytes!(concat!(
            env!("OUT_DIR"),
            "/NotoColorEmoji.ttf"
        )))
        .into(),
    );
    let missing = fonts::apply(&mut fonts, chosen);
    #[cfg(target_os = "macos")]
    if let Some(family) = macos_font::apply_interface_font(
        &mut fonts,
        macos_font::system_ui_fonts(),
        &chosen.interface,
    ) {
        rustidian::phase_log::mark(&format!("interface_font {family}"));
    }
    fonts::set_text_has_true_italic(ctx, fonts::text_uses_true_italic(chosen));
    for family in fonts.families.values_mut() {
        family.push("emoji".into());
    }
    for data in fonts.font_data.values_mut() {
        let data = std::sync::Arc::make_mut(data);
        // egui positions text with the shaper's linear advances either way, so
        // horizontal grid-fitting only sharpens the glyph inside that layout.
        data.tweak.hinting_target =
            epaint::text::HintingTarget::Smooth(epaint::text::SmoothHinting {
                light: false,
                symmetric_rendering: false,
                preserve_linear_metrics: false,
            });
    }
    ctx.set_fonts(fonts);
    emoji_glyphs::install(ctx);
    missing
}

#[cfg(test)]
#[path = "emoji_tests.rs"]
mod emoji_tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Files,
    Search,
    Graph,
    Bookmark,
    DailyNote,
    Home,
    Templates,
    Recovery,
    NewNote,
    NewFolder,
    Sort,
    CollapseAll,
    ExpandAll,
    Disclosure,
    NewTab,
    Pin,
    SidebarLeft,
    SidebarRight,
    Back,
    Forward,
    OpenLink,
    Reading,
    Edit,
    Split,
    Save,
    Commands,
    Settings,
    Appearance,
    Outline,
    Agent,
    More,
    Close,
    Minimize,
    Maximize,
    Restore,
    Fullscreen,
    FullscreenExit,
    Trash,
    Copy,
    PropertyText,
    PropertyList,
    PropertyNumber,
    PropertyCheckbox,
    PropertyAliases,
    PropertyTags,
    PropertyDate,
    PropertyDateTime,
    CalloutNote,
    CalloutAbstract,
    CalloutInfo,
    CalloutTodo,
    CalloutTip,
    CalloutSuccess,
    CalloutQuestion,
    CalloutWarning,
    CalloutFailure,
    CalloutDanger,
    CalloutBug,
    CalloutExample,
    CalloutQuote,
}

impl Icon {
    pub const ALL: [Self; 60] = [
        Self::Files,
        Self::Search,
        Self::Graph,
        Self::Bookmark,
        Self::DailyNote,
        Self::Home,
        Self::Templates,
        Self::Recovery,
        Self::NewNote,
        Self::NewFolder,
        Self::Sort,
        Self::CollapseAll,
        Self::ExpandAll,
        Self::Disclosure,
        Self::NewTab,
        Self::Pin,
        Self::SidebarLeft,
        Self::SidebarRight,
        Self::Back,
        Self::Forward,
        Self::OpenLink,
        Self::Reading,
        Self::Edit,
        Self::Split,
        Self::Save,
        Self::Commands,
        Self::Settings,
        Self::Appearance,
        Self::Outline,
        Self::Agent,
        Self::More,
        Self::Close,
        Self::Minimize,
        Self::Maximize,
        Self::Restore,
        Self::Fullscreen,
        Self::FullscreenExit,
        Self::Trash,
        Self::Copy,
        Self::PropertyText,
        Self::PropertyList,
        Self::PropertyNumber,
        Self::PropertyCheckbox,
        Self::PropertyAliases,
        Self::PropertyTags,
        Self::PropertyDate,
        Self::PropertyDateTime,
        Self::CalloutNote,
        Self::CalloutAbstract,
        Self::CalloutInfo,
        Self::CalloutTodo,
        Self::CalloutTip,
        Self::CalloutSuccess,
        Self::CalloutQuestion,
        Self::CalloutWarning,
        Self::CalloutFailure,
        Self::CalloutDanger,
        Self::CalloutBug,
        Self::CalloutExample,
        Self::CalloutQuote,
    ];

    pub fn asset(self) -> (&'static str, &'static [u8]) {
        match self {
            Self::Graph => (
                "bytes://icons/graph.svg",
                include_bytes!("../assets/icons/graph.svg"),
            ),
            Self::Trash => (
                "bytes://icons/trash.svg",
                include_bytes!("../assets/icons/trash.svg"),
            ),
            Self::Minimize => (
                "bytes://icons/minimize.svg",
                include_bytes!("../assets/icons/minimize.svg"),
            ),
            Self::Maximize => (
                "bytes://icons/maximize.svg",
                include_bytes!("../assets/icons/maximize.svg"),
            ),
            Self::Restore => (
                "bytes://icons/restore.svg",
                include_bytes!("../assets/icons/restore.svg"),
            ),
            Self::Fullscreen => (
                "bytes://icons/fullscreen.svg",
                include_bytes!("../assets/icons/fullscreen.svg"),
            ),
            Self::FullscreenExit => (
                "bytes://icons/fullscreen-exit.svg",
                include_bytes!("../assets/icons/fullscreen-exit.svg"),
            ),
            Self::Bookmark => (
                "bytes://icons/bookmark.svg",
                include_bytes!("../assets/icons/bookmark.svg"),
            ),
            Self::Pin => (
                "bytes://icons/pin.svg",
                include_bytes!("../assets/icons/pin.svg"),
            ),
            Self::DailyNote => (
                "bytes://icons/daily-note.svg",
                include_bytes!("../assets/icons/daily-note.svg"),
            ),
            Self::Home => (
                "bytes://icons/home.svg",
                include_bytes!("../assets/icons/home.svg"),
            ),
            Self::Templates => (
                "bytes://icons/templates.svg",
                include_bytes!("../assets/icons/templates.svg"),
            ),
            Self::Recovery => (
                "bytes://icons/recovery.svg",
                include_bytes!("../assets/icons/recovery.svg"),
            ),
            Self::Close => (
                "bytes://icons/close.svg",
                include_bytes!("../assets/icons/close.svg"),
            ),
            Self::Copy => (
                "bytes://icons/copy.svg",
                include_bytes!("../assets/icons/copy.svg"),
            ),
            Self::Files => (
                "bytes://icons/files.svg",
                include_bytes!("../assets/icons/files.svg"),
            ),
            Self::Search => (
                "bytes://icons/search.svg",
                include_bytes!("../assets/icons/search.svg"),
            ),
            Self::NewFolder => (
                "bytes://icons/new-folder.svg",
                include_bytes!("../assets/icons/new-folder.svg"),
            ),
            Self::Sort => (
                "bytes://icons/sort.svg",
                include_bytes!("../assets/icons/sort.svg"),
            ),
            Self::CollapseAll => (
                "bytes://icons/collapse-all.svg",
                include_bytes!("../assets/icons/collapse-all.svg"),
            ),
            Self::ExpandAll => (
                "bytes://icons/expand-all.svg",
                include_bytes!("../assets/icons/expand-all.svg"),
            ),
            Self::Disclosure => (
                "bytes://icons/disclosure.svg",
                include_bytes!("../assets/icons/disclosure.svg"),
            ),
            Self::NewNote => (
                "bytes://icons/new-note.svg",
                include_bytes!("../assets/icons/new-note.svg"),
            ),
            Self::NewTab => (
                "bytes://icons/new-tab.svg",
                include_bytes!("../assets/icons/new-tab.svg"),
            ),
            Self::SidebarLeft => (
                "bytes://icons/sidebar-left.svg",
                include_bytes!("../assets/icons/sidebar-left.svg"),
            ),
            Self::SidebarRight => (
                "bytes://icons/sidebar-right.svg",
                include_bytes!("../assets/icons/sidebar-right.svg"),
            ),
            Self::Back => (
                "bytes://icons/back.svg",
                include_bytes!("../assets/icons/back.svg"),
            ),
            Self::Forward => (
                "bytes://icons/forward.svg",
                include_bytes!("../assets/icons/forward.svg"),
            ),
            Self::OpenLink => (
                "bytes://icons/open-link.svg",
                include_bytes!("../assets/icons/open-link.svg"),
            ),
            Self::Reading => (
                "bytes://icons/reading.svg",
                include_bytes!("../assets/icons/reading.svg"),
            ),
            Self::Edit => (
                "bytes://icons/edit.svg",
                include_bytes!("../assets/icons/edit.svg"),
            ),
            Self::Split => (
                "bytes://icons/split.svg",
                include_bytes!("../assets/icons/split.svg"),
            ),
            Self::Save => (
                "bytes://icons/save.svg",
                include_bytes!("../assets/icons/save.svg"),
            ),
            Self::Commands => (
                "bytes://icons/commands.svg",
                include_bytes!("../assets/icons/commands.svg"),
            ),
            Self::Settings => (
                "bytes://icons/settings.svg",
                include_bytes!("../assets/icons/settings.svg"),
            ),
            Self::Appearance => (
                "bytes://icons/appearance.svg",
                include_bytes!("../assets/icons/appearance.svg"),
            ),
            Self::More => (
                "bytes://icons/more.svg",
                include_bytes!("../assets/icons/more.svg"),
            ),
            Self::Outline => (
                "bytes://icons/outline.svg",
                include_bytes!("../assets/icons/outline.svg"),
            ),
            Self::PropertyText => (
                "bytes://icons/property-text.svg",
                include_bytes!("../assets/icons/property-text.svg"),
            ),
            Self::PropertyList => (
                "bytes://icons/property-list.svg",
                include_bytes!("../assets/icons/property-list.svg"),
            ),
            Self::PropertyNumber => (
                "bytes://icons/property-number.svg",
                include_bytes!("../assets/icons/property-number.svg"),
            ),
            Self::PropertyCheckbox => (
                "bytes://icons/property-checkbox.svg",
                include_bytes!("../assets/icons/property-checkbox.svg"),
            ),
            Self::PropertyAliases => (
                "bytes://icons/property-aliases.svg",
                include_bytes!("../assets/icons/property-aliases.svg"),
            ),
            Self::PropertyTags => (
                "bytes://icons/property-tags.svg",
                include_bytes!("../assets/icons/property-tags.svg"),
            ),
            Self::PropertyDate => (
                "bytes://icons/property-date.svg",
                include_bytes!("../assets/icons/property-date.svg"),
            ),
            Self::PropertyDateTime => (
                "bytes://icons/property-date-time.svg",
                include_bytes!("../assets/icons/property-date-time.svg"),
            ),
            Self::CalloutNote => (
                "bytes://icons/callout-note.svg",
                include_bytes!("../assets/icons/callout-note.svg"),
            ),
            Self::CalloutAbstract => (
                "bytes://icons/callout-abstract.svg",
                include_bytes!("../assets/icons/callout-abstract.svg"),
            ),
            Self::CalloutInfo => (
                "bytes://icons/callout-info.svg",
                include_bytes!("../assets/icons/callout-info.svg"),
            ),
            Self::CalloutTodo => (
                "bytes://icons/callout-todo.svg",
                include_bytes!("../assets/icons/callout-todo.svg"),
            ),
            Self::CalloutTip => (
                "bytes://icons/callout-tip.svg",
                include_bytes!("../assets/icons/callout-tip.svg"),
            ),
            Self::CalloutSuccess => (
                "bytes://icons/callout-success.svg",
                include_bytes!("../assets/icons/callout-success.svg"),
            ),
            Self::CalloutQuestion => (
                "bytes://icons/callout-question.svg",
                include_bytes!("../assets/icons/callout-question.svg"),
            ),
            Self::CalloutWarning => (
                "bytes://icons/callout-warning.svg",
                include_bytes!("../assets/icons/callout-warning.svg"),
            ),
            Self::CalloutFailure => (
                "bytes://icons/callout-failure.svg",
                include_bytes!("../assets/icons/callout-failure.svg"),
            ),
            Self::CalloutDanger => (
                "bytes://icons/callout-danger.svg",
                include_bytes!("../assets/icons/callout-danger.svg"),
            ),
            Self::CalloutBug => (
                "bytes://icons/callout-bug.svg",
                include_bytes!("../assets/icons/callout-bug.svg"),
            ),
            Self::CalloutExample => (
                "bytes://icons/callout-example.svg",
                include_bytes!("../assets/icons/callout-example.svg"),
            ),
            Self::CalloutQuote => (
                "bytes://icons/callout-quote.svg",
                include_bytes!("../assets/icons/callout-quote.svg"),
            ),
            Self::Agent => (
                "bytes://icons/agent.svg",
                include_bytes!("../assets/icons/agent.svg"),
            ),
        }
    }
}

/// Serves inline `data:` images decoded by `rustidian::assets::data_image_uri`.
struct DataImageLoader;

impl egui::load::BytesLoader for DataImageLoader {
    fn id(&self) -> &str {
        egui::generate_loader_id!(DataImageLoader)
    }

    fn load(&self, _: &egui::Context, uri: &str) -> egui::load::BytesLoadResult {
        if !uri.starts_with(rustidian::assets::DATA_IMAGE_SCHEME) {
            return Err(egui::load::LoadError::NotSupported);
        }
        let (bytes, mime) = rustidian::assets::data_image(uri)
            .ok_or_else(|| egui::load::LoadError::Loading("Unknown inline image".into()))?;
        Ok(egui::load::BytesPoll::Ready {
            size: None,
            bytes: egui::load::Bytes::Shared(bytes),
            mime: Some(mime.into()),
        })
    }

    fn forget(&self, _: &str) {}

    fn forget_all(&self) {}

    fn byte_size(&self) -> usize {
        0
    }
}

pub fn install_icons(ctx: &egui::Context) {
    egui_extras::install_image_loaders(ctx);
    // Added last, so it is asked first; it passes on anything that is not SVG.
    ctx.add_image_loader(std::sync::Arc::new(
        crate::svg_loader::WebSvgLoader::default(),
    ));
    if !ctx.is_loader_installed(egui::generate_loader_id!(DataImageLoader)) {
        ctx.add_bytes_loader(std::sync::Arc::new(DataImageLoader));
    }
    for icon in Icon::ALL {
        let (uri, bytes) = icon.asset();
        ctx.include_bytes(uri, egui::load::Bytes::Static(bytes));
    }
}

pub fn icon_image(icon: Icon, color: Color32) -> egui::Image<'static> {
    let (uri, _) = icon.asset();
    egui::Image::new(uri)
        .fit_to_exact_size(egui::vec2(18.0, 18.0))
        .tint(color)
}

pub fn disclosure(ui: &mut egui::Ui, openness: f32, response: &egui::Response) {
    icon_image(
        Icon::Disclosure,
        ui.visuals().weak_text_color().gamma_multiply(0.8),
    )
    .rotate(
        openness * std::f32::consts::FRAC_PI_2,
        egui::Vec2::splat(0.5),
    )
    .paint_at(
        ui,
        egui::Rect::from_center_size(response.rect.center(), egui::vec2(12.0, 12.0)),
    );
}

pub fn bullet_indent(depth: usize) -> f32 {
    13.5 + 40.5 * depth.saturating_sub(1) as f32
}

pub fn task_indent(depth: usize) -> f32 {
    13.5 + 40.5 * depth.saturating_sub(1) as f32
}

pub fn checkbox(ui: &mut egui::Ui, checked: &mut bool) -> egui::Response {
    let scale = document_size(ui, 1.0);
    let (rect, mut response) =
        ui.allocate_exact_size(egui::vec2(18.0, 18.0) * scale, egui::Sense::click());
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::CheckBox, ui.is_enabled(), *checked, "")
    });
    if ui.is_rect_visible(rect) {
        let color = if *checked {
            interactive(ui)
        } else if response.hovered() {
            ui.visuals().weak_text_color()
        } else {
            marker(ui)
        };
        ui.painter().rect(
            rect,
            5.0 * scale,
            if *checked {
                color
            } else {
                Color32::TRANSPARENT
            },
            Stroke::new(1.0, color),
            egui::StrokeKind::Inside,
        );
        if *checked {
            ui.painter().add(egui::Shape::line(
                vec![
                    rect.min + egui::vec2(4.0, 9.0) * scale,
                    rect.min + egui::vec2(7.5, 12.5) * scale,
                    rect.min + egui::vec2(14.0, 5.0) * scale,
                ],
                Stroke::new(1.8, ui.visuals().window_fill),
            ));
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.expand(2.0),
                6.0,
                ui.visuals().selection.stroke,
                egui::StrokeKind::Outside,
            );
        }
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn dialog_style(ui: &mut egui::Ui) {
    interface_style(ui);
    ui.spacing_mut().item_spacing = egui::vec2(space::S, space::M);
    ui.spacing_mut().button_padding = egui::vec2(space::L, space::XS);
    ui.spacing_mut().interact_size.y = space::CONTROL;
}

/// Navigation selection is a surface state; text selection retains the palette
/// accent. Scope this to the tab strip so editors keep their selection color.
#[allow(dead_code)] // Shared theme used by the independently built Agent package.
pub fn tab_style(ui: &mut egui::Ui) {
    let text = ui.visuals().text_color();
    let selected = ui.visuals().widgets.active.bg_fill;
    ui.visuals_mut().selection.bg_fill = selected;
    ui.visuals_mut().selection.stroke = Stroke::new(1.0, text);
    ui.spacing_mut().button_padding = egui::vec2(space::S, space::XS);
}

pub fn dialog_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::popup(&ctx.global_style())
        .inner_margin(space::margin(space::XL, space::XL))
        .corner_radius(radius::DIALOG)
}

/// A small floating card, like Obsidian's notices.
pub fn notice_frame(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::popup(&ctx.global_style())
        .inner_margin(space::margin(space::M, space::M))
        .corner_radius(radius::CARD)
}

pub fn dialog_header(ui: &mut egui::Ui, title: &str, close_label: &str) -> egui::Response {
    ui.horizontal(|ui| {
        ui.heading(title);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let response = icon_button(ui, Icon::Close, close_label);
            crate::ui_probe::record(ui.ctx(), "dialog-close", response.rect);
            response
        })
        .inner
    })
    .inner
}

/// shadcn/ui button variants: one height, one radius, one padding.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The one main action of a dialog or row (filled accent).
    Primary,
    /// A secondary action (bordered).
    Outline,
    /// A quiet action such as Back (no frame until hovered).
    Ghost,
    /// An action that deletes or discards.
    Destructive,
}

pub fn button(ui: &mut egui::Ui, label: &str, kind: Kind) -> egui::Response {
    let (fill, text, stroke) = match kind {
        Kind::Primary => (
            accent(ui),
            if ui.visuals().dark_mode {
                DARK_SIDE
            } else {
                Color32::WHITE
            },
            Stroke::NONE,
        ),
        Kind::Destructive => (Color32::from_rgb(180, 45, 55), Color32::WHITE, Stroke::NONE),
        Kind::Outline => (
            ui.visuals().window_fill,
            ui.visuals().text_color(),
            if button_outlines(ui.ctx()) {
                ui.visuals().widgets.noninteractive.bg_stroke
            } else {
                Stroke {
                    color: Color32::TRANSPARENT,
                    ..ui.visuals().widgets.noninteractive.bg_stroke
                }
            },
        ),
        Kind::Ghost => (
            Color32::TRANSPARENT,
            ui.visuals().text_color(),
            Stroke::NONE,
        ),
    };
    let response = ui.add(
        egui::Button::new(egui::RichText::new(label).size(14.0).color(text))
            .fill(fill)
            .stroke(stroke)
            .frame_when_inactive(kind != Kind::Ghost)
            .corner_radius(radius::CONTROL)
            .min_size(egui::vec2(space::XXL * 2.0, space::CONTROL)),
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            radius::CONTROL + 2,
            Stroke::new(1.5, accent(ui)),
            egui::StrokeKind::Middle,
        );
        crate::ui_probe::record(ui.ctx(), format!("button-focused:{label}"), response.rect);
    }
    response
}

pub fn dialog_actions(
    ui: &mut egui::Ui,
    label: &str,
    destructive: bool,
) -> (egui::Response, egui::Response) {
    ui.add_space(space::S);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let kind = if destructive {
                Kind::Destructive
            } else {
                Kind::Primary
            };
            let submit = button(ui, label, kind);
            let cancel = button(ui, "Cancel", Kind::Outline);
            crate::ui_probe::record(ui.ctx(), "dialog-submit", submit.rect);
            crate::ui_probe::record(ui.ctx(), "dialog-cancel", cancel.rect);
            (submit, cancel)
        })
        .inner
    })
    .inner
}

/// Result lists share a compact rhythm without changing their surrounding dialog.
pub fn list_style(ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.spacing_mut().button_padding = egui::vec2(space::S, space::XS);
}

pub fn menu_style(ui: &mut egui::Ui) {
    list_style(ui);
    for style in [egui::TextStyle::Body, egui::TextStyle::Button] {
        ui.style_mut()
            .text_styles
            .insert(style, egui::FontId::proportional(13.0));
    }
}

pub fn delete_menu_item(ui: &mut egui::Ui, label: &str) -> (egui::Response, bool) {
    let response = menu_item(ui, Icon::Trash, &format!("D  {label}"));
    let shortcut = ui.input_mut(|input| {
        input.modifiers.matches_exact(egui::Modifiers::NONE)
            && input.consume_key(egui::Modifiers::NONE, egui::Key::D)
    });
    if shortcut {
        ui.input_mut(|input| {
            input.events.retain(
                |event| !matches!(event, egui::Event::Text(text) if text.eq_ignore_ascii_case("d")),
            )
        });
    }
    let activated = response.clicked() || shortcut;
    (response, activated)
}

pub fn menu_item(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    let color = if matches!(icon, Icon::Trash) {
        ui.visuals().error_fg_color
    } else {
        ui.visuals().text_color()
    };
    let image = icon_image(icon, color).fit_to_exact_size(egui::vec2(16.0, 16.0));
    let response = ui.add(
        egui::Button::image_and_text(image, egui::RichText::new(label).size(13.0).color(color))
            .min_size(egui::vec2(210.0, space::ROW))
            .frame_when_inactive(false)
            .corner_radius(radius::ROW),
    );
    crate::ui_probe::record(ui.ctx(), format!("menu:{label}"), response.rect);
    response
}

/// Quiet text actions share toolbar hover and keyboard focus feedback.
pub fn compact_text_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    let font = FontId::proportional(13.0);
    let text = ui
        .painter()
        .layout_no_wrap(label.into(), font, ui.visuals().text_color());
    let size = egui::vec2(text.size().x + space::S * 2.0, space::ROW);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    control_feedback(ui, &response);
    ui.painter().galley(
        egui::pos2(
            rect.center().x - text.size().x / 2.0,
            rect.center().y - text.size().y / 2.0,
        ),
        text,
        ui.visuals().text_color(),
    );
    response
}

/// Compact actions in chips and chat tabs reuse approved artwork and feedback.
pub fn compact_icon_button(ui: &mut egui::Ui, icon: Icon, tooltip: &str) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(space::CONTROL_SM), egui::Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), tooltip));
    control_feedback(ui, &response);
    icon_image(icon, ui.visuals().weak_text_color()).paint_at(
        ui,
        egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(space::ICON_SM)),
    );
    response.on_hover_text(tooltip)
}

/// The same actions and labels in reading and editing link popovers.
pub fn link_actions(ui: &mut egui::Ui) -> (egui::Response, egui::Response) {
    (
        icon_button(ui, Icon::OpenLink, "Open link"),
        icon_button(ui, Icon::Trash, "Remove link, keep text"),
    )
}

pub fn icon_button(ui: &mut egui::Ui, icon: Icon, tooltip: &str) -> egui::Response {
    icon_toggle(ui, icon, tooltip, false)
}

pub fn icon_toggle(ui: &mut egui::Ui, icon: Icon, tooltip: &str, selected: bool) -> egui::Response {
    toolbar_button(ui, tooltip, selected, |ui, rect, color| {
        icon_image(icon, color).paint_at(
            ui,
            egui::Rect::from_center_size(rect.center(), egui::vec2(16.0, 16.0)),
        );
    })
}

pub(crate) fn toolbar_button(
    ui: &mut egui::Ui,
    tooltip: &str,
    selected: bool,
    paint: impl FnOnce(&egui::Ui, egui::Rect, Color32),
) -> egui::Response {
    let selected_fill = hover_fill(ui);
    toolbar_button_with_selected_fill(ui, tooltip, selected, selected_fill, paint)
}

pub(crate) fn toolbar_button_with_selected_fill(
    ui: &mut egui::Ui,
    tooltip: &str,
    selected: bool,
    selected_fill: Color32,
    paint: impl FnOnce(&egui::Ui, egui::Rect, Color32),
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(space::CONTROL), egui::Sense::click());
    crate::ui_probe::record(ui.ctx(), format!("button:{tooltip}"), rect);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, ui.is_enabled(), selected, tooltip)
    });
    if ui.is_rect_visible(rect) {
        if selected {
            ui.painter().rect_filled(rect, radius::ROW, selected_fill);
        }
        control_feedback(ui, &response);
        let color = if (selected || response.hovered()) && response.enabled() {
            ui.visuals().text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        paint(ui, rect, color);
    }
    response.on_hover_ui(|ui| {
        ui.label(egui::RichText::new(tooltip).size(13.0));
    })
}

/// The drop-down arrow shared by every `ComboBox`.
pub fn combo_chevron(
    ui: &egui::Ui,
    rect: egui::Rect,
    visuals: &egui::style::WidgetVisuals,
    open: bool,
) {
    icon_image(Icon::Disclosure, visuals.text_color())
        .rotate(
            if open {
                -std::f32::consts::FRAC_PI_2
            } else {
                std::f32::consts::FRAC_PI_2
            },
            egui::Vec2::splat(0.5),
        )
        .paint_at(
            ui,
            egui::Rect::from_center_size(rect.center(), egui::vec2(12.0, 12.0)),
        );
}

#[cfg(test)]
mod tests {
    #[test]
    fn system_appearance_changes_both_custom_styles_and_explicit_choices_ignore_os_changes() {
        use super::{Appearance, apply_appearance};
        use eframe::egui::{self, Theme};
        let ctx = egui::Context::default();
        for appearance in [Appearance::System, Appearance::Dark, Appearance::Light] {
            apply_appearance(&ctx, appearance);
            for system_theme in [Theme::Light, Theme::Dark, Theme::Light] {
                ctx.run_ui(
                    egui::RawInput {
                        system_theme: Some(system_theme),
                        ..Default::default()
                    },
                    |ui| {
                        let dark = match appearance {
                            Appearance::System => system_theme == Theme::Dark,
                            Appearance::Dark => true,
                            Appearance::Light => false,
                        };
                        assert_eq!(ui.visuals().dark_mode, dark);
                        assert_eq!(
                            ui.visuals().window_fill,
                            super::palette::Palette::Teal.background(dark)
                        );
                        assert_eq!(egui::TextStyle::Button.resolve(ui.style()).size, 14.0);
                        assert_eq!(ui.spacing().scroll.bar_width, 6.0);
                    },
                )
                .drop_without_applying_deltas();
            }
        }
    }

    #[test]
    fn love_space_uses_light_neutral_hover_washes_without_neutralizing_its_surfaces() {
        use super::palette::Palette;
        use eframe::egui::{self, Color32};
        for (dark, hover, pressed, background) in [
            (
                false,
                Color32::from_rgb(245, 245, 245),
                Color32::from_rgb(229, 229, 229),
                Color32::from_rgb(251, 245, 245),
            ),
            (
                true,
                Color32::from_rgb(38, 38, 38),
                Color32::from_rgb(51, 51, 51),
                Color32::from_rgb(29, 23, 27),
            ),
        ] {
            let ctx = egui::Context::default();
            super::palette::select(&ctx, Palette::LoveSpace);
            super::apply(&ctx, dark);
            ctx.run_ui(egui::RawInput::default(), |ui| {
                assert_eq!(ui.visuals().window_fill, background);
                assert_eq!(ui.visuals().widgets.hovered.weak_bg_fill, hover);
                assert_eq!(ui.visuals().widgets.active.weak_bg_fill, pressed);
            })
            .drop_without_applying_deltas();
        }
    }

    #[test]
    fn document_font_controls_change_glyphs_without_resizing_other_ui() {
        use eframe::egui;
        for dark in [false, true] {
            let ctx = egui::Context::default();
            super::apply(&ctx, dark);
            let mut widths = Vec::new();
            ctx.run_ui(egui::RawInput::default(), |ui| {
                let before = ui.label("Navigation").rect.width();
                let button_font = egui::TextStyle::Button.resolve(ui.style());
                for size in [10, 18, 30] {
                    let width = ui
                        .scope(|ui| {
                            super::document_style(ui, size);
                            assert_eq!(
                                egui::TextStyle::Body.resolve(ui.style()).size,
                                f32::from(size)
                            );
                            assert_eq!(egui::TextStyle::Button.resolve(ui.style()), button_font);
                            if size == 18 {
                                assert_eq!(super::document_size(ui, 32.436), 32.436);
                            }
                            ui.label("Document text").rect.width()
                        })
                        .inner;
                    widths.push(width);
                    assert_eq!(egui::TextStyle::Body.resolve(ui.style()).size, 14.0);
                }
                assert_eq!(ui.label("Navigation").rect.width(), before);
            })
            .drop_without_applying_deltas();
            assert!(widths[0] < widths[1] && widths[1] < widths[2], "{widths:?}");
        }
    }

    #[test]
    fn wheel_steps_are_immediate_and_leave_no_smoothing_tail() {
        use eframe::egui::{self, Event, Modifiers, MouseWheelSource, MouseWheelUnit, TouchPhase};
        fn frame(ctx: &egui::Context, time: f64, events: Vec<Event>) -> f32 {
            let mut delta = None;
            ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    if delta.is_none() {
                        delta = Some(ui.input(|input| input.smooth_scroll_delta().y));
                    }
                },
            )
            .drop_without_applying_deltas();
            delta.unwrap()
        }
        let wheel = || Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: egui::vec2(0.0, -1.0),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        };
        let before = egui::Context::default();
        let smoothed = frame(&before, 1.0, vec![wheel()]);
        assert!(smoothed.abs() < 40.0);
        let after = egui::Context::default();
        super::apply(&after, true);
        assert_eq!(frame(&after, 1.0, vec![wheel()]), -150.0);
        assert_eq!(frame(&after, 1.016, vec![]), 0.0);
        assert_eq!(frame(&after, 1.1, vec![]), 0.0);
    }

    #[test]
    fn bidi_paragraphs_keep_the_editors_left_to_right_base_direction() {
        use eframe::egui::{self, Color32, FontId};
        let ctx = egui::Context::default();
        super::install_fonts(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for text in ["## فارسی", "English 42"] {
                let galley = ui.fonts_mut(|fonts| {
                    fonts.layout_no_wrap(text.into(), FontId::proportional(18.0), Color32::WHITE)
                });
                let row = &galley.rows[0];
                assert_eq!(row.text(), text);
                assert!(row.glyphs[0].pos.x < row.glyphs[3].pos.x, "{text}");
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn bidi_end_cursor_and_arabic_marks_keep_their_logical_owners() {
        use eframe::egui::{self, Color32, FontId};
        let ctx = egui::Context::default();
        super::install_fonts(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            for text in ["ملف PDF", "صفحة 12 من 340", "English 42"] {
                let galley = ui.fonts_mut(|fonts| {
                    fonts.layout_no_wrap(text.into(), FontId::proportional(18.0), Color32::WHITE)
                });
                let row = &galley.rows[0];
                let last = row.glyphs.last().unwrap();
                assert!(!last.is_rtl());
                let expected = if row.glyphs.iter().any(|glyph| glyph.is_rtl()) {
                    last.max_x()
                } else {
                    row.size.x
                };
                assert!(
                    (row.x_offset(text.chars().count().into()) - expected).abs() < 0.01,
                    "End cursor left its final logical run in {text:?}"
                );
            }
            let text = "بِسْمِ";
            let galley = ui.fonts_mut(|fonts| {
                fonts.layout_no_wrap(text.into(), FontId::proportional(26.0), Color32::WHITE)
            });
            assert!(
                galley.rows[0].glyphs[2].advance_width > 0.0,
                "The base س must own its advancing glyph before its mark"
            );
            assert_eq!(
                galley.rows[0].text(),
                text,
                "Glyph metadata must retain logical Unicode characters"
            );
        });
        output.textures_delta.clear();
    }

    #[test]
    fn mixed_direction_selection_paints_only_its_logical_characters() {
        use eframe::egui::{
            self, Color32, FontId,
            text::{CCursor, CCursorRange},
        };
        let ctx = egui::Context::default();
        super::install_fonts(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut galley = ui.fonts_mut(|fonts| {
                fonts.layout_no_wrap(
                    "Open ملف now".into(),
                    FontId::proportional(18.0),
                    Color32::WHITE,
                )
            });
            let glyphs = galley.rows[0].glyphs.clone();
            let height = galley.rows[0].height();
            let mut visuals = egui::Visuals::dark();
            let color = Color32::from_rgb(21, 199, 63);
            visuals.selection.bg_fill = color;
            let selection = CCursorRange::two(CCursor::new(0), CCursor::new(5));
            egui::text_selection::visuals::paint_text_selection(
                &mut galley,
                &visuals,
                &selection,
                None,
            );
            let vertices: Vec<_> = galley.rows[0]
                .visuals
                .mesh
                .vertices
                .iter()
                .filter(|vertex| vertex.color == color)
                .map(|vertex| vertex.pos)
                .collect();
            let rectangles: Vec<_> = vertices
                .chunks_exact(4)
                .map(|vertices| {
                    vertices.iter().fold(egui::Rect::NOTHING, |rect, &point| {
                        rect.union(egui::Rect::from_pos(point))
                    })
                })
                .collect();
            for (index, glyph) in glyphs
                .iter()
                .enumerate()
                .filter(|(_, glyph)| glyph.advance_width > 0.0)
            {
                let center = egui::pos2(glyph.logical_rect().center().x, height / 2.0);
                assert_eq!(
                    rectangles.iter().any(|rect| rect.contains(center)),
                    index < 5,
                    "Selection painted the wrong logical glyph {index}"
                );
            }
        });
        output.textures_delta.clear();
    }
    #[test]
    fn prose_and_heading_families_cover_persian_letters() {
        let ctx = eframe::egui::Context::default();
        super::install_fonts(&ctx);
        let mut output = ctx.run_ui(eframe::egui::RawInput::default(), |ui| {
            for family in [
                eframe::egui::FontFamily::Proportional,
                eframe::egui::FontFamily::Name("semibold".into()),
                eframe::egui::FontFamily::Name("bold".into()),
                eframe::egui::FontFamily::Name("italic".into()),
            ] {
                let font = eframe::egui::FontId::new(18.0, family.clone());
                assert!(
                    ui.fonts_mut(|fonts| fonts.has_glyphs(&font, "فارسی سلام دنیا")),
                    "Missing Persian glyphs in {family:?}"
                );
                assert!(ui.fonts_mut(|fonts| fonts.has_glyphs(&font, "English 42")));
                for text in [
                    "سلام دنیا",
                    "Rust نسخه 42",
                    "English 42",
                    "بِسْمِ لا می‌توانیم",
                    "Hebrew אבג 42",
                ] {
                    let galley = ui.fonts_mut(|fonts| {
                        fonts.layout(
                            text.to_owned(),
                            font.clone(),
                            eframe::egui::Color32::WHITE,
                            84.0,
                        )
                    });
                    let rendered: usize = galley
                        .rows
                        .iter()
                        .map(|row| row.char_count_excluding_newline().0)
                        .sum();
                    assert_eq!(
                        rendered,
                        text.chars().count(),
                        "Shaping changed logical cursor count for {text:?} in {family:?}"
                    );
                    assert_eq!(
                        galley.rows.iter().map(|row| row.text()).collect::<String>(),
                        text
                    );
                    assert_eq!(galley.end().index.0, text.chars().count());
                }
            }
        });
        output.textures_delta.clear();
    }
    use super::Icon;
    use std::collections::HashSet;

    #[test]
    fn different_icon_actions_have_distinct_real_vector_artwork() {
        let mut names = HashSet::new();
        let mut artwork = HashSet::new();
        for icon in Icon::ALL {
            let (name, bytes) = icon.asset();
            assert!(names.insert(name), "duplicate asset name: {icon:?}");
            assert!(
                artwork.insert(bytes),
                "two different actions share identical artwork: {icon:?}"
            );
            let svg = std::str::from_utf8(bytes).unwrap();
            assert!(svg.contains("<path"), "missing genuine paths: {name}");
            for forbidden in ["<image", "<script", "<text", "<foreignObject", "data:image"] {
                assert!(
                    !svg.contains(forbidden),
                    "non-vector or active content: {name}"
                );
            }
        }
    }
}
