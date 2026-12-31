//! Map document-wide CSS onto the native editor. Keep relative lengths
//! unresolved until the pane width and the user's document size are known.
use super::{Parsed, Scope, split_top_commas, subject_compound, substitute_vars, theme_flags};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Length {
    Px(f32),
    Em(f32),
    Percent(f32),
}

impl Length {
    fn parse(value: &str) -> Option<Self> {
        let value = value.trim().to_ascii_lowercase();
        let number = |s: &str| s.parse::<f32>().ok().filter(|n| n.is_finite() && *n >= 0.);
        if let Some(raw) = value.strip_suffix("rem") {
            Some(Self::Px(number(raw)? * 16.))
        } else if let Some(raw) = value.strip_suffix("em") {
            Some(Self::Em(number(raw)?))
        } else if let Some(raw) = value.strip_suffix("ch") {
            Some(Self::Em(number(raw)? * 0.5))
        } else if let Some(raw) = value.strip_suffix("pt") {
            Some(Self::Px(number(raw)? * (96. / 72.)))
        } else if let Some(raw) = value.strip_suffix('%') {
            Some(Self::Percent(number(raw)? / 100.))
        } else {
            Some(Self::Px(number(
                value.strip_suffix("px").unwrap_or(&value),
            )?))
        }
    }

    fn pixels(self, em: f32, percent: f32) -> f32 {
        match self {
            Self::Px(px) => px,
            Self::Em(scale) => scale * em,
            Self::Percent(scale) => scale * percent,
        }
    }
}

#[derive(Default, Debug, PartialEq)]
pub(super) struct Typography {
    pub(super) families: super::super::fonts::Fonts,
    size: Option<Length>,
    width: Option<Length>,
    margins: Option<[Length; 2]>,
    line: Option<Length>,
}

impl Typography {
    pub(super) fn parse(parsed: &Parsed, mode: Scope) -> Self {
        let mut memo = HashMap::new();
        let mut value = |names: &[&str]| {
            names
                .iter()
                .filter_map(|name| parsed.declaration_for(name, mode))
                .filter_map(|d| {
                    let expanded =
                        substitute_vars(parsed, &d.value, mode, &mut Vec::new(), 0, &mut memo)?;
                    Some(((d.scope == mode, d.order), expanded))
                })
                .max_by_key(|(priority, _)| *priority)
                .map(|(_, value)| value)
        };
        let mut family = |names: &[&str]| {
            value(names)
                .filter(|s| !s.contains(['(', ')', '/', '\\']))
                .unwrap_or_default()
        };
        let families = super::super::fonts::Fonts {
            text: family(&[
                "--font-text-theme",
                "--font-text",
                "--font-text-override",
                "text-family",
            ]),
            interface: family(&[
                "--font-interface-theme",
                "--font-interface",
                "--font-interface-override",
                "interface-family",
            ]),
            monospace: family(&[
                "--font-monospace-theme",
                "--font-monospace",
                "--font-monospace-override",
                "mono-family",
            ]),
        };
        let size = value(&["--font-text-size", "--font-text-size-adjusted", "font-size"])
            .as_deref()
            .and_then(Length::parse);
        let width = value(&["--file-line-width", "max-width"])
            .as_deref()
            .and_then(Length::parse);
        let margins = value(&["--file-margins", "padding"]).and_then(|s| {
            let parts = s
                .split_whitespace()
                .map(Length::parse)
                .collect::<Option<Vec<_>>>()?;
            match parts.as_slice() {
                [all] => Some([*all, *all]),
                [top, side] | [top, side, _] | [top, side, _, _] => Some([*top, *side]),
                _ => None,
            }
        });
        let line = value(&["--line-height-normal", "line-height"]).and_then(|s| {
            let length = Length::parse(&s)?;
            if s.trim().parse::<f32>().is_ok() {
                Some(Length::Em(length.pixels(1., 1.)))
            } else {
                Some(length)
            }
        });
        Self {
            families,
            size,
            width,
            margins,
            line,
        }
    }

    pub(super) fn font_size(&self, base: f32) -> f32 {
        self.size
            .map_or(base, |s| s.pixels(base, base).clamp(10., 48.))
    }

    pub(super) fn leading(&self, size: f32) -> f32 {
        self.line
            .map_or(1.62, |l| (l.pixels(size, size) / size).clamp(1., 4.))
    }
}

pub struct DocumentLayout {
    pub width: f32,
    pub margin: f32,
    pub top: f32,
}

impl DocumentLayout {
    pub(super) fn new(style: &Typography, size: f32, pane: f32, readable: bool) -> Self {
        let [top, side] = style.margins.map_or([32., 48.], |m| {
            m.map(|v| v.pixels(size, pane).clamp(0., 512.))
        });
        let cap = if readable {
            style
                .width
                .map_or(820., |width| width.pixels(size, pane).max(100.))
        } else {
            pane
        };
        let width = pane.min(cap).min((pane - 2. * side).max(100.));
        Self {
            width,
            margin: ((pane - width) * 0.5).max(0.),
            top,
        }
    }
}

/// Keep component-specific rules out of the global editor typography.
pub(super) fn native_property(selector: &str, name: &str) -> Option<(&'static str, Scope)> {
    if !matches!(
        name,
        "font-family" | "font-size" | "line-height" | "max-width" | "padding"
    ) {
        return None;
    }
    let mut matched = None;
    for part in split_top_commas(selector) {
        let Some(subject) = subject_compound(part) else {
            continue;
        };
        let subject = if super::classify_compound(subject).0 {
            "body"
        } else {
            subject
        };
        let property = match subject {
            "code" | "pre" | ".cm-inline-code" | ".cm-hmd-codeblock" if name == "font-family" => {
                "mono-family"
            }
            "body" | "html" | ":root" if name == "font-family" => "interface-family",
            "body"
            | "html"
            | ":root"
            | ".markdown-source-view"
            | ".markdown-source-view.mod-cm6"
            | ".markdown-rendered"
            | ".markdown-preview-view"
            | ".markdown-preview-sizer"
            | ".cm-sizer"
            | ".cm-content"
            | ".cm-editor"
            | ".cm-scroller" => match name {
                "font-family" => "text-family",
                "font-size" => "font-size",
                "line-height" => "line-height",
                "max-width" => "max-width",
                "padding" => "padding",
                _ => continue,
            },
            _ => continue,
        };
        let scope = match theme_flags(part) {
            (true, false) => Scope::Light,
            (false, true) => Scope::Dark,
            (false, false) => Scope::Both,
            _ => continue,
        };
        matched = Some((
            property,
            match matched {
                Some((_, previous)) if previous != scope => Scope::Both,
                _ => scope,
            },
        ));
    }
    matched
}
