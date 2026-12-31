use eframe::egui::{self, Color32};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
#[path = "typography.rs"]
mod typography;
pub use typography::DocumentLayout;
use typography::Typography;

pub const TEMPLATE: &str = r"/* Custom colors with GitHub-style code highlighting */
:root {
  --inline-code-text: light-dark(#953800, #ffa657);
  --inline-code-background: light-dark(#eaeef2, #30363d);
  --code-background: light-dark(#f6f8fa, #0d1117);
  --code-normal: light-dark(#24292f, #e6edf3);
  --code-keyword: light-dark(#cf222e, #ff7b72);
  --code-operator: var(--code-keyword);
  --code-string: light-dark(#0a3069, #a5d6ff);
  --code-function: light-dark(#8250df, #d2a8ff);
  --code-value: light-dark(#0550ae, #79c0ff);
  --code-comment: light-dark(#6e7781, #8b949e);

  --light-background: #f7f6f2;
  --light-sidebar: #e9ebe7;
  --light-accent: #0e757c;
  --light-text: #252524;
  --light-muted: #657071;

  --dark-background: #171b1d;
  --dark-sidebar: #111517;
  --dark-accent: #65b7b6;
  --dark-text: #e6e0d3;
  --dark-muted: #9ba5a5;
}
";
// Whole Obsidian themes (e.g. Minimal ≈ 267 KB) paste in far above 64 KiB.
// The input cap only bounds what can be pasted; the expansion cap separately
// bounds memory and parse time when custom properties reference one another.
const FILE_LIMIT: usize = 512 * 1024;
const EXPANSION_LIMIT: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub background: Color32,
    pub sidebar: Color32,
    pub accent: Color32,
    pub text: Color32,
    pub muted: Color32,
}

/// Optional interface roles copied from Obsidian themes. `None` keeps the
/// color Rustidian derives from the five base colors today.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InterfaceColors {
    pub faint: Option<Color32>,
    pub error: Option<Color32>,
    pub selection: Option<Color32>,
    pub caret: Option<Color32>,
    pub code_background: Option<Color32>,
    pub code_text: Option<Color32>,
    pub inline_code_text: Option<Color32>,
    pub inline_code_background: Option<Color32>,
    pub border: Option<Color32>,
    pub hover: Option<Color32>,
    pub pressed: Option<Color32>,
    pub scroll_handle: Option<Color32>,
    pub scroll_track: Option<Color32>,
}

/// Optional document roles. `None` keeps the palette-derived rendering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DocumentColors {
    pub h1: Option<Color32>,
    pub h2: Option<Color32>,
    pub h3: Option<Color32>,
    pub h4: Option<Color32>,
    pub h5: Option<Color32>,
    pub h6: Option<Color32>,
    pub bold: Option<Color32>,
    pub italic: Option<Color32>,
    pub strikethrough: Option<Color32>,
    pub highlight: Option<Color32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BlockquoteColors {
    pub text: Option<Color32>,
    pub background: Option<Color32>,
    pub border: Option<Color32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableColors {
    pub text: Option<Color32>,
    pub border: Option<Color32>,
    pub header_background: Option<Color32>,
    pub header_hover: Option<Color32>,
    pub header_text: Option<Color32>,
    pub row_alt: Option<Color32>,
    pub row_hover: Option<Color32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GraphColors {
    pub text: Option<Color32>,
    pub line: Option<Color32>,
    pub node: Option<Color32>,
    pub unresolved: Option<Color32>,
    pub tag: Option<Color32>,
    pub attachment: Option<Color32>,
    /// `--graph-node-focused`: the active note's node.
    pub focused: Option<Color32>,
}

/// Obsidian `--code-*` syntax roles. `None` keeps the syntax theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SyntaxColors {
    pub normal: Option<Color32>,
    pub comment: Option<Color32>,
    pub function: Option<Color32>,
    pub important: Option<Color32>,
    pub keyword: Option<Color32>,
    pub operator: Option<Color32>,
    pub property: Option<Color32>,
    pub punctuation: Option<Color32>,
    pub string: Option<Color32>,
    pub tag: Option<Color32>,
    pub value: Option<Color32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColorRoles {
    pub interface: InterfaceColors,
    pub document: DocumentColors,
    pub blockquote: BlockquoteColors,
    pub table: TableColors,
    pub graph: GraphColors,
    pub syntax: SyntaxColors,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    typography: Arc<[Typography; 2]>,
    pub light: Colors,
    pub dark: Colors,
    pub light_roles: ColorRoles,
    pub dark_roles: ColorRoles,
}

impl Theme {
    pub fn colors(&self, dark: bool) -> Colors {
        if dark { self.dark } else { self.light }
    }

    /// Optional theme-defined roles for one appearance. Everything left as
    /// `None` keeps the color Rustidian derives today.
    pub fn roles(&self, dark: bool) -> ColorRoles {
        if dark {
            self.dark_roles
        } else {
            self.light_roles
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            typography: Default::default(),
            light: Colors {
                background: Color32::from_rgb(247, 246, 242),
                sidebar: Color32::from_rgb(233, 235, 231),
                accent: Color32::from_rgb(14, 117, 124),
                text: Color32::from_rgb(37, 37, 36),
                muted: Color32::from_rgb(101, 112, 113),
            },
            dark: Colors {
                background: Color32::from_rgb(23, 27, 29),
                sidebar: Color32::from_rgb(17, 21, 23),
                accent: Color32::from_rgb(101, 183, 182),
                text: Color32::from_rgb(230, 224, 211),
                muted: Color32::from_rgb(155, 165, 165),
            },
            light_roles: ColorRoles::default(),
            dark_roles: ColorRoles::default(),
        }
    }
}

pub(super) fn document_layout(ui: &egui::Ui, pane: f32, readable: bool) -> DocumentLayout {
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    with_typography(ui.ctx(), |style| {
        DocumentLayout::new(style, size, pane, readable)
    })
}

pub(super) fn font_size(ctx: &egui::Context, base: f32) -> f32 {
    with_typography(ctx, |style| style.font_size(base))
}

pub(super) fn leading(ui: &egui::Ui) -> f32 {
    let size = egui::TextStyle::Body.resolve(ui.style()).size;
    with_typography(ui.ctx(), |style| style.leading(size))
}

pub(super) fn font_families(ctx: &egui::Context) -> super::fonts::Fonts {
    with_typography(ctx, |style| style.families.clone())
}

fn with_typography<R>(ctx: &egui::Context, f: impl FnOnce(&Typography) -> R) -> R {
    if super::palette::current(ctx) == super::palette::Palette::Custom {
        let dark = ctx.theme() == egui::Theme::Dark;
        f(&current(ctx).typography[usize::from(dark)])
    } else {
        f(&Typography::default())
    }
}

pub fn path() -> Option<PathBuf> {
    super::palette::state_base()
        .map(|base| rustidian::paths::app_directory(&base).join("theme.css"))
}

pub fn css_text() -> String {
    path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .filter(|css| !css.trim().is_empty())
        .unwrap_or_else(|| TEMPLATE.into())
}

pub fn write(css: &str) -> Result<Theme, String> {
    let theme = parse(css)?;
    let path = path().ok_or_else(|| "No settings directory is available.".to_owned())?;
    let parent = path
        .parent()
        .ok_or_else(|| "No settings directory is available.".to_owned())?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("Cannot create the theme folder: {error}"))?;
    let mut file = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("Cannot prepare the theme file: {error}"))?;
    file.write_all(css.as_bytes())
        .map_err(|error| format!("Cannot write the theme file: {error}"))?;
    file.persist(&path)
        .map_err(|error| format!("Cannot save the theme file: {error}"))?;
    Ok(theme)
}

fn id() -> egui::Id {
    egui::Id::unique("rustidian-custom-theme")
}

static REVISION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn bump_revision() {
    REVISION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

fn modified() -> Option<std::time::SystemTime> {
    path()
        .and_then(|path| std::fs::metadata(path).ok())
        .and_then(|metadata| metadata.modified().ok())
}

pub fn current(ctx: &egui::Context) -> Theme {
    let id = id();
    let pass = ctx.cumulative_pass_nr();
    if let Some((theme, _, checked)) =
        ctx.data(|data| data.get_temp::<(Theme, Option<std::time::SystemTime>, u64)>(id))
        && checked == pass
    {
        return theme;
    }
    let modified = modified();
    if let Some((theme, cached, _)) =
        ctx.data(|data| data.get_temp::<(Theme, Option<std::time::SystemTime>, u64)>(id))
        && cached == modified
    {
        ctx.data_mut(|data| data.insert_temp(id, (theme.clone(), modified, pass)));
        return theme;
    }
    let theme = parse(&css_text()).unwrap_or_default();
    bump_revision();
    ctx.data_mut(|data| data.insert_temp(id, (theme.clone(), modified, pass)));
    theme
}

pub fn replace(ctx: &egui::Context, theme: Theme) {
    bump_revision();
    let entry = (theme, modified(), ctx.cumulative_pass_nr());
    ctx.data_mut(|data| data.insert_temp(id(), entry));
}

/// A process-wide generation counter for the cached file-backed theme. It
/// changes when the file is re-read or Settings applies a replacement, so the
/// native style can refresh as one consistent set instead of piecemeal.
pub fn revision(ctx: &egui::Context) -> u64 {
    current(ctx);
    REVISION.load(std::sync::atomic::Ordering::Relaxed)
}

/// A parsed theme plus one warning per recognized variable that could not be
/// resolved. Fatal failures (too large, unbalanced braces, no usable
/// declarations) still come back as `Err`.
#[derive(Clone, Debug, PartialEq)]
pub struct ParseReport {
    pub theme: Theme,
    pub warnings: Vec<String>,
}

pub fn parse(css: &str) -> Result<Theme, String> {
    analyze(css).map(|report| report.theme)
}

/// Like [`parse`], but also reports which recognized variables were skipped
/// because their values could not be resolved.
pub fn analyze(css: &str) -> Result<ParseReport, String> {
    if css.len() > FILE_LIMIT {
        return Err("The theme file is too large. Keep it under 512 KB.".into());
    }
    let css = strip_comments(css);
    let mut parsed = Parsed::default();
    let mut order = 0;
    parse_rules(&css, Scope::Both, &mut parsed, &mut order, 0)?;
    for (index, declaration) in parsed.declarations.iter().enumerate() {
        parsed
            .by_name
            .entry(declaration.name.clone())
            .or_default()
            .push(index);
    }
    parsed.finish()
}

type Slot = Option<(u8, usize, Color32)>;

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
enum Target {
    Background,
    Sidebar,
    Accent,
    Text,
    Muted,
    Faint,
    Error,
    Selection,
    Caret,
    CodeBackground,
    CodeText,
    InlineCodeText,
    InlineCodeBackground,
    Border,
    Hover,
    Pressed,
    ScrollHandle,
    ScrollTrack,
    H1,
    H2,
    H3,
    H4,
    H5,
    H6,
    Bold,
    Italic,
    Strikethrough,
    Highlight,
    QuoteText,
    QuoteBackground,
    QuoteBorder,
    TableBorder,
    TableHeaderBackground,
    TableHeaderHover,
    TableHeaderText,
    TableRowAlt,
    TableRowHover,
    GraphText,
    GraphLine,
    GraphNode,
    GraphUnresolved,
    GraphTag,
    GraphAttachment,
    SyntaxNormal,
    SyntaxComment,
    SyntaxFunction,
    SyntaxImportant,
    SyntaxKeyword,
    SyntaxOperator,
    SyntaxProperty,
    SyntaxPunctuation,
    SyntaxString,
    SyntaxTag,
    SyntaxValue,
    TableText,
    GraphFocused,
}

const TARGET_COUNT: usize = Target::GraphFocused as usize + 1;

#[derive(Clone, Copy)]
struct ColorPatch {
    slots: [Slot; TARGET_COUNT],
}

impl Default for ColorPatch {
    fn default() -> Self {
        Self {
            slots: [None; TARGET_COUNT],
        }
    }
}

impl ColorPatch {
    fn take(&self, target: Target) -> Option<Color32> {
        self.slots[target as usize].map(|(_, _, color)| color)
    }

    fn finish(self, base: Colors) -> (Colors, ColorRoles) {
        fn pick(patch: &ColorPatch, target: Target, fallback: Color32) -> Color32 {
            patch.take(target).unwrap_or(fallback)
        }
        let colors = Colors {
            background: pick(&self, Target::Background, base.background),
            sidebar: pick(&self, Target::Sidebar, base.sidebar),
            accent: pick(&self, Target::Accent, base.accent),
            text: pick(&self, Target::Text, base.text),
            muted: pick(&self, Target::Muted, base.muted),
        };
        let roles = ColorRoles {
            interface: InterfaceColors {
                faint: self.take(Target::Faint),
                error: self.take(Target::Error),
                selection: self.take(Target::Selection),
                caret: self.take(Target::Caret),
                code_background: self.take(Target::CodeBackground),
                code_text: self.take(Target::CodeText),
                inline_code_text: self.take(Target::InlineCodeText),
                inline_code_background: self.take(Target::InlineCodeBackground),
                border: self.take(Target::Border),
                hover: self.take(Target::Hover),
                pressed: self.take(Target::Pressed),
                scroll_handle: self.take(Target::ScrollHandle),
                scroll_track: self.take(Target::ScrollTrack),
            },
            document: DocumentColors {
                h1: self.take(Target::H1),
                h2: self.take(Target::H2),
                h3: self.take(Target::H3),
                h4: self.take(Target::H4),
                h5: self.take(Target::H5),
                h6: self.take(Target::H6),
                bold: self.take(Target::Bold),
                italic: self.take(Target::Italic),
                strikethrough: self.take(Target::Strikethrough),
                highlight: self.take(Target::Highlight),
            },
            blockquote: BlockquoteColors {
                text: self.take(Target::QuoteText),
                background: self.take(Target::QuoteBackground),
                border: self.take(Target::QuoteBorder),
            },
            table: TableColors {
                text: self.take(Target::TableText),
                border: self.take(Target::TableBorder),
                header_background: self.take(Target::TableHeaderBackground),
                header_hover: self.take(Target::TableHeaderHover),
                header_text: self.take(Target::TableHeaderText),
                row_alt: self.take(Target::TableRowAlt),
                row_hover: self.take(Target::TableRowHover),
            },
            graph: GraphColors {
                text: self.take(Target::GraphText),
                line: self.take(Target::GraphLine),
                node: self.take(Target::GraphNode),
                unresolved: self.take(Target::GraphUnresolved),
                tag: self.take(Target::GraphTag),
                attachment: self.take(Target::GraphAttachment),
                focused: self.take(Target::GraphFocused),
            },
            syntax: SyntaxColors {
                normal: self.take(Target::SyntaxNormal),
                comment: self.take(Target::SyntaxComment),
                function: self.take(Target::SyntaxFunction),
                important: self.take(Target::SyntaxImportant),
                keyword: self.take(Target::SyntaxKeyword),
                operator: self.take(Target::SyntaxOperator),
                property: self.take(Target::SyntaxProperty),
                punctuation: self.take(Target::SyntaxPunctuation),
                string: self.take(Target::SyntaxString),
                tag: self.take(Target::SyntaxTag),
                value: self.take(Target::SyntaxValue),
            },
        };
        (colors, roles)
    }
}

struct Declaration {
    name: String,
    value: String,
    scope: Scope,
    order: usize,
    targets: Vec<(Target, u8)>,
}

#[derive(Default)]
struct Parsed {
    declarations: Vec<Declaration>,
    /// Variable name → declaration indices, so `var()` lookups do not scan
    /// every declaration. Indices stay in order of appearance.
    by_name: std::collections::HashMap<String, Vec<usize>>,
    stylesheet: bool,
}

impl Parsed {
    fn finish(&self) -> Result<ParseReport, String> {
        let mut patch = Patch::default();
        let mut warnings = Vec::new();
        let mut seen_warnings = std::collections::HashSet::new();
        let mut first_failure = None;
        let mut applied = 0usize;
        for declaration in &self.declarations {
            if declaration.targets.is_empty() {
                continue;
            }
            for mode in [Scope::Light, Scope::Dark] {
                if !applies(declaration.scope, mode) {
                    continue;
                }
                match resolve_color(self, &declaration.value, mode) {
                    Some(color) => {
                        applied += 1;
                        for &(target, rank) in &declaration.targets {
                            patch.assign(
                                target,
                                mode,
                                declaration.scope,
                                rank,
                                declaration.order,
                                color,
                            );
                        }
                    }
                    None => {
                        let message = format!(
                            "{} needs a color value, or a var() reference that resolves to one.",
                            declaration.name
                        );
                        if first_failure.is_none() {
                            first_failure = Some(message.clone());
                        }
                        if seen_warnings.insert(message.clone()) {
                            warnings.push(message);
                        }
                    }
                }
            }
        }
        let typography = [Scope::Light, Scope::Dark].map(|mode| Typography::parse(self, mode));
        if applied == 0
            && !self.stylesheet
            && typography.iter().all(|t| *t == Typography::default())
        {
            return Err(first_failure
                .unwrap_or_else(|| "Add a CSS rule or a supported theme variable.".into()));
        }
        Ok(ParseReport {
            theme: patch.finish(typography),
            warnings,
        })
    }

    fn declaration_for(&self, name: &str, mode: Scope) -> Option<&Declaration> {
        self.by_name
            .get(name)?
            .iter()
            .copied()
            .map(|index| &self.declarations[index])
            .filter(|declaration| applies(declaration.scope, mode))
            .max_by_key(|declaration| (declaration.scope == mode, declaration.order))
    }
}

#[derive(Default)]
struct Patch {
    light: ColorPatch,
    dark: ColorPatch,
}

impl Patch {
    fn assign(
        &mut self,
        target: Target,
        mode: Scope,
        scope: Scope,
        rank: u8,
        order: usize,
        color: Color32,
    ) {
        let rank = rank.saturating_add(u8::from(scope != Scope::Both));
        let (light, dark) = (mode == Scope::Light, mode == Scope::Dark);
        for (selected, patch) in [(light, &mut self.light), (dark, &mut self.dark)] {
            if !selected {
                continue;
            }
            let slot = &mut patch.slots[target as usize];
            if slot.is_none_or(|(old_rank, old_order, _)| {
                rank > old_rank || rank == old_rank && order >= old_order
            }) {
                *slot = Some((rank, order, color));
            }
        }
    }

    fn finish(self, typography: [Typography; 2]) -> Theme {
        let default = Theme::default();
        let (light, light_roles) = self.light.finish(default.light);
        let (dark, dark_roles) = self.dark.finish(default.dark);
        Theme {
            typography: Arc::new(typography),
            light,
            dark,
            light_roles,
            dark_roles,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Light,
    Dark,
    Both,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Scope {
    Light,
    Dark,
    Both,
}

fn parse_rules(
    input: &str,
    inherited: Scope,
    parsed: &mut Parsed,
    order: &mut usize,
    depth: usize,
) -> Result<(), String> {
    if depth > 32 {
        return Err("The theme nests CSS rules too deeply.".into());
    }
    let mut position = 0;
    while position < input.len() {
        position = skip_separators(input, position);
        if position >= input.len() {
            break;
        }
        if input.as_bytes()[position] == b'}' {
            break;
        }
        let rest = &input[position..];
        let Some(open_offset) = find_outside(rest, b'{') else {
            break;
        };
        if rest.starts_with('@')
            && let Some(end) = find_outside(rest, b';')
            && end < open_offset
        {
            position += end + 1;
            continue;
        }
        let open = position + open_offset;
        let selector = input[position..open].trim();
        let Some(close) = matching_brace(input, open) else {
            return Err(format!(
                "The rule starting at {selector:?} is missing its closing brace."
            ));
        };
        let body = &input[open + 1..close];
        let lower = selector.to_ascii_lowercase();
        if lower.starts_with("@media") {
            if let Some(scope) = media_scope(&lower).and_then(|scope| narrow(inherited, scope)) {
                parse_rules(body, scope, parsed, order, depth + 1)?;
            } else {
                parsed.stylesheet |= body.contains('{') && body.contains(':');
            }
        } else if lower.starts_with("@layer") {
            parse_rules(body, inherited, parsed, order, depth + 1)?;
        } else if lower.starts_with('@') {
            parsed.stylesheet |= body.contains(':');
        } else if !lower.is_empty() {
            parse_declarations(body, &lower, inherited, parsed, order);
        }
        position = close + 1;
    }
    Ok(())
}

fn parse_declarations(
    body: &str,
    selector: &str,
    inherited: Scope,
    parsed: &mut Parsed,
    order: &mut usize,
) {
    let root = rule_scope(selector).and_then(|scope| narrow(inherited, scope));
    let mut property_cache = HashMap::new();
    for declaration in split_declarations(body) {
        let declaration = declaration.trim();
        let Some((name, value)) = declaration.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let (name, scope) = if name.starts_with("--") {
            let Some(scope) = root else { continue };
            (name, scope)
        } else {
            // Other selectors and properties are rendered by the reading view.
            if name.is_empty() || !name.bytes().all(is_ident) || value.trim().is_empty() {
                continue;
            }
            parsed.stylesheet = true;
            let Some((property, scope)) = *property_cache
                .entry(name)
                .or_insert_with_key(|name| typography::native_property(selector, name))
            else {
                continue;
            };
            let Some(scope) = narrow(inherited, scope) else {
                continue;
            };
            (property.to_owned(), scope)
        };
        let (declared_mode, targets) = variable(&name)
            .map(|(mode, targets)| (Some(mode), targets))
            .unwrap_or((None, Vec::new()));
        let scope = match declared_mode {
            Some(Mode::Light) => Scope::Light,
            Some(Mode::Dark) => Scope::Dark,
            _ => scope,
        };
        *order += 1;
        parsed.declarations.push(Declaration {
            name,
            value: without_important(value).to_owned(),
            scope,
            order: *order,
            targets,
        });
    }
}

/// Advance string scanning for one byte. Returns true when the byte belongs
/// to a string (including the opening or closing quote). CSS ends an invalid
/// unclosed string at a newline, which keeps one bad value from swallowing a
/// whole declaration block.
fn scan_quote(byte: u8, quote: &mut Option<u8>, escaped: &mut bool) -> bool {
    if let Some(mark) = *quote {
        if *escaped {
            *escaped = false;
        } else if byte == b'\\' {
            *escaped = true;
        } else if byte == mark || matches!(byte, b'\n' | b'\r') {
            *quote = None;
        }
        return true;
    }
    if matches!(byte, b'"' | b'\'') {
        *quote = Some(byte);
        return true;
    }
    false
}

/// Split a declaration block on `;` at paren depth zero outside strings, so
/// data URIs and functions cannot hide later custom properties.
fn split_declarations(body: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut start = 0;
    for (index, byte) in body.bytes().enumerate() {
        if scan_quote(byte, &mut quote, &mut escaped) {
            continue;
        }
        match byte {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b';' if depth == 0 => {
                parts.push(&body[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(&body[start..]);
    parts
}

/// Map a custom property name to the roles it feeds. Rustidian's own names
/// outrank Obsidian aliases so both can coexist in one file.
fn variable(name: &str) -> Option<(Mode, Vec<(Target, u8)>)> {
    let without_prefix = name.strip_prefix("--")?;
    let (mode, rest) = if let Some(rest) = without_prefix.strip_prefix("light-") {
        (Mode::Light, rest)
    } else if let Some(rest) = without_prefix.strip_prefix("dark-") {
        (Mode::Dark, rest)
    } else {
        (Mode::Both, without_prefix)
    };
    let native = match rest {
        "background" => Some(vec![(Target::Background, 0)]),
        "sidebar" | "side" => Some(vec![(Target::Sidebar, 0)]),
        "accent" => Some(vec![(Target::Accent, 0)]),
        "text" | "foreground" => Some(vec![(Target::Text, 0)]),
        "muted" | "muted-text" => Some(vec![(Target::Muted, 0)]),
        "faint" | "faint-text" => Some(vec![(Target::Faint, 0)]),
        "error" | "error-text" => Some(vec![(Target::Error, 0)]),
        "selection" => Some(vec![(Target::Selection, 0)]),
        "caret" => Some(vec![(Target::Caret, 0)]),
        "code-background" => Some(vec![(Target::CodeBackground, 0)]),
        "code-text" => Some(vec![(Target::CodeText, 0)]),
        "inline-code-text" => Some(vec![(Target::InlineCodeText, 0)]),
        "inline-code-background" => Some(vec![(Target::InlineCodeBackground, 0)]),
        "border" => Some(vec![(Target::Border, 0)]),
        "hover" => Some(vec![(Target::Hover, 0)]),
        "pressed" => Some(vec![(Target::Pressed, 0)]),
        "scroll-handle" | "scrollbar-thumb" => Some(vec![(Target::ScrollHandle, 0)]),
        "scroll-track" | "scrollbar" => Some(vec![(Target::ScrollTrack, 0)]),
        "h1" => Some(vec![(Target::H1, 0)]),
        "h2" => Some(vec![(Target::H2, 0)]),
        "h3" => Some(vec![(Target::H3, 0)]),
        "h4" => Some(vec![(Target::H4, 0)]),
        "h5" => Some(vec![(Target::H5, 0)]),
        "h6" => Some(vec![(Target::H6, 0)]),
        "bold" => Some(vec![(Target::Bold, 0)]),
        "italic" => Some(vec![(Target::Italic, 0)]),
        "strikethrough" => Some(vec![(Target::Strikethrough, 0)]),
        "highlight" => Some(vec![(Target::Highlight, 0)]),
        "blockquote-text" => Some(vec![(Target::QuoteText, 0)]),
        "blockquote-background" => Some(vec![(Target::QuoteBackground, 0)]),
        "blockquote-border" => Some(vec![(Target::QuoteBorder, 0)]),
        "table-text" => Some(vec![(Target::TableText, 0)]),
        "table-border" => Some(vec![(Target::TableBorder, 0)]),
        "table-header-background" => Some(vec![(Target::TableHeaderBackground, 0)]),
        "table-header-hover" => Some(vec![(Target::TableHeaderHover, 0)]),
        "table-header-text" => Some(vec![(Target::TableHeaderText, 0)]),
        "table-row-alt" => Some(vec![(Target::TableRowAlt, 0)]),
        "table-row-hover" => Some(vec![(Target::TableRowHover, 0)]),
        "graph-text" => Some(vec![(Target::GraphText, 0)]),
        "graph-line" => Some(vec![(Target::GraphLine, 0)]),
        "graph-node" => Some(vec![(Target::GraphNode, 0)]),
        "graph-unresolved" => Some(vec![(Target::GraphUnresolved, 0)]),
        "graph-tag" => Some(vec![(Target::GraphTag, 0)]),
        "graph-attachment" => Some(vec![(Target::GraphAttachment, 0)]),
        "graph-focused" => Some(vec![(Target::GraphFocused, 0)]),
        "syntax-normal" => Some(vec![(Target::SyntaxNormal, 0)]),
        "syntax-comment" => Some(vec![(Target::SyntaxComment, 0)]),
        "syntax-function" => Some(vec![(Target::SyntaxFunction, 0)]),
        "syntax-important" => Some(vec![(Target::SyntaxImportant, 0)]),
        "syntax-keyword" => Some(vec![(Target::SyntaxKeyword, 0)]),
        "syntax-operator" => Some(vec![(Target::SyntaxOperator, 0)]),
        "syntax-property" => Some(vec![(Target::SyntaxProperty, 0)]),
        "syntax-punctuation" => Some(vec![(Target::SyntaxPunctuation, 0)]),
        "syntax-string" => Some(vec![(Target::SyntaxString, 0)]),
        "syntax-tag" => Some(vec![(Target::SyntaxTag, 0)]),
        "syntax-value" => Some(vec![(Target::SyntaxValue, 0)]),
        _ => None,
    };
    if let Some(mut targets) = native {
        let rank = if mode == Mode::Both { 20 } else { 30 };
        for entry in &mut targets {
            entry.1 = rank;
        }
        return Some((mode, targets));
    }
    let alias: Vec<Target> = match rest {
        "background-primary" => vec![Target::Background],
        "background-secondary" | "background-secondary-alt" => vec![Target::Sidebar],
        "text-normal" => vec![Target::Text],
        "text-muted" => vec![Target::Muted],
        "text-faint" => vec![Target::Muted, Target::Faint],
        "text-accent" | "link-color" | "interactive-accent" | "color-accent" => {
            vec![Target::Accent]
        }
        "text-error" => vec![Target::Error],
        "text-selection" => vec![Target::Selection],
        "caret-color" => vec![Target::Caret],
        "code-background" | "code-bg" => vec![Target::CodeBackground],
        "code-normal" => vec![Target::SyntaxNormal, Target::CodeText],
        "code-comment" => vec![Target::SyntaxComment],
        "code-function" => vec![Target::SyntaxFunction],
        "code-important" => vec![Target::SyntaxImportant],
        "code-keyword" => vec![Target::SyntaxKeyword],
        "code-operator" => vec![Target::SyntaxOperator],
        "code-property" => vec![Target::SyntaxProperty],
        "code-punctuation" => vec![Target::SyntaxPunctuation],
        "code-string" => vec![Target::SyntaxString],
        "code-tag" => vec![Target::SyntaxTag],
        "code-value" => vec![Target::SyntaxValue],
        "h1-color" => vec![Target::H1],
        "h2-color" => vec![Target::H2],
        "h3-color" => vec![Target::H3],
        "h4-color" => vec![Target::H4],
        "h5-color" => vec![Target::H5],
        "h6-color" => vec![Target::H6],
        "bold-color" | "text-bold" => vec![Target::Bold],
        "italic-color" | "text-italic" => vec![Target::Italic],
        "text-blockquote" => vec![Target::QuoteText],
        "text-code" => vec![Target::CodeText],
        "divider-color" => vec![Target::Border],
        "strikethrough-color" => vec![Target::Strikethrough],
        "text-highlight-bg" => vec![Target::Highlight],
        "blockquote-color" => vec![Target::QuoteText],
        "blockquote-background-color" => vec![Target::QuoteBackground],
        "blockquote-border-color" => vec![Target::QuoteBorder],
        "table-border-color" => vec![Target::TableBorder],
        "table-header-background" | "table-header-background-color" => {
            vec![Target::TableHeaderBackground]
        }
        "table-header-color" | "table-header-text-color" => vec![Target::TableHeaderText],
        "table-text-color" => vec![Target::TableText],
        "table-row-alt-background" | "table-row-alt-background-color" | "background-table-rows" => {
            vec![Target::TableRowAlt]
        }
        "table-row-background-hover"
        | "table-row-hover"
        | "table-row-hover-background"
        | "table-row-alt-background-hover" => vec![Target::TableRowHover],
        "table-header-background-hover" => vec![Target::TableHeaderHover],
        "graph-text" => vec![Target::GraphText],
        "graph-line" => vec![Target::GraphLine],
        "graph-node" => vec![Target::GraphNode],
        "graph-node-unresolved" => vec![Target::GraphUnresolved],
        "graph-node-tag" => vec![Target::GraphTag],
        "graph-node-attachment" => vec![Target::GraphAttachment],
        "graph-node-focused" => vec![Target::GraphFocused],
        "background-modifier-border"
        | "background-modifier-border-hover"
        | "background-modifier-border-focus" => vec![Target::Border],
        "background-modifier-hover" => vec![Target::Hover],
        "background-modifier-active-hover" => vec![Target::Pressed],
        "scrollbar-thumb-bg" | "scrollbar-active-thumb-bg" => vec![Target::ScrollHandle],
        "scrollbar-bg" => vec![Target::ScrollTrack],
        _ => return None,
    };
    Some((mode, alias.into_iter().map(|target| (target, 10)).collect()))
}

fn applies(scope: Scope, mode: Scope) -> bool {
    scope == Scope::Both || scope == mode
}

fn resolve_color(parsed: &Parsed, value: &str, mode: Scope) -> Option<Color32> {
    color_node(
        parsed,
        without_important(value),
        mode,
        &mut Vec::new(),
        0,
        &mut HashMap::new(),
    )
}

fn color_node(
    parsed: &Parsed,
    value: &str,
    mode: Scope,
    stack: &mut Vec<String>,
    depth: usize,
    memo: &mut HashMap<(String, Scope), String>,
) -> Option<Color32> {
    if depth >= 16 {
        return None;
    }
    let value = value.trim();
    if let Some(arguments) = function(value, "light-dark") {
        let parts = split_top_commas(arguments);
        if parts.len() != 2 {
            return None;
        }
        let pick = if mode == Scope::Dark { 1 } else { 0 };
        return color_node(parsed, parts[pick], mode, stack, depth + 1, memo);
    }
    let expanded = substitute_vars(parsed, value, mode, stack, depth, memo)?;
    literal_color(parsed, &expanded, mode, stack, depth, memo)
}

/// Replace every `var()` reference with its declared value, recursively.
/// Unresolved references fall back to `var()`'s own fallback; a reference
/// cycle fails only the value that contains it.
fn substitute_vars(
    parsed: &Parsed,
    text: &str,
    mode: Scope,
    stack: &mut Vec<String>,
    depth: usize,
    memo: &mut HashMap<(String, Scope), String>,
) -> Option<String> {
    if depth >= 16 {
        return None;
    }
    let mut output = String::with_capacity(text.len());
    let mut position = 0;
    while position < text.len() {
        if text
            .as_bytes()
            .get(position..position + 4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"var("))
        {
            let open = position + 3;
            let close = paren_close(text, open)?;
            let inner = &text[open + 1..close];
            let (name, fallback) = split_var(inner)?;
            let name = name.trim().to_ascii_lowercase();
            if !name.starts_with("--") || name.chars().any(char::is_whitespace) {
                return None;
            }
            let key = (name.clone(), mode);
            let replacement = if stack.iter().any(|entry| entry == &name) {
                None
            } else if let Some(cached) = memo.get(&key) {
                Some(cached.clone())
            } else if let Some(declaration) = parsed.declaration_for(&name, mode) {
                stack.push(name.clone());
                let resolved =
                    substitute_vars(parsed, &declaration.value, mode, stack, depth + 1, memo);
                stack.pop();
                if let Some(resolved) = &resolved {
                    memo.insert(key, resolved.clone());
                }
                resolved
            } else {
                None
            };
            let replacement = match replacement {
                Some(resolved) => Some(resolved),
                None => fallback.and_then(|fallback| {
                    substitute_vars(parsed, fallback, mode, stack, depth + 1, memo)
                }),
            };
            let replacement = replacement?;
            let replacement = replacement.trim();
            if output.len() + replacement.len() > EXPANSION_LIMIT {
                return None;
            }
            output.push_str(replacement);
            position = close + 1;
        } else {
            let character = text[position..].chars().next()?;
            if output.len() + character.len_utf8() > EXPANSION_LIMIT {
                return None;
            }
            output.push(character);
            position += character.len_utf8();
        }
    }
    Some(output)
}

fn paren_close(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    for (index, byte) in text.bytes().enumerate().skip(open) {
        if scan_quote(byte, &mut quote, &mut escaped) {
            continue;
        }
        match byte {
            b'(' => depth += 1,
            b')' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// Split `var()`'s inner text at its first top-level comma: the name on the
/// left, the whole fallback expression on the right.
fn split_var(inner: &str) -> Option<(&str, Option<&str>)> {
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    for (index, byte) in inner.bytes().enumerate() {
        if scan_quote(byte, &mut quote, &mut escaped) {
            continue;
        }
        match byte {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                let name = inner[..index].trim();
                let fallback = inner[index + 1..].trim();
                return (!name.is_empty() && !fallback.is_empty())
                    .then_some((name, Some(fallback)))
                    .or(Some((name, None)));
            }
            _ => {}
        }
    }
    let name = inner.trim();
    (!name.is_empty()).then_some((name, None))
}

/// Split on commas at paren depth zero, outside strings.
fn split_top_commas(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut start = 0;
    for (index, byte) in text.bytes().enumerate() {
        if scan_quote(byte, &mut quote, &mut escaped) {
            continue;
        }
        match byte {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                parts.push(text[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    parts.push(text[start..].trim());
    parts
}

/// `name(args)` matcher: returns the argument text when `value` is exactly one
/// call of `name`.
fn function<'a>(value: &'a str, name: &str) -> Option<&'a str> {
    let value = value.trim();
    let arguments = value
        .get(name.len()..)?
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'));
    if value
        .get(..name.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(name))
    {
        arguments
    } else {
        None
    }
}

fn literal_color(
    parsed: &Parsed,
    value: &str,
    mode: Scope,
    stack: &mut Vec<String>,
    depth: usize,
    memo: &mut HashMap<(String, Scope), String>,
) -> Option<Color32> {
    let value = value.trim();
    if value.eq_ignore_ascii_case("transparent") {
        return Some(Color32::TRANSPARENT);
    }
    if let Some(hex) = value.strip_prefix('#') {
        return hex_color(hex);
    }
    if let Some(rgb) = named_color(value) {
        return Some(Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    }
    let open = value.find('(')?;
    if !value.ends_with(')') {
        return None;
    }
    let name = value[..open].trim().to_ascii_lowercase();
    let arguments = &value[open + 1..value.len() - 1];
    match name.as_str() {
        "rgb" | "rgba" => rgb_color(arguments),
        "hsl" | "hsla" => hsl_color(arguments),
        "oklch" => oklch_color(arguments),
        "light-dark" => {
            let parts = split_top_commas(arguments);
            if parts.len() != 2 {
                return None;
            }
            let pick = if mode == Scope::Dark { 1 } else { 0 };
            color_node(parsed, parts[pick], mode, stack, depth + 1, memo)
        }
        "color-mix" => color_mix(parsed, arguments, mode, stack, depth, memo),
        _ => None,
    }
}

fn hex_color(hex: &str) -> Option<Color32> {
    if !hex.is_ascii() || !matches!(hex.len(), 3 | 4 | 6 | 8) {
        return None;
    }
    let mut rgba = [0u8; 4];
    if hex.len() <= 4 {
        for (index, digit) in hex.chars().enumerate() {
            rgba[index] = digit.to_digit(16)? as u8 * 17;
        }
        if hex.len() == 3 {
            rgba[3] = 255;
        }
    } else {
        for (index, pair) in hex.as_bytes().chunks_exact(2).enumerate() {
            rgba[index] = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
        }
        if hex.len() == 6 {
            rgba[3] = 255;
        }
    }
    Some(Color32::from_rgba_unmultiplied(
        rgba[0], rgba[1], rgba[2], rgba[3],
    ))
}

/// Split color channels: comma-separated legacy syntax, or modern space
/// separated channels with an optional `/alpha`.
fn channels(arguments: &str) -> Option<(Vec<&str>, Option<&str>)> {
    if arguments.contains(',') {
        let parts: Vec<&str> = split_top_commas(arguments);
        return match parts.len() {
            3 => Some((parts, None)),
            4 => Some((parts[..3].to_vec(), Some(parts[3]))),
            _ => None,
        };
    }
    let slash = arguments
        .bytes()
        .enumerate()
        .scan(0usize, |depth, (index, byte)| {
            match byte {
                b'(' => *depth += 1,
                b')' => *depth = depth.saturating_sub(1),
                _ => {}
            }
            Some((index, byte, *depth))
        })
        .find(|&(_, byte, depth)| byte == b'/' && depth == 0)
        .map(|(index, _, _)| index);
    let (channels, alpha) = match slash {
        Some(index) => (&arguments[..index], Some(arguments[index + 1..].trim())),
        None => (arguments, None),
    };
    let channels: Vec<&str> = split_top_whitespace(channels);
    (channels.len() == 3).then_some((channels, alpha))
}

/// Split on whitespace at paren depth zero so `calc()` stays in one channel.
fn split_top_whitespace(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut start: Option<usize> = None;
    for (index, byte) in text.bytes().enumerate() {
        if scan_quote(byte, &mut quote, &mut escaped) {
            if start.is_none() {
                start = Some(index);
            }
            continue;
        }
        match byte {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth = depth.saturating_sub(1),
            b if b.is_ascii_whitespace() && depth == 0 => {
                if let Some(from) = start.take() {
                    parts.push(&text[from..index]);
                }
            }
            _ => {
                if start.is_none() {
                    start = Some(index);
                }
            }
        }
    }
    if let Some(from) = start {
        parts.push(&text[from..]);
    }
    parts
}

fn rgb_color(arguments: &str) -> Option<Color32> {
    let (parts, alpha) = channels(arguments)?;
    let alpha = match alpha {
        Some(alpha) => alpha_channel(alpha)?,
        None => 255,
    };
    Some(Color32::from_rgba_unmultiplied(
        rgb_channel(parts[0])?,
        rgb_channel(parts[1])?,
        rgb_channel(parts[2])?,
        alpha,
    ))
}

fn hsl_color(arguments: &str) -> Option<Color32> {
    let (parts, alpha) = channels(arguments)?;
    let hue = hue_channel(parts[0])?;
    let saturation = percent_channel(parts[1])?;
    let lightness = percent_channel(parts[2])?;
    let alpha = match alpha {
        Some(alpha) => alpha_channel(alpha)?,
        None => 255,
    };
    Some(hsl_to_color(hue, saturation, lightness, alpha))
}

fn hsl_to_color(hue: f64, saturation: f64, lightness: f64, alpha: u8) -> Color32 {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let segment = hue.rem_euclid(360.0) / 60.0;
    let x = chroma * (1.0 - ((segment % 2.0) - 1.0).abs());
    let (red, green, blue) = if segment < 1.0 {
        (chroma, x, 0.0)
    } else if segment < 2.0 {
        (x, chroma, 0.0)
    } else if segment < 3.0 {
        (0.0, chroma, x)
    } else if segment < 4.0 {
        (0.0, x, chroma)
    } else if segment < 5.0 {
        (x, 0.0, chroma)
    } else {
        (chroma, 0.0, x)
    };
    let offset = lightness - chroma / 2.0;
    Color32::from_rgba_unmultiplied(
        ((red + offset) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((green + offset) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((blue + offset) * 255.0).round().clamp(0.0, 255.0) as u8,
        alpha,
    )
}

fn oklch_color(arguments: &str) -> Option<Color32> {
    let (parts, alpha) = channels(arguments)?;
    let lightness = match eval_expr(parts[0])? {
        (value, Unit::Percent) => value / 100.0,
        (value, Unit::None) => value,
        _ => return None,
    };
    let chroma = match eval_expr(parts[1])? {
        (value, Unit::Percent) => value / 100.0 * 0.4,
        (value, Unit::None) => value,
        _ => return None,
    };
    let hue = hue_channel(parts[2])?.to_radians();
    let alpha = match alpha {
        Some(alpha) => alpha_channel(alpha)?,
        None => 255,
    };
    let (a, b) = (chroma * hue.cos(), chroma * hue.sin());
    Some(oklab_to_color(lightness, a, b, alpha))
}

fn oklab_to_color(lightness: f64, a: f64, b: f64, alpha: u8) -> Color32 {
    let l = (lightness + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let m = (lightness - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let s = (lightness - 0.089_484_177_5 * a - 1.291_485_548_0 * b).powi(3);
    let red = 4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s;
    let green = -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s;
    let blue = -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s;
    let encode = |linear: f64| -> u8 {
        let gamma = if linear <= 0.0 {
            0.0
        } else {
            linear.powf(1.0 / 2.4) * 1.055 - 0.055
        };
        (gamma.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    Color32::from_rgba_unmultiplied(encode(red), encode(green), encode(blue), alpha)
}

fn color_to_oklch(color: Color32) -> (f64, f64, f64) {
    let (l, a, b) = color_to_oklab(color);
    (l, (a * a + b * b).sqrt(), b.atan2(a).to_degrees())
}

fn color_to_oklab(color: Color32) -> (f64, f64, f64) {
    let decode = |value: u8| -> f64 {
        let gamma = f64::from(value) / 255.0;
        if gamma <= 0.04045 {
            gamma / 12.92
        } else {
            ((gamma + 0.055) / 1.055).powf(2.4)
        }
    };
    let [red, green, blue, _] = color.to_srgba_unmultiplied();
    let (red, green, blue) = (decode(red), decode(green), decode(blue));
    let l = (0.412_221_470_8 * red + 0.536_332_536_3 * green + 0.051_445_992_9 * blue).cbrt();
    let m = (0.211_903_498_2 * red + 0.680_699_545_1 * green + 0.107_396_956_6 * blue).cbrt();
    let s = (0.088_302_461_9 * red + 0.281_718_837_6 * green + 0.629_978_700_5 * blue).cbrt();
    (
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    )
}

/// `color-mix(in <space>, <color> [<pct>], <color> [<pct>])` in srgb,
/// srgb-linear or oklch.
fn color_mix(
    parsed: &Parsed,
    arguments: &str,
    mode: Scope,
    stack: &mut Vec<String>,
    depth: usize,
    memo: &mut HashMap<(String, Scope), String>,
) -> Option<Color32> {
    let parts = split_top_commas(arguments);
    if parts.len() != 3 {
        return None;
    }
    let space = parts[0]
        .trim()
        .strip_prefix("in")?
        .trim()
        .to_ascii_lowercase();
    let (first, second) = (parts[1], parts[2]);
    let (first, first_weight) = mix_part(first)?;
    let (second, second_weight) = mix_part(second)?;
    let first = color_node(parsed, first, mode, stack, depth + 1, memo)?;
    let second = color_node(parsed, second, mode, stack, depth + 1, memo)?;
    let (first_weight, second_weight) = match (first_weight, second_weight) {
        (None, None) => (0.5, 0.5),
        (Some(a), None) => (a, 1.0 - a),
        (None, Some(b)) => (1.0 - b, b),
        (Some(a), Some(b)) => (a, b),
    };
    // CSS: channels use the weights normalized to their sum; when the sum is
    // under 1 the result's alpha is scaled by the sum (the "alpha multiplier").
    let total = first_weight + second_weight;
    if total <= 0.0 {
        return None;
    }
    let (a, b) = (first_weight / total, second_weight / total);
    let mix = |x: u8, y: u8| (f64::from(x) * a + f64::from(y) * b).round() as u8;
    let alpha = (f64::from(first.a()) * a + f64::from(second.a()) * b) * total.min(1.0);
    let alpha = alpha.round().clamp(0.0, 255.0) as u8;
    let [first_red, first_green, first_blue, _] = first.to_srgba_unmultiplied();
    let [second_red, second_green, second_blue, _] = second.to_srgba_unmultiplied();
    Some(match space.as_str() {
        "srgb" => Color32::from_rgba_unmultiplied(
            mix(first_red, second_red),
            mix(first_green, second_green),
            mix(first_blue, second_blue),
            alpha,
        ),
        "srgb-linear" => {
            let decode = |v: u8| {
                let g = f64::from(v) / 255.0;
                if g <= 0.04045 {
                    g / 12.92
                } else {
                    ((g + 0.055) / 1.055).powf(2.4)
                }
            };
            let encode = |l: f64| {
                let g = if l <= 0.0 {
                    0.0
                } else {
                    l.powf(1.0 / 2.4) * 1.055 - 0.055
                };
                (g.clamp(0.0, 1.0) * 255.0).round() as u8
            };
            let mix_linear = |x: u8, y: u8| encode(decode(x) * a + decode(y) * b);
            Color32::from_rgba_unmultiplied(
                mix_linear(first_red, second_red),
                mix_linear(first_green, second_green),
                mix_linear(first_blue, second_blue),
                alpha,
            )
        }
        "oklch" => {
            // color-mix interpolates oklch in polar form (L, C, H) with the
            // default shorter-arc hue, not in Cartesian oklab.
            let (l1, c1, h1) = color_to_oklch(first);
            let (l2, c2, h2) = color_to_oklch(second);
            let mut h1 = h1;
            let mut h2 = h2;
            if (h2 - h1).abs() > 180.0 {
                if h1 < h2 {
                    h1 += 360.0;
                } else {
                    h2 += 360.0;
                }
            }
            let (l, c, h) = (l1 * a + l2 * b, c1 * a + c2 * b, h1 * a + h2 * b);
            let radians = h.to_radians();
            oklab_to_color(l, c * radians.cos(), c * radians.sin(), alpha)
        }
        _ => return None,
    })
}

/// Split a `color-mix` operand into its color text and optional percentage.
fn mix_part(part: &str) -> Option<(&str, Option<f64>)> {
    let mut split_at = None;
    let mut depth = 0usize;
    for (index, byte) in part.bytes().enumerate() {
        match byte {
            b'(' => depth += 1,
            b')' => depth = depth.saturating_sub(1),
            b if b.is_ascii_whitespace() && depth == 0 => {
                let tail = part[index..].trim_start();
                if tail.ends_with('%') {
                    split_at = Some(index);
                }
            }
            _ => {}
        }
    }
    match split_at {
        Some(index) => {
            let weight = percent_channel(part[index..].trim());
            weight.map(|weight| (part[..index].trim(), Some(weight)))
        }
        None => Some((part.trim(), None)),
    }
}

/// A number together with the unit it was written in, so channel parsers can
/// require `%` or an angle unit. `calc()` folds to the same pair.
#[derive(Clone, Copy, PartialEq)]
enum Unit {
    None,
    Percent,
    Deg,
    Rad,
    Turn,
    Grad,
}

fn eval_expr(text: &str) -> Option<(f64, Unit)> {
    let mut cursor = ExprCursor {
        bytes: text.as_bytes(),
        position: 0,
    };
    // Bound recursive descent through nested calc(), parentheses and unary signs.
    let value = cursor.expr(32)?;
    cursor.skip_whitespace();
    (cursor.position == text.len() && value.0.is_finite()).then_some(value)
}

struct ExprCursor<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl ExprCursor<'_> {
    fn skip_whitespace(&mut self) {
        while self
            .bytes
            .get(self.position)
            .is_some_and(|byte| byte.is_ascii_whitespace())
        {
            self.position += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn expr(&mut self, remaining: u8) -> Option<(f64, Unit)> {
        let mut left = self.term(remaining)?;
        loop {
            self.skip_whitespace();
            let operator = self.peek();
            if !matches!(operator, Some(b'+') | Some(b'-')) {
                return Some(left);
            }
            self.position += 1;
            let right = self.term(remaining)?;
            let unit = if left.1 == right.1 || right.1 == Unit::None {
                left.1
            } else if left.1 == Unit::None {
                right.1
            } else {
                return None;
            };
            left = (
                if operator == Some(b'-') {
                    left.0 - right.0
                } else {
                    left.0 + right.0
                },
                unit,
            );
        }
    }

    fn term(&mut self, remaining: u8) -> Option<(f64, Unit)> {
        let mut left = self.factor(remaining)?;
        loop {
            self.skip_whitespace();
            let operator = self.peek();
            if !matches!(operator, Some(b'*') | Some(b'/')) {
                return Some(left);
            }
            self.position += 1;
            let right = self.factor(remaining)?;
            left = if operator == Some(b'*') {
                let unit = match (left.1, right.1) {
                    (Unit::None, unit) | (unit, Unit::None) => unit,
                    _ => return None,
                };
                (left.0 * right.0, unit)
            } else {
                if right.1 != Unit::None || right.0 == 0.0 {
                    return None;
                }
                (left.0 / right.0, left.1)
            };
        }
    }

    fn factor(&mut self, remaining: u8) -> Option<(f64, Unit)> {
        let remaining = remaining.checked_sub(1)?;
        self.skip_whitespace();
        match self.peek()? {
            b'-' => {
                self.position += 1;
                let (value, unit) = self.factor(remaining)?;
                Some((-value, unit))
            }
            b'+' => {
                self.position += 1;
                self.factor(remaining)
            }
            b'(' => {
                self.position += 1;
                let value = self.expr(remaining)?;
                self.skip_whitespace();
                (self.peek() == Some(b')')).then_some(())?;
                self.position += 1;
                Some(value)
            }
            b'c' | b'C'
                if self.bytes[self.position..].len() >= 5
                    && self.bytes[self.position..self.position + 5]
                        .eq_ignore_ascii_case(b"calc(") =>
            {
                self.position += 5;
                let value = self.expr(remaining)?;
                self.skip_whitespace();
                (self.peek() == Some(b')')).then_some(())?;
                self.position += 1;
                Some(value)
            }
            _ => self.number(),
        }
    }

    fn number(&mut self) -> Option<(f64, Unit)> {
        let start = self.position;
        while self
            .peek()
            .is_some_and(|byte| byte.is_ascii_digit() || byte == b'.')
        {
            self.position += 1;
        }
        if self.position == start {
            return None;
        }
        if matches!(self.peek(), Some(b'e') | Some(b'E')) {
            let exponent = self.position;
            self.position += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.position += 1;
            }
            let digits = self.position;
            while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                self.position += 1;
            }
            if self.position == digits {
                self.position = exponent;
            }
        }
        let value: f64 = std::str::from_utf8(&self.bytes[start..self.position])
            .ok()?
            .parse()
            .ok()?;
        let unit = if self.peek() == Some(b'%') {
            self.position += 1;
            Unit::Percent
        } else {
            let unit_start = self.position;
            while self.peek().is_some_and(|byte| byte.is_ascii_alphabetic()) {
                self.position += 1;
            }
            match std::str::from_utf8(&self.bytes[unit_start..self.position])
                .ok()?
                .to_ascii_lowercase()
                .as_str()
            {
                "" => Unit::None,
                "deg" => Unit::Deg,
                "rad" => Unit::Rad,
                "turn" => Unit::Turn,
                "grad" => Unit::Grad,
                _ => return None,
            }
        };
        value.is_finite().then_some((value, unit))
    }
}

fn clamp_channel(value: f64, max: f64) -> u8 {
    (value.clamp(0.0, max) / max * 255.0).round() as u8
}

fn rgb_channel(text: &str) -> Option<u8> {
    match eval_expr(text)? {
        (value, Unit::Percent) => Some(clamp_channel(value, 100.0)),
        (value, Unit::None) => Some(clamp_channel(value, 255.0)),
        _ => None,
    }
}

fn alpha_channel(text: &str) -> Option<u8> {
    match eval_expr(text)? {
        (value, Unit::Percent) => Some(clamp_channel(value, 100.0)),
        (value, Unit::None) => Some(clamp_channel(value, 1.0)),
        _ => None,
    }
}

fn percent_channel(text: &str) -> Option<f64> {
    match eval_expr(text)? {
        (value, Unit::Percent) => Some(value.clamp(0.0, 100.0) / 100.0),
        _ => None,
    }
}

fn hue_channel(text: &str) -> Option<f64> {
    match eval_expr(text)? {
        (value, Unit::None | Unit::Deg) => Some(value),
        (value, Unit::Rad) => Some(value.to_degrees()),
        (value, Unit::Turn) => Some(value * 360.0),
        (value, Unit::Grad) => Some(value * 0.9),
        _ => None,
    }
}

fn rule_scope(selector: &str) -> Option<Scope> {
    let mut light = false;
    let mut dark = false;
    let mut unscoped = false;
    let mut any = false;
    for part in split_top_commas(selector) {
        let Some(subject) = subject_compound(part) else {
            continue;
        };
        let (qualified, _, _) = classify_compound(subject);
        if !qualified {
            continue;
        }
        // An ancestor compound can narrow the scope; the subject decides
        // whether the rule targets a theme root at all. A selector that
        // requires both appearances at once can never match Rustidian.
        let flags = theme_flags(part);
        if flags.0 && flags.1 {
            continue;
        }
        any = true;
        if flags.0 || flags.1 {
            light |= flags.0;
            dark |= flags.1;
        } else {
            unscoped = true;
        }
    }
    if !any {
        return None;
    }
    if unscoped || (light && dark) {
        return Some(Scope::Both);
    }
    Some(match (light, dark) {
        (true, false) => Scope::Light,
        (false, true) => Scope::Dark,
        _ => Scope::Both,
    })
}

/// The subject compound of one complex selector: everything after the last
/// top-level combinator.
fn subject_compound(part: &str) -> Option<&str> {
    let bytes = part.as_bytes();
    let mut depth = 0usize;
    let mut parens = 0usize;
    let mut start = 0;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'[' => depth += 1,
            b']' => depth = depth.saturating_sub(1),
            b'(' => parens += 1,
            b')' => parens = parens.saturating_sub(1),
            b'>' | b'+' | b'~' if depth == 0 && parens == 0 => start = index + 1,
            b if b.is_ascii_whitespace() && depth == 0 && parens == 0 => start = index + 1,
            _ => {}
        }
        index += 1;
    }
    let subject = part[start..].trim();
    (!subject.is_empty()).then_some(subject)
}

/// Read one compound selector: `(qualifies, is_light, is_dark)`.
/// A compound qualifies when every simple selector in it is a theme marker:
/// `html`, `body` or `*` element, the `:root` pseudo-class, an exact
/// `theme-light`/`theme-dark` class, or a `data-theme` attribute whose value
/// is exactly `light` or `dark`. Any other class, id, attribute or
/// pseudo-class means the rule only applies under a condition Rustidian
/// cannot verify (for example `.theme-dark.minimal-dark-black`, which holds
/// only while that Minimal variant is active), so the rule is skipped.
fn classify_compound(compound: &str) -> (bool, bool, bool) {
    let bytes = compound.as_bytes();
    let mut marker = false;
    let mut extra = false;
    let mut light = false;
    let mut dark = false;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'.' | b'#' => {
                let mark = bytes[index];
                index += 1;
                let start = index;
                while index < bytes.len() && is_ident(bytes[index]) {
                    index += 1;
                }
                if mark == b'.' {
                    match &compound[start..index] {
                        "theme-light" => {
                            light = true;
                            marker = true;
                        }
                        "theme-dark" => {
                            dark = true;
                            marker = true;
                        }
                        _ => extra = true,
                    }
                } else {
                    extra = true;
                }
            }
            b':' => {
                index += 1;
                if index < bytes.len() && bytes[index] == b':' {
                    index += 1;
                }
                let start = index;
                while index < bytes.len() && is_ident(bytes[index]) {
                    index += 1;
                }
                if compound[start..index].eq_ignore_ascii_case("root") {
                    marker = true;
                } else {
                    extra = true;
                }
                if index < bytes.len()
                    && bytes[index] == b'('
                    && let Some(close) = paren_close(compound, index)
                {
                    index = close + 1;
                }
            }
            b'[' => {
                let Some(end) = compound[index..].find(']') else {
                    break;
                };
                let inner = &compound[index + 1..index + end];
                let mut matched = false;
                if let Some((name, value)) = inner.split_once('=')
                    && name.trim().eq_ignore_ascii_case("data-theme")
                {
                    let value = value
                        .trim()
                        .trim_matches('"')
                        .trim_matches('\'')
                        .to_ascii_lowercase();
                    match value.as_str() {
                        "light" => {
                            light = true;
                            marker = true;
                            matched = true;
                        }
                        "dark" => {
                            dark = true;
                            marker = true;
                            matched = true;
                        }
                        _ => {}
                    }
                }
                if !matched {
                    extra = true;
                }
                index += end + 1;
            }
            b'*' => {
                marker = true;
                index += 1;
            }
            b if b.is_ascii_alphabetic() => {
                let start = index;
                while index < bytes.len() && is_ident(bytes[index]) {
                    index += 1;
                }
                if matches!(&compound[start..index], "html" | "body") {
                    marker = true;
                } else {
                    extra = true;
                }
            }
            b')' | b']' => {
                extra = true;
                index += 1;
            }
            _ => index += 1,
        }
    }
    if light && dark {
        extra = true;
    }
    (marker && !extra, light, dark)
}

fn is_ident(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')
}

/// Theme flags from every compound in a selector part, so an ancestor like
/// `.theme-dark .x` still narrows the scope of a root-ish subject.
fn theme_flags(part: &str) -> (bool, bool) {
    let bytes = part.as_bytes();
    let mut light = false;
    let mut dark = false;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'.' => {
                index += 1;
                let start = index;
                while index < bytes.len() && is_ident(bytes[index]) {
                    index += 1;
                }
                match &part[start..index] {
                    "theme-light" => light = true,
                    "theme-dark" => dark = true,
                    _ => {}
                }
            }
            b'[' => {
                let Some(end) = part[index..].find(']') else {
                    break;
                };
                let inner = &part[index + 1..index + end];
                if let Some((name, value)) = inner.split_once('=')
                    && name.trim().eq_ignore_ascii_case("data-theme")
                {
                    let value = value
                        .trim()
                        .trim_matches('"')
                        .trim_matches('\'')
                        .to_ascii_lowercase();
                    match value.as_str() {
                        "light" => light = true,
                        "dark" => dark = true,
                        _ => {}
                    }
                }
                index += end + 1;
            }
            b'(' => {
                // Pseudo-class arguments such as :not(.theme-dark) describe
                // what the selector excludes, not its scope.
                if let Some(close) = paren_close(part, index) {
                    index = close + 1;
                    continue;
                }
                index += 1;
            }
            _ => index += 1,
        }
    }
    (light, dark)
}

fn media_scope(media: &str) -> Option<Scope> {
    let queries = media.trim().strip_prefix("@media")?.trim();
    let mut result: Option<Scope> = None;
    for query in split_top_commas(queries) {
        let compact: String = query.split_whitespace().collect();
        let mut rest = compact.as_str();
        let mut inverted = false;
        if let Some(after) = rest.strip_prefix("not") {
            inverted = true;
            rest = after;
        }
        if let Some(after) = rest.strip_prefix("only") {
            rest = after;
        }
        for prefix in ["screenand", "alland"] {
            if let Some(after) = rest.strip_prefix(prefix) {
                rest = after;
                break;
            }
        }
        let scope = if rest == "(prefers-color-scheme:light)" {
            Scope::Light
        } else if rest == "(prefers-color-scheme:dark)" {
            Scope::Dark
        } else {
            return None;
        };
        let scope = match (scope, inverted) {
            (Scope::Light, true) => Scope::Dark,
            (Scope::Dark, true) => Scope::Light,
            (scope, _) => scope,
        };
        result = Some(match (result, scope) {
            (None, scope) => scope,
            (Some(Scope::Both), _) | (_, Scope::Both) => Scope::Both,
            (Some(left), right) if left == right => left,
            _ => Scope::Both,
        });
    }
    result
}

fn narrow(outer: Scope, inner: Scope) -> Option<Scope> {
    match (outer, inner) {
        (Scope::Both, scope) | (scope, Scope::Both) => Some(scope),
        (left, right) if left == right => Some(left),
        _ => None,
    }
}

fn skip_separators(input: &str, mut position: usize) -> usize {
    while let Some(character) = input[position..].chars().next() {
        if !character.is_whitespace() && character != ';' {
            break;
        }
        position += character.len_utf8();
    }
    position
}

/// Find a byte outside strings and parenthesized/bracketed text. CSS parsing
/// here only needs ASCII tokens; multi-byte characters simply never match.
fn find_outside(text: &str, wanted: u8) -> Option<usize> {
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut depth = 0usize;
    for (index, byte) in text.bytes().enumerate() {
        if scan_quote(byte, &mut quote, &mut escaped) {
            continue;
        }
        match byte {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth = depth.saturating_sub(1),
            _ if byte == wanted && depth == 0 => return Some(index),
            _ => {}
        }
    }
    None
}

/// Match braces without letting quoted SVG/data URIs, strings or attribute
/// values contribute fake opening and closing braces.
fn matching_brace(input: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    for (index, byte) in input.bytes().enumerate().skip(open) {
        if scan_quote(byte, &mut quote, &mut escaped) {
            continue;
        }
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
    }
    None
}

/// Remove comments without treating `/*` inside a quoted string as markup.
fn strip_comments(css: &str) -> String {
    let bytes = css.as_bytes();
    let mut output = String::with_capacity(css.len());
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let mut index = 0;
    let mut copied = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if scan_quote(byte, &mut quote, &mut escaped) {
            index += 1;
            continue;
        }
        if byte == b'/' && bytes.get(index + 1) == Some(&b'*') {
            output.push_str(&css[copied..index]);
            index += 2;
            while index + 1 < bytes.len() && !(bytes[index] == b'*' && bytes[index + 1] == b'/') {
                index += 1;
            }
            index = (index + 2).min(bytes.len());
            copied = index;
            output.push(' ');
            continue;
        }
        index += 1;
    }
    output.push_str(&css[copied..]);
    output
}

fn without_important(value: &str) -> &str {
    const IMPORTANT: &str = "important";
    let value = value.trim();
    let start = value.len().saturating_sub(IMPORTANT.len());
    if value.len() >= IMPORTANT.len()
        && value
            .get(start..)
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(IMPORTANT))
    {
        let before = value[..start].trim_end();
        if let Some(color) = before.strip_suffix('!') {
            return color.trim_end();
        }
    }
    value
}

/// The full CSS named-color keyword table, including `rebeccapurple` and the
/// `grey`/`gray` spellings. `transparent` is handled separately because it
/// carries alpha.
#[allow(clippy::too_many_lines)]
fn named_color(name: &str) -> Option<[u8; 3]> {
    let name = name.trim().to_ascii_lowercase();
    Some(match name.as_str() {
        "aliceblue" => [240, 248, 255],
        "antiquewhite" => [250, 235, 215],
        "aqua" | "cyan" => [0, 255, 255],
        "aquamarine" => [127, 255, 212],
        "azure" => [240, 255, 255],
        "beige" => [245, 245, 220],
        "bisque" => [255, 228, 196],
        "black" => [0, 0, 0],
        "blanchedalmond" => [255, 235, 205],
        "blue" => [0, 0, 255],
        "blueviolet" => [138, 43, 226],
        "brown" => [165, 42, 42],
        "burlywood" => [222, 184, 135],
        "cadetblue" => [95, 158, 160],
        "chartreuse" => [127, 255, 0],
        "chocolate" => [210, 105, 30],
        "coral" => [255, 127, 80],
        "cornflowerblue" => [100, 149, 237],
        "cornsilk" => [255, 248, 220],
        "crimson" => [220, 20, 60],
        "darkblue" => [0, 0, 139],
        "darkcyan" => [0, 139, 139],
        "darkgoldenrod" => [184, 134, 11],
        "darkgray" | "darkgrey" => [169, 169, 169],
        "darkgreen" => [0, 100, 0],
        "darkkhaki" => [189, 183, 107],
        "darkmagenta" => [139, 0, 139],
        "darkolivegreen" => [85, 107, 47],
        "darkorange" => [255, 140, 0],
        "darkorchid" => [153, 50, 204],
        "darkred" => [139, 0, 0],
        "darksalmon" => [233, 150, 122],
        "darkseagreen" => [143, 188, 143],
        "darkslateblue" => [72, 61, 139],
        "darkslategray" | "darkslategrey" => [47, 79, 79],
        "darkturquoise" => [0, 206, 209],
        "darkviolet" => [148, 0, 211],
        "deeppink" => [255, 20, 147],
        "deepskyblue" => [0, 191, 255],
        "dimgray" | "dimgrey" => [105, 105, 105],
        "dodgerblue" => [30, 144, 255],
        "firebrick" => [178, 34, 34],
        "floralwhite" => [255, 250, 240],
        "forestgreen" => [34, 139, 34],
        "fuchsia" | "magenta" => [255, 0, 255],
        "gainsboro" => [220, 220, 220],
        "ghostwhite" => [248, 248, 255],
        "gold" => [255, 215, 0],
        "goldenrod" => [218, 165, 32],
        "gray" | "grey" => [128, 128, 128],
        "green" => [0, 128, 0],
        "greenyellow" => [173, 255, 47],
        "honeydew" => [240, 255, 240],
        "hotpink" => [255, 105, 180],
        "indianred" => [205, 92, 92],
        "indigo" => [75, 0, 130],
        "ivory" => [255, 255, 240],
        "khaki" => [240, 230, 140],
        "lavender" => [230, 230, 250],
        "lavenderblush" => [255, 240, 245],
        "lawngreen" => [124, 252, 0],
        "lemonchiffon" => [255, 250, 205],
        "lightblue" => [173, 216, 230],
        "lightcoral" => [240, 128, 128],
        "lightcyan" => [224, 255, 255],
        "lightgoldenrodyellow" => [250, 250, 210],
        "lightgray" | "lightgrey" => [211, 211, 211],
        "lightgreen" => [144, 238, 144],
        "lightpink" => [255, 182, 193],
        "lightsalmon" => [255, 160, 122],
        "lightseagreen" => [32, 178, 170],
        "lightskyblue" => [135, 206, 250],
        "lightslategray" | "lightslategrey" => [119, 136, 153],
        "lightsteelblue" => [176, 196, 222],
        "lightyellow" => [255, 255, 224],
        "lime" => [0, 255, 0],
        "limegreen" => [50, 205, 50],
        "linen" => [250, 240, 230],
        "maroon" => [128, 0, 0],
        "mediumaquamarine" => [102, 205, 170],
        "mediumblue" => [0, 0, 205],
        "mediumorchid" => [186, 85, 211],
        "mediumpurple" => [147, 112, 219],
        "mediumseagreen" => [60, 179, 113],
        "mediumslateblue" => [123, 104, 238],
        "mediumspringgreen" => [0, 250, 154],
        "mediumturquoise" => [72, 209, 204],
        "mediumvioletred" => [199, 21, 133],
        "midnightblue" => [25, 25, 112],
        "mintcream" => [245, 255, 250],
        "mistyrose" => [255, 228, 225],
        "moccasin" => [255, 228, 181],
        "navajowhite" => [255, 222, 173],
        "navy" => [0, 0, 128],
        "oldlace" => [253, 245, 230],
        "olive" => [128, 128, 0],
        "olivedrab" => [107, 142, 35],
        "orange" => [255, 165, 0],
        "orangered" => [255, 69, 0],
        "orchid" => [218, 112, 214],
        "palegoldenrod" => [238, 232, 170],
        "palegreen" => [152, 251, 152],
        "paleturquoise" => [175, 238, 238],
        "palevioletred" => [219, 112, 147],
        "papayawhip" => [255, 239, 213],
        "peachpuff" => [255, 218, 185],
        "peru" => [205, 133, 63],
        "pink" => [255, 192, 203],
        "plum" => [221, 160, 221],
        "powderblue" => [176, 224, 230],
        "purple" => [128, 0, 128],
        "rebeccapurple" => [102, 51, 153],
        "red" => [255, 0, 0],
        "rosybrown" => [188, 143, 143],
        "royalblue" => [65, 105, 225],
        "saddlebrown" => [139, 69, 19],
        "salmon" => [250, 128, 114],
        "sandybrown" => [244, 164, 96],
        "seagreen" => [46, 139, 87],
        "seashell" => [255, 245, 238],
        "sienna" => [160, 82, 45],
        "silver" => [192, 192, 192],
        "skyblue" => [135, 206, 235],
        "slateblue" => [106, 90, 205],
        "slategray" | "slategrey" => [112, 128, 144],
        "snow" => [255, 250, 250],
        "springgreen" => [0, 255, 127],
        "steelblue" => [70, 130, 180],
        "tan" => [210, 180, 140],
        "teal" => [0, 128, 128],
        "thistle" => [216, 191, 216],
        "tomato" => [255, 99, 71],
        "turquoise" => [64, 224, 208],
        "violet" => [238, 130, 238],
        "wheat" => [245, 222, 179],
        "white" => [255, 255, 255],
        "whitesmoke" => [245, 245, 245],
        "yellow" => [255, 255, 0],
        "yellowgreen" => [154, 205, 50],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(color: Color32) -> [u8; 3] {
        let rgba = color.to_srgba_unmultiplied();
        [rgba[0], rgba[1], rgba[2]]
    }

    fn assert_rgb_close(color: Color32, expected: [u8; 3]) {
        let actual = rgb(color);
        assert!(
            actual
                .iter()
                .zip(expected)
                .all(|(actual, expected)| actual.abs_diff(expected) <= 1),
            "expected approximately {expected:?}, got {actual:?}"
        );
    }

    #[test]
    fn the_template_matches_the_default_theme() {
        let theme = parse(TEMPLATE).unwrap();
        assert_eq!(theme.light, Theme::default().light);
        assert_eq!(theme.dark, Theme::default().dark);
        assert_eq!(
            rgb(theme.dark_roles.interface.inline_code_text.unwrap()),
            [255, 166, 87]
        );
        assert_eq!(
            rgb(theme.light_roles.interface.inline_code_background.unwrap()),
            [234, 238, 242]
        );
        assert_eq!(
            rgb(theme.dark_roles.syntax.keyword.unwrap()),
            [255, 123, 114]
        );
        assert_eq!(rgb(theme.light_roles.syntax.string.unwrap()), [10, 48, 105]);
    }

    #[test]
    fn obsidian_aliases_follow_light_and_dark_scopes() {
        let theme = parse(
            ":root { --background-primary: #101010; --text-normal: rgb(20, 30, 40); --color-accent: #112233; }\n\
             .theme-dark { --background-primary: #010203; --text-accent: #a0b0c0; }\n\
             @media (prefers-color-scheme: light) { :root { --background-primary: #fafafa; } }",
        )
        .unwrap();
        assert_eq!(rgb(theme.light.background), [250, 250, 250]);
        assert_eq!(rgb(theme.dark.background), [1, 2, 3]);
        assert_eq!(rgb(theme.light.text), [20, 30, 40]);
        assert_eq!(rgb(theme.dark.text), [20, 30, 40]);
        assert_eq!(rgb(theme.dark.accent), [160, 176, 192]);
        assert_eq!(rgb(theme.light.accent), [17, 34, 51]);
    }

    #[test]
    fn rustidian_variables_beat_obsidian_aliases_regardless_of_order() {
        let theme = parse(
            ":root { --dark-background: #222222; }\n\
             .theme-dark { --background-primary: #111111; --dark-accent: hsl(210, 50%, 40%); }",
        )
        .unwrap();
        assert_eq!(rgb(theme.dark.background), [34, 34, 34]);
        assert_eq!(rgb(theme.dark.accent), [51, 102, 153]);
    }

    #[test]
    fn unscoped_rustidian_variables_beat_scoped_obsidian_aliases() {
        for css in [
            ":root { --background: #222222; } .theme-dark { --background-primary: #111111; }",
            ".theme-dark { --background-primary: #111111; } :root { --background: #222222; }",
        ] {
            let theme = parse(css).unwrap();
            assert_eq!(rgb(theme.dark.background), [34, 34, 34]);
        }
    }

    #[test]
    fn unsupported_conditional_blocks_do_not_override_fallbacks() {
        let theme = parse(
            ":root { --background-primary: #fafafa; }
             @supports (color: oklch(50% 0.1 200)) { :root { --background-primary: #000000; } }
             @media (min-width: 1px) { :root { --background-primary: #111111; } }",
        )
        .unwrap();
        assert_eq!(rgb(theme.light.background), [250, 250, 250]);
    }

    #[test]
    fn generic_variables_apply_to_both_appearances() {
        let theme = parse(":root { --background: #010203; --muted: #a1a2a3 !important; }").unwrap();
        assert_eq!(rgb(theme.light.background), [1, 2, 3]);
        assert_eq!(rgb(theme.dark.background), [1, 2, 3]);
        assert_eq!(rgb(theme.light.muted), [161, 162, 163]);
        assert_eq!(rgb(theme.dark.muted), [161, 162, 163]);
    }

    #[test]
    fn comments_and_uppercase_colors_are_accepted() {
        let theme = parse("/* before */ :root { --light-accent: #A0B0C0; /* after */ }").unwrap();
        assert_eq!(rgb(theme.light.accent), [160, 176, 192]);
    }

    #[test]
    fn var_references_follow_appearance_scopes_and_fallbacks() {
        let theme = parse(
            ":root { --accent: var(--missing, rgb(1, 2, 3)); --background-primary: var(--page); }
             .theme-light { --page: #f1f2f3; }
             .theme-dark { --page: #101112; }",
        )
        .unwrap();
        assert_eq!(rgb(theme.light.accent), [1, 2, 3]);
        assert_eq!(rgb(theme.dark.accent), [1, 2, 3]);
        assert_eq!(rgb(theme.light.background), [241, 242, 243]);
        assert_eq!(rgb(theme.dark.background), [16, 17, 18]);
    }

    #[test]
    fn chained_references_resolve_and_cycles_are_rejected() {
        let theme = parse(
            ":root { --accent: var(--link); --link: var(--brand); --brand: hsl(210 50% 40%); }",
        )
        .unwrap();
        assert_eq!(rgb(theme.dark.accent), [51, 102, 153]);
        assert!(parse(":root { --accent: var(--brand); --brand: var(--accent); }").is_err());
    }

    #[test]
    fn a_cycle_warns_per_variable_without_voiding_valid_colors() {
        let report = analyze(
            ":root { --accent: var(--brand); --brand: var(--accent); --background: #010203; }",
        )
        .unwrap();
        assert_eq!(rgb(report.theme.light.background), [1, 2, 3]);
        assert!(report.warnings.iter().any(|w| w.contains("--accent")));
    }

    #[test]
    fn braceless_at_rules_are_skipped_without_hiding_theme_variables() {
        let theme = parse(
            "@charset \"UTF-8\";\n\
             @import url(https://example.invalid/theme.css);\n\
             :root { --background-primary: #010203; }",
        )
        .unwrap();
        assert_eq!(rgb(theme.dark.background), [1, 2, 3]);
    }

    #[test]
    fn unrelated_selectors_do_not_override_theme_variables() {
        let theme = parse(
            ".unrelated-widget { --background-primary: #000000; }
             :root { --background-primary: #fafafa; }",
        )
        .unwrap();
        assert_eq!(rgb(theme.light.background), [250, 250, 250]);
    }

    #[test]
    fn media_queries_do_not_need_whitespace_after_the_colon() {
        let theme = parse(
            ":root { --background-primary: #111111; }
             @media (prefers-color-scheme:dark) { :root { --background-primary: #010203; } }",
        )
        .unwrap();
        assert_eq!(rgb(theme.dark.background), [1, 2, 3]);
        assert_eq!(rgb(theme.light.background), [17, 17, 17]);
    }

    #[test]
    fn urls_and_words_that_are_not_colors_are_rejected() {
        let error = parse(":root { --accent: url(https://example.invalid/a.svg); }").unwrap_err();
        assert!(error.contains("--accent"), "{error}");
    }

    #[test]
    fn reading_stylesheets_can_have_no_native_variables() {
        assert!(parse("body { color: red; }").is_ok());
        assert!(parse(".markdown-rendered h1 { font-weight: 600; }").is_ok());
        assert!(parse("@keyframes pulse { from { opacity: 0; } to { opacity: 1; } }").is_ok());
        assert!(parse(":root { --unrelated: nope; }").is_err());
        assert!(parse(":root { --font-text-size: var(--cycle); --cycle: var(--cycle); }").is_err());
    }

    #[test]
    fn native_document_lengths_resolve_in_the_active_appearance() {
        let theme = parse(":root { --base: 15pt; --font-text-size: var(--base); --file-line-width: 32rem; --file-margins: 1em 10%; --font-text-theme: 'Example', serif; }
            .theme-dark { --base: 22px; }
            .theme-light .cm-content { line-height: 175%; }
            .markdown-rendered h1 {font-size: 4em;}").unwrap();
        let [light, dark] = theme.typography.as_ref();
        assert_eq!(light.font_size(18.), 20.);
        assert_eq!(dark.font_size(18.), 22.);
        assert_eq!(light.leading(20.), 1.75);
        assert_eq!(dark.leading(22.), 1.62);
        assert_eq!(light.families.text, "'Example', serif");
        let wide = super::DocumentLayout::new(light, 20., 1000., true);
        assert_eq!((wide.width, wide.margin, wide.top), (512., 244., 20.));
        let narrow = super::DocumentLayout::new(light, 20., 400., true);
        assert_eq!((narrow.width, narrow.margin), (320., 40.));
    }

    #[test]
    fn docs_style_light_dark_snippet_with_alpha_selection() {
        let theme = parse(
            ":root { --background: #ffffff; }
             .theme-light { --text-selection: rgba(23, 127, 131, 0.33); }
             .theme-dark { --background: #1e1e1e; --text-selection: #264f78aa; }",
        )
        .unwrap();
        assert_eq!(rgb(theme.dark.background), [30, 30, 30]);
        let light_selection = theme.light_roles.interface.selection.unwrap();
        assert_eq!(light_selection.a(), 84);
        assert_rgb_close(light_selection, [23, 127, 131]);
        let dark_selection = theme.dark_roles.interface.selection.unwrap();
        assert_eq!(dark_selection.a(), 170);
        assert_rgb_close(dark_selection, [38, 79, 120]);
    }

    #[test]
    fn minimal_style_var_hsl_calc_chain() {
        let theme = parse(
            ":root {
               --accent-h: 174;
               --accent-s: 72%;
               --accent-l: 50%;
               --accent: hsl(var(--accent-h), var(--accent-s), calc(var(--accent-l) - 10%));
               --background: hsl(var(--accent-h) 20% 12%);
             }",
        )
        .unwrap();
        // hsl(174, 72%, 40%) == rgb(29, 175, 161)
        assert_eq!(rgb(theme.light.accent), [29, 175, 161]);
        // hsl(174, 20%, 12%) == rgb(24, 37, 35)
        assert_eq!(rgb(theme.light.background), [24, 37, 35]);
    }

    #[test]
    fn rgb_triplet_variables_expand_inside_functions() {
        let theme = parse(
            ":root {
               --color-red-rgb: 255, 0, 0;
               --code-string: rgba(var(--color-red-rgb), .9);
               --background: rgb(var(--color-red-rgb));
             }",
        )
        .unwrap();
        assert_eq!(rgb(theme.light.background), [255, 0, 0]);
        let string = theme.light_roles.syntax.string.unwrap();
        assert_eq!(rgb(string), [255, 0, 0]);
        assert_eq!(string.a(), 230);
    }

    #[test]
    fn a_hostile_theme_still_yields_its_valid_colors() {
        let theme = parse(
            "@import url('https://fonts.example.com/x.css');
             @keyframes pulse { from { opacity: 0; } to { opacity: 1; } }
             @media (min-width: 800px) { :root { --background: #000000; } }
             .theme-dark { --background-primary: #10141a; animation: pulse 1s; }
             .markdown-preview-view { --background-primary: #ffffff; }
             body.theme-light { --background-primary: #fdfdfd; }
             a[href*=\";\"] { color: blue; }
             .callout { background: url(\"data:image/svg+xml;a,b;c\"); --text-faint: #778899; }
             :root { --text-normal: #202020; --h2-color: teal !important; }",
        )
        .unwrap();
        assert_eq!(rgb(theme.light.background), [253, 253, 253]);
        assert_eq!(rgb(theme.dark.background), [16, 20, 26]);
        assert_eq!(rgb(theme.light.text), [32, 32, 32]);
        // The widget-scoped rule never leaks into the document roles.
        assert_eq!(theme.light_roles.interface.faint, None);
        assert_eq!(rgb(theme.light_roles.document.h2.unwrap()), [0, 128, 128]);
    }

    #[test]
    fn quoted_braces_and_comment_text_do_not_break_rule_boundaries() {
        let theme = parse(
            ".x { content: '/* { */ }'; background: url(\"data:image/svg+xml;utf8,<svg><path d='{ }'/></svg>\"); }
             a[href*='{'] { color: blue; }
             :root { --background: #010203; }",
        )
        .unwrap();
        assert_eq!(rgb(theme.dark.background), [1, 2, 3]);
        assert!(parse(":root { --background: #010203;").is_err());
    }

    #[test]
    fn selector_unions_and_media_queries_keep_their_real_scope() {
        let theme = parse(
            "body, .theme-light { --background: #010203; }
             @media not (prefers-color-scheme: dark) { :root { --accent: #040506; } }
             @media (prefers-color-scheme: light), (prefers-color-scheme: dark) {
               :root { --text: #070809; }
             }",
        )
        .unwrap();
        assert_eq!(rgb(theme.light.background), [1, 2, 3]);
        assert_eq!(rgb(theme.dark.background), [1, 2, 3]);
        assert_eq!(rgb(theme.light.accent), [4, 5, 6]);
        assert_ne!(rgb(theme.dark.accent), [4, 5, 6]);
        assert_eq!(rgb(theme.light.text), [7, 8, 9]);
        assert_eq!(rgb(theme.dark.text), [7, 8, 9]);

        let conservative = parse(
            ":root:not(.unknown, .theme-dark) { --background: #010203; }
             :root { --accent: #040506; }",
        )
        .unwrap();
        assert_ne!(rgb(conservative.light.background), [1, 2, 3]);
        assert_ne!(rgb(conservative.dark.background), [1, 2, 3]);
    }

    #[test]
    fn escaped_and_bad_strings_do_not_hide_later_variables() {
        let theme = parse(
            r#":root {
               --noise: "a\";";
               --background: #010203;
               --broken: 'unterminated
               ;
               --accent: #040506 ! important;
             }"#,
        )
        .unwrap();
        assert_eq!(rgb(theme.light.background), [1, 2, 3]);
        assert_eq!(rgb(theme.light.accent), [4, 5, 6]);
    }

    #[test]
    fn a_bad_unicode_value_does_not_hide_valid_theme_variables() {
        let report =
            analyze(":root { --faint: 無効; --暗色: #181420; --background: var(--暗色); }")
                .unwrap();
        assert_eq!(rgb(report.theme.dark.background), [24, 20, 32]);
        assert_eq!(report.warnings.len(), 1);
        assert!(report.warnings[0].contains("--faint"));
    }

    #[test]
    fn overly_nested_channels_are_skipped_while_normal_calculations_still_apply() {
        for channel in [
            format!("{}12{}", "calc(".repeat(128), ")".repeat(128)),
            format!("{}12{}", "(".repeat(128), ")".repeat(128)),
            format!("{}12", "-".repeat(128)),
        ] {
            let css = format!(
                ":root {{ --accent: rgb({channel}, 1, 2); --text: rgb(calc(2 * (3 + 4)), 5, 6); }}"
            );
            let report = analyze(&css).unwrap();
            assert_eq!(rgb(report.theme.light.text), [14, 5, 6]);
            assert_eq!(report.warnings.len(), 1);
            assert!(report.warnings[0].contains("--accent"));
        }
    }

    #[test]
    fn var_expansion_is_capped_without_exponential_rework() {
        let filler = "x".repeat(8 * 1024);
        let css = format!(
            ":root {{
               --background: #010203;
               --z: {filler};
               --y: var(--z) var(--z);
               --x: var(--y) var(--y);
               --w: var(--x) var(--x);
               --v: var(--w) var(--w);
               --u: var(--v) var(--v);
               --t: var(--u) var(--u);
               --accent: var(--t);
             }}"
        );
        let report = analyze(&css).unwrap();
        assert_eq!(rgb(report.theme.light.background), [1, 2, 3]);
        assert!(
            report
                .warnings
                .iter()
                .any(|warning| warning.contains("--accent"))
        );
    }

    #[test]
    fn color_mix_applies_translucent_channels_once() {
        let theme = parse(
            ":root { --accent: color-mix(in srgb, rgba(100, 0, 0, 0.5) 50%, rgba(0, 200, 0, 0.5) 50%); }",
        )
        .unwrap();
        assert_eq!(
            theme.light.accent.to_srgba_unmultiplied(),
            [50, 100, 0, 128]
        );
    }

    #[test]
    fn one_invalid_target_warns_while_valid_targets_apply() {
        let report = analyze(
            ":root { --background: #010203; --accent: not-a-color; --text-accent: #445566; }",
        )
        .unwrap();
        assert_eq!(rgb(report.theme.dark.background), [1, 2, 3]);
        assert_eq!(rgb(report.theme.dark.accent), [68, 85, 102]);
        assert!(report.warnings.iter().any(|w| w.contains("--accent")));
        assert!(parse(":root { --accent: nope; --muted: also-nope; }").is_err());
    }

    #[test]
    fn lookalike_selectors_and_data_themes_do_not_apply() {
        let theme = parse(
            ".theme-darkness { --background: #010203; }
             body[data-theme=\"darkish\"] { --background: #040506; }
             :root { --background: #fafafa; }",
        )
        .unwrap();
        assert_eq!(rgb(theme.light.background), [250, 250, 250]);
        assert_eq!(rgb(theme.dark.background), [250, 250, 250]);
    }

    #[test]
    fn compound_theme_selectors_still_apply() {
        let theme = parse(
            "body.theme-dark { --background: #101010; }
             html[data-theme=\"light\"] { --background: #fafafa; }",
        )
        .unwrap();
        assert_eq!(rgb(theme.dark.background), [16, 16, 16]);
        assert_eq!(rgb(theme.light.background), [250, 250, 250]);
    }

    #[test]
    fn obsidian_semantic_variables_populate_typed_roles() {
        let theme = parse(
            ".theme-dark {
               --text-error: #e06c75;
               --caret-color: #61afef;
               --code-background: #282c34;
               --code-keyword: #c678dd;
               --blockquote-color: #abb2bf;
               --blockquote-border-color: #3e4451;
               --table-border-color: #3e4451;
               --graph-node-unresolved: #666666;
               --background-modifier-border: #181a1f;
               --scrollbar-thumb-bg: #4b5263;
             }
             :root { --background: #fdfdfd; }",
        )
        .unwrap();
        let roles = theme.dark_roles;
        assert_eq!(rgb(roles.interface.error.unwrap()), [224, 108, 117]);
        assert_eq!(rgb(roles.interface.caret.unwrap()), [97, 175, 239]);
        assert_eq!(rgb(roles.interface.code_background.unwrap()), [40, 44, 52]);
        assert_eq!(rgb(roles.syntax.keyword.unwrap()), [198, 120, 221]);
        assert_eq!(rgb(roles.blockquote.text.unwrap()), [171, 178, 191]);
        assert_eq!(rgb(roles.blockquote.border.unwrap()), [62, 68, 81]);
        assert_eq!(rgb(roles.table.border.unwrap()), [62, 68, 81]);
        assert_eq!(rgb(roles.graph.unresolved.unwrap()), [102, 102, 102]);
        assert_eq!(rgb(roles.interface.border.unwrap()), [24, 26, 31]);
        assert_eq!(rgb(roles.interface.scroll_handle.unwrap()), [75, 82, 99]);
        // Nothing was defined for light, so no role is set there.
        assert_eq!(theme.light_roles.interface.error, None);
    }

    #[test]
    fn light_dark_oklch_color_mix_and_named_colors() {
        let theme = parse(
            ":root {
               --background: light-dark(#ffffff, #000000);
               --accent: color-mix(in srgb, #0000ff 25%, #ff0000);
               --muted: oklch(60% 0.1 250);
               --text: rebeccapurple;
             }",
        )
        .unwrap();
        assert_eq!(rgb(theme.light.background), [255, 255, 255]);
        assert_eq!(rgb(theme.dark.background), [0, 0, 0]);
        assert_eq!(rgb(theme.light.accent), [191, 0, 64]);
        assert_eq!(rgb(theme.light.text), [102, 51, 153]);
        // oklch(0.6, 0.1, 250) is a blue-gray; only its family is asserted.
        let muted = theme.light.muted;
        assert!(muted.b() > muted.r() && muted.b() > muted.g());
    }

    #[test]
    fn transparent_and_alpha_values_are_preserved() {
        let theme = parse(
            ":root { --background: #fff; --selection: rgba(10, 20, 30, 50%); --caret: transparent; }",
        )
        .unwrap();
        let roles = theme.light_roles.interface;
        let selection = roles.selection.unwrap();
        assert_eq!(rgb(selection), [10, 20, 30]);
        assert_eq!(selection.a(), 128);
        assert_eq!(roles.caret, Some(Color32::TRANSPARENT));
    }

    #[test]
    fn a_full_size_obsidian_theme_file_is_accepted() {
        // A pasted theme such as Minimal's ~267 KB theme.css must fit.
        let filler = "/* copy of a real theme */\n.widget-aaaaaaaa { margin: 0; --unused-aaaaaaaa: 12px; }\n".repeat(3000);
        let css = format!("{filler}:root {{ --background: #010203; }}");
        assert!(css.len() > 200 * 1024);
        let theme = parse(&css).unwrap();
        assert_eq!(rgb(theme.dark.background), [1, 2, 3]);
        assert!(parse(&"x".repeat(600 * 1024)).is_err());
    }

    #[test]
    fn duplicate_scoped_variables_resolve_through_the_index() {
        let theme = parse(
            ":root { --page: #101010; --page: #111111; --background: var(--page); }
             .theme-dark { --page: #202020; --page: #212121; }",
        )
        .unwrap();
        assert_eq!(rgb(theme.light.background), [17, 17, 17]);
        assert_eq!(rgb(theme.dark.background), [33, 33, 33]);
    }

    #[test]
    fn minimal_and_official_aliases_fill_their_roles() {
        let theme = parse(
            ":root {
               --background: #fdfdfd;
               --text-bold: #111111;
               --text-italic: #222222;
               --text-blockquote: #333333;
               --text-code: #444444;
               --divider-color: #555555;
               --background-table-rows: #666666;
               --table-row-alt-background-hover: #777777;
               --table-header-background-hover: #888888;
               --table-text-color: #999999;
               --graph-node-focused: #aaaaaa;
             }",
        )
        .unwrap();
        let roles = theme.light_roles;
        assert_eq!(rgb(roles.document.bold.unwrap()), [17, 17, 17]);
        assert_eq!(rgb(roles.document.italic.unwrap()), [34, 34, 34]);
        assert_eq!(rgb(roles.blockquote.text.unwrap()), [51, 51, 51]);
        assert_eq!(rgb(roles.interface.code_text.unwrap()), [68, 68, 68]);
        assert_eq!(rgb(roles.interface.border.unwrap()), [85, 85, 85]);
        assert_eq!(rgb(roles.table.row_alt.unwrap()), [102, 102, 102]);
        assert_eq!(rgb(roles.table.row_hover.unwrap()), [119, 119, 119]);
        assert_eq!(rgb(roles.table.header_hover.unwrap()), [136, 136, 136]);
        assert_eq!(rgb(roles.table.text.unwrap()), [153, 153, 153]);
        assert_eq!(rgb(roles.graph.focused.unwrap()), [170, 170, 170]);
    }

    #[test]
    fn variant_compounds_do_not_apply_but_genuine_theme_selectors_do() {
        let theme = parse(
            ".theme-dark.minimal-dark-black { --background: #000000; }
             body.theme-dark { --background: #111111; }
             html[data-theme=\"light\"] { --background: #fafafa; }
             .theme-dark.minimal-dark-black, .theme-light { --accent: #010203; }",
        )
        .unwrap();
        assert_eq!(rgb(theme.dark.background), [17, 17, 17]);
        assert_eq!(rgb(theme.light.background), [250, 250, 250]);
        // The union's bare .theme-light part still applies.
        assert_eq!(rgb(theme.light.accent), [1, 2, 3]);
    }

    #[test]
    fn color_mix_scales_alpha_when_weights_sum_below_one() {
        let theme = parse(
            ":root { --background: #fff; --selection: color-mix(in srgb, #ff0000 20%, #0000ff 20%); }",
        )
        .unwrap();
        let selection = theme.light_roles.interface.selection.unwrap();
        // Normalized 50/50 channels, alpha scaled by the 0.4 sum.
        assert_eq!(rgb(selection), [128, 0, 128]);
        assert_eq!(selection.a(), 102);
    }
}
