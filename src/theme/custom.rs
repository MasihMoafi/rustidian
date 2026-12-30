use eframe::egui::{self, Color32};
use std::io::Write;
use std::path::PathBuf;

pub const TEMPLATE: &str = "/* Rustidian custom theme. Literal hex, rgb(), hsl() and simple var() colors are supported. */\n:root {\n  --light-background: #f7f6f2;\n  --light-sidebar: #e9ebe7;\n  --light-accent: #0e757c;\n  --light-text: #252524;\n  --light-muted: #657071;\n\n  --dark-background: #171b1d;\n  --dark-sidebar: #111517;\n  --dark-accent: #65b7b6;\n  --dark-text: #e6e0d3;\n  --dark-muted: #9ba5a5;\n}\n";
const FILE_LIMIT: usize = 65_536;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub background: Color32,
    pub sidebar: Color32,
    pub accent: Color32,
    pub text: Color32,
    pub muted: Color32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub light: Colors,
    pub dark: Colors,
}

impl Theme {
    pub fn colors(self, dark: bool) -> Colors {
        if dark { self.dark } else { self.light }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self {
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
        }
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

fn modified() -> Option<std::time::SystemTime> {
    path()
        .and_then(|path| std::fs::metadata(path).ok())
        .and_then(|metadata| metadata.modified().ok())
}

pub fn current(ctx: &egui::Context) -> Theme {
    let id = id();
    let modified = modified();
    if let Some((theme, cached)) =
        ctx.data(|data| data.get_temp::<(Theme, Option<std::time::SystemTime>)>(id))
        && cached == modified
    {
        return theme;
    }
    let theme = path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|css| parse(&css).ok())
        .unwrap_or_default();
    ctx.data_mut(|data| data.insert_temp(id, (theme, modified)));
    theme
}

pub fn replace(ctx: &egui::Context, theme: Theme) {
    ctx.data_mut(|data| data.insert_temp(id(), (theme, modified())));
}

pub fn parse(css: &str) -> Result<Theme, String> {
    if css.len() > FILE_LIMIT {
        return Err("The theme file is too large. Keep it under 64 KB.".into());
    }
    let css = strip_comments(css);
    let mut parsed = Parsed::default();
    let mut order = 0;
    parse_rules(&css, Scope::Both, &mut parsed, &mut order)?;
    parsed.finish()
}

type Slot = Option<(u8, usize, Color32)>;

#[derive(Clone, Copy, Default)]
struct ColorPatch {
    background: Slot,
    sidebar: Slot,
    accent: Slot,
    text: Slot,
    muted: Slot,
}

impl ColorPatch {
    fn slot(&mut self, target: Target) -> &mut Slot {
        match target {
            Target::Background => &mut self.background,
            Target::Sidebar => &mut self.sidebar,
            Target::Accent => &mut self.accent,
            Target::Text => &mut self.text,
            Target::Muted => &mut self.muted,
        }
    }

    fn finish(self, base: Colors) -> Colors {
        fn choose(slot: Slot, fallback: Color32) -> Color32 {
            slot.map(|(_, _, color)| color).unwrap_or(fallback)
        }
        Colors {
            background: choose(self.background, base.background),
            sidebar: choose(self.sidebar, base.sidebar),
            accent: choose(self.accent, base.accent),
            text: choose(self.text, base.text),
            muted: choose(self.muted, base.muted),
        }
    }
}

struct Declaration {
    name: String,
    value: String,
    scope: Scope,
    order: usize,
    target: Option<(Target, u8)>,
}

#[derive(Default)]
struct Parsed {
    declarations: Vec<Declaration>,
    recognized: usize,
}

impl Parsed {
    fn finish(&self) -> Result<Theme, String> {
        if self.recognized == 0 {
            return Err("Add at least one Rustidian color variable.".into());
        }
        let mut patch = Patch::default();
        for declaration in &self.declarations {
            let Some((target, rank)) = declaration.target else {
                continue;
            };
            for mode in [Scope::Light, Scope::Dark] {
                if !applies(declaration.scope, mode) {
                    continue;
                }
                let Some(color) = resolve_color(self, &declaration.value, mode, 0) else {
                    return Err(format!(
                        "{} needs a literal opaque hex, rgb() or hsl() color, or a var() reference that resolves to one.",
                        declaration.name
                    ));
                };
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
        Ok(patch.finish())
    }

    fn declaration_for(&self, name: &str, mode: Scope) -> Option<&Declaration> {
        self.declarations
            .iter()
            .filter(|declaration| declaration.name == name && applies(declaration.scope, mode))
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
        let rank = rank + u8::from(scope != Scope::Both);
        let (light, dark) = (mode == Scope::Light, mode == Scope::Dark);
        for (selected, patch) in [(light, &mut self.light), (dark, &mut self.dark)] {
            if !selected {
                continue;
            }
            let slot = patch.slot(target);
            if slot.is_none_or(|(old_rank, old_order, _)| {
                rank > old_rank || rank == old_rank && order >= old_order
            }) {
                *slot = Some((rank, order, color));
            }
        }
    }

    fn finish(self) -> Theme {
        let default = Theme::default();
        Theme {
            light: self.light.finish(default.light),
            dark: self.dark.finish(default.dark),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Background,
    Sidebar,
    Accent,
    Text,
    Muted,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Light,
    Dark,
    Both,
}

#[derive(Clone, Copy, PartialEq, Eq)]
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
) -> Result<(), String> {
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
        let Some(open_offset) = rest.find('{') else {
            break;
        };
        if rest.starts_with('@')
            && let Some(end) = rest.find(';')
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
        let compact: String = lower.split_whitespace().collect();
        if lower.starts_with("@media") {
            if compact.contains("prefers-color-scheme")
                && let Some(scope) = narrow(inherited, themed_scope(&lower))
            {
                parse_rules(body, scope, parsed, order)?;
            }
        } else if lower.starts_with("@layer") {
            parse_rules(body, inherited, parsed, order)?;
        } else if !lower.starts_with('@')
            && let Some(scope) = rule_scope(&lower).and_then(|scope| narrow(inherited, scope))
        {
            parse_declarations(body, scope, parsed, order);
        }
        position = close + 1;
    }
    Ok(())
}

fn parse_declarations(body: &str, scope: Scope, parsed: &mut Parsed, order: &mut usize) {
    for declaration in body.split(';') {
        let declaration = declaration.trim();
        if !declaration.starts_with("--") {
            continue;
        }
        let Some((name, value)) = declaration.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let parsed_variable = variable(&name);
        let target = parsed_variable.map(|(target, _, rank)| (target, rank));
        if target.is_some() {
            parsed.recognized += 1;
        }
        let scope = match parsed_variable.map(|(_, mode, _)| mode) {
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
            target,
        });
    }
}

fn variable(name: &str) -> Option<(Target, Mode, u8)> {
    let without_prefix = name.strip_prefix("--")?;
    let (mode, rest) = if let Some(rest) = without_prefix.strip_prefix("light-") {
        (Mode::Light, rest)
    } else if let Some(rest) = without_prefix.strip_prefix("dark-") {
        (Mode::Dark, rest)
    } else {
        (Mode::Both, without_prefix)
    };
    let native = match rest {
        "background" => Some(Target::Background),
        "sidebar" | "side" => Some(Target::Sidebar),
        "accent" => Some(Target::Accent),
        "text" | "foreground" => Some(Target::Text),
        "muted" | "muted-text" => Some(Target::Muted),
        _ => None,
    };
    if let Some(target) = native {
        let rank = if mode == Mode::Both { 20 } else { 30 };
        return Some((target, mode, rank));
    }
    if mode != Mode::Both {
        return None;
    }
    let alias = match rest {
        "background-primary" => Some(Target::Background),
        "background-secondary" | "background-secondary-alt" => Some(Target::Sidebar),
        "text-normal" => Some(Target::Text),
        "text-muted" | "text-faint" => Some(Target::Muted),
        "text-accent" | "link-color" | "interactive-accent" | "color-accent" => {
            Some(Target::Accent)
        }
        _ => None,
    };
    alias.map(|target| (target, Mode::Both, 10))
}

fn applies(scope: Scope, mode: Scope) -> bool {
    scope == Scope::Both || scope == mode
}

fn resolve_color(parsed: &Parsed, value: &str, mode: Scope, depth: usize) -> Option<Color32> {
    let value = without_important(value);
    if let Some(color) = literal_color(value) {
        return Some(color);
    }
    if depth >= 16 {
        return None;
    }
    let (name, fallback) = var_reference(value)?;
    if let Some(declaration) = parsed.declaration_for(&name, mode)
        && let Some(color) = resolve_color(parsed, &declaration.value, mode, depth + 1)
    {
        return Some(color);
    }
    fallback.and_then(|fallback| resolve_color(parsed, fallback, mode, depth + 1))
}

fn var_reference(value: &str) -> Option<(String, Option<&str>)> {
    let value = value.trim();
    if value.len() <= "var()".len()
        || !value
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("var("))
        || !value.ends_with(')')
    {
        return None;
    }
    let inner = value[4..value.len() - 1].trim();
    let (name, fallback) = inner
        .split_once(',')
        .map_or((inner, None), |(name, fallback)| {
            (name.trim(), Some(fallback.trim()))
        });
    if !name.starts_with("--") || name.chars().any(char::is_whitespace) || fallback == Some("") {
        return None;
    }
    Some((name.to_ascii_lowercase(), fallback))
}

fn rule_scope(selector: &str) -> Option<Scope> {
    let scope = themed_scope(selector);
    if scope != Scope::Both || selector.contains("theme-") || selector.contains("data-theme") {
        return Some(scope);
    }
    selector
        .split(',')
        .any(|part| {
            let part = part.trim();
            part == ":root" || part == "*" || part.starts_with("body") || part.starts_with("html")
        })
        .then_some(Scope::Both)
}

fn narrow(outer: Scope, inner: Scope) -> Option<Scope> {
    match (outer, inner) {
        (Scope::Both, scope) | (scope, Scope::Both) => Some(scope),
        (left, right) if left == right => Some(left),
        _ => None,
    }
}

fn themed_scope(text: &str) -> Scope {
    let compact: String = text.split_whitespace().collect();
    let dark = text.contains("theme-dark")
        || compact.contains("prefers-color-scheme:dark")
        || compact.contains("data-theme=dark")
        || compact.contains("data-theme=\"dark\"")
        || compact.contains("data-theme='dark'");
    let light = text.contains("theme-light")
        || compact.contains("prefers-color-scheme:light")
        || compact.contains("data-theme=light")
        || compact.contains("data-theme=\"light\"")
        || compact.contains("data-theme='light'");
    match (light, dark) {
        (true, false) => Scope::Light,
        (false, true) => Scope::Dark,
        _ => Scope::Both,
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

fn matching_brace(input: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (index, byte) in input.bytes().enumerate().skip(open) {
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

fn strip_comments(css: &str) -> String {
    let mut output = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        output.push_str(&rest[..start]);
        let Some(end) = rest[start + 2..].find("*/") else {
            return output;
        };
        rest = &rest[start + 2 + end + 2..];
    }
    output.push_str(rest);
    output
}

fn without_important(value: &str) -> &str {
    const IMPORTANT: &str = "!important";
    let value = value.trim();
    let start = value.len().saturating_sub(IMPORTANT.len());
    if value.len() >= IMPORTANT.len()
        && value
            .get(start..)
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(IMPORTANT))
    {
        value[..start].trim()
    } else {
        value
    }
}

fn literal_color(value: &str) -> Option<Color32> {
    let value = value.trim();
    if let Some([red, green, blue, alpha]) = rustidian::inline_style::color(value) {
        return (alpha == 255).then(|| Color32::from_rgb(red, green, blue));
    }
    hsl_color(value)
}

fn hsl_color(value: &str) -> Option<Color32> {
    let lower = value.trim().to_ascii_lowercase();
    let arguments = lower
        .strip_prefix("hsl(")
        .or_else(|| lower.strip_prefix("hsla("))?
        .strip_suffix(')')?;
    let parts: Vec<&str> = if arguments.contains(',') {
        arguments.split(',').map(str::trim).collect()
    } else {
        let (channels, alpha) = arguments
            .split_once('/')
            .map_or((arguments, None), |(channels, alpha)| {
                (channels, Some(alpha.trim()))
            });
        let mut parts: Vec<&str> = channels.split_whitespace().collect();
        if let Some(alpha) = alpha {
            parts.push(alpha);
        }
        parts
    };
    if !matches!(parts.len(), 3 | 4) {
        return None;
    }
    let hue = hue(parts[0])?;
    let saturation = percent(parts[1])?;
    let lightness = percent(parts[2])?;
    let alpha = parts.get(3).copied().map_or(Some(1.0), alpha_value)?;
    if alpha < 0.999 {
        return None;
    }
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
    Some(Color32::from_rgb(
        ((red + offset) * 255.0).round() as u8,
        ((green + offset) * 255.0).round() as u8,
        ((blue + offset) * 255.0).round() as u8,
    ))
}

fn hue(value: &str) -> Option<f64> {
    let value = value.trim();
    if let Some(turns) = value.strip_suffix("turn") {
        return turns
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .map(|value| value * 360.0);
    }
    if let Some(radians) = value.strip_suffix("rad") {
        return radians
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .map(|value| value.to_degrees());
    }
    value
        .strip_suffix("deg")
        .unwrap_or(value)
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

fn percent(value: &str) -> Option<f64> {
    let value = value.strip_suffix('%')?.parse::<f64>().ok()?;
    (value.is_finite() && (0.0..=100.0).contains(&value)).then_some(value / 100.0)
}

fn alpha_value(value: &str) -> Option<f64> {
    if let Some(percent) = value.strip_suffix('%') {
        let value = percent.parse::<f64>().ok()?;
        return (value.is_finite() && (0.0..=100.0).contains(&value)).then_some(value / 100.0);
    }
    let value = value.parse::<f64>().ok()?;
    (value.is_finite() && (0.0..=1.0).contains(&value)).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(color: Color32) -> [u8; 3] {
        [color.r(), color.g(), color.b()]
    }

    #[test]
    fn the_template_matches_the_default_theme() {
        assert_eq!(parse(TEMPLATE).unwrap(), Theme::default());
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
    fn invalid_literal_colors_are_rejected() {
        let error = parse(":root { --accent: url(https://example.invalid/a.svg); }").unwrap_err();
        assert!(error.contains("--accent"), "{error}");
        assert!(parse(":root { --accent: rgba(1, 2, 3, 0.5); }").is_err());
    }

    #[test]
    fn a_theme_without_recognized_variables_is_rejected() {
        assert!(parse("body { color: red; }").is_err());
    }
}
