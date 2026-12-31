//! Native, cached syntax colors; source text and Markdown ranges stay unchanged.
use crate::theme::custom::SyntaxColors;
use eframe::egui::{self, Color32};
use rustidian::editor::Markdown;
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, mpsc},
    time::{Duration, Instant},
};
use syntect::{
    easy::HighlightLines,
    highlighting::{Color, StyleModifier, Theme, ThemeItem, ThemeSettings},
    parsing::SyntaxSet,
    util::LinesWithEndings,
};

#[derive(Clone)]
pub struct Token {
    pub range: Range<usize>,
    pub color: Color32,
}

struct Settings {
    syntaxes: SyntaxSet,
    dark: Theme,
    light: Theme,
    reading_dark: Theme,
    reading_light: Theme,
}

fn color(value: Color32) -> Color {
    let rgba = value.to_srgba_unmultiplied();
    Color {
        r: rgba[0],
        g: rgba[1],
        b: rgba[2],
        a: rgba[3],
    }
}

/// The fallback code color for one appearance: the custom `--code-normal`
/// when the theme declares it, otherwise the muted palette color used today.
fn normal_color(dark: bool, custom: Option<&SyntaxColors>) -> Color32 {
    custom.and_then(|custom| custom.normal).unwrap_or(if dark {
        crate::theme::DARK_MUTED
    } else {
        crate::theme::LIGHT_MUTED
    })
}

fn palette(dark: bool, reading: bool, custom: Option<&SyntaxColors>) -> Theme {
    let normal = normal_color(dark, custom);
    let (comment, keyword, string, number, operator, macros) = if dark {
        (
            crate::theme::DARK_FAINT,
            Color32::from_rgb(250, 153, 205),
            Color32::from_rgb(68, 207, 110),
            Color32::from_rgb(168, 130, 255),
            Color32::from_rgb(251, 70, 76),
            Color32::from_rgb(83, 223, 221),
        )
    } else {
        (
            Color32::from_rgb(171, 171, 171),
            Color32::from_rgb(213, 57, 132),
            Color32::from_rgb(8, 185, 78),
            Color32::from_rgb(120, 82, 238),
            Color32::from_rgb(233, 49, 71),
            Color32::from_rgb(0, 191, 188),
        )
    };
    let pick = |role: Option<Color32>, fallback: Color32| role.unwrap_or(fallback);
    let (comment, keyword, string, number, operator, macros) = match custom {
        Some(custom) => (
            pick(custom.comment, comment),
            pick(custom.keyword, keyword),
            pick(custom.string, string),
            pick(custom.value, number),
            pick(custom.operator, operator),
            pick(custom.function, macros),
        ),
        None => (comment, keyword, string, number, operator, macros),
    };
    let mut scopes: Vec<_> = [
        ("comment", comment),
        ("string", string),
        ("constant.numeric", number),
        ("keyword, storage.type, storage.modifier", keyword),
        ("keyword.operator", operator),
        (
            "support.macro, support.function.macro, entity.name.function.macro",
            macros,
        ),
        ("storage.type.primitive, storage.type.numeric", normal),
    ]
    .into_iter()
    .map(|(scope, foreground)| ThemeItem {
        scope: scope.parse().expect("Static syntax scope selector"),
        style: StyleModifier {
            foreground: Some(color(foreground)),
            ..Default::default()
        },
    })
    .collect();
    // Roles the built-in palette has no scope for extend the list, so one
    // selector still appears exactly once per color.
    if let Some(custom) = custom {
        for (scope, role) in [
            ("support.function", custom.function),
            (
                "constant.language, markup.important, keyword.other.important",
                custom.important,
            ),
            (
                "variable.other.property, entity.other.attribute-name, \
                 support.type.property-name, meta.property-name",
                custom.property,
            ),
            ("punctuation", custom.punctuation),
            ("entity.name.tag, constant.character.entity", custom.tag),
        ] {
            if let Some(foreground) = role {
                scopes.push(ThemeItem {
                    scope: scope.parse().expect("Static syntax scope selector"),
                    style: StyleModifier {
                        foreground: Some(color(foreground)),
                        ..Default::default()
                    },
                });
            }
        }
    }
    let function = custom.and_then(|custom| custom.function);
    if reading || function.is_some() {
        scopes.push(ThemeItem {
            scope: "entity.name.function"
                .parse()
                .expect("Static function scope"),
            style: StyleModifier {
                foreground: Some(color(function.unwrap_or(if dark {
                    Color32::from_rgb(224, 222, 113)
                } else {
                    Color32::from_rgb(224, 172, 0)
                }))),
                ..Default::default()
            },
        });
    }
    Theme {
        settings: ThemeSettings {
            foreground: Some(color(normal)),
            ..Default::default()
        },
        scopes,
        ..Default::default()
    }
}

fn settings() -> &'static Settings {
    static SETTINGS: OnceLock<Settings> = OnceLock::new();
    SETTINGS.get_or_init(|| Settings {
        syntaxes: two_face::syntax::extra_newlines(),
        dark: palette(true, false, None),
        light: palette(false, false, None),
        reading_dark: palette(true, true, None),
        reading_light: palette(false, true, None),
    })
}

/// Load the grammars off the UI thread, so the first note with code
/// does not wait for them.
pub fn prepare() {
    let _ = std::thread::Builder::new()
        .name("rustidian-grammars".into())
        .spawn(|| {
            settings();
        });
}

/// Whether `language` has a grammar in the loaded syntax set.
fn loaded(language: &str) -> bool {
    settings().syntaxes.find_syntax_by_token(language).is_some()
}

/// `None` (and an all-`None` role set, normalized by callers) selects the
/// same static theme every built-in palette uses.
fn compute(
    code: &str,
    language: &str,
    dark: bool,
    reading: bool,
    custom: Option<SyntaxColors>,
) -> Vec<Token> {
    let settings = settings();
    let syntaxes = &settings.syntaxes;
    let Some(syntax) = syntaxes.find_syntax_by_token(language) else {
        return Vec::new();
    };
    let custom_theme;
    let theme = if custom.is_some() {
        custom_theme = palette(dark, reading, custom.as_ref());
        &custom_theme
    } else {
        match (dark, reading) {
            (true, false) => &settings.dark,
            (false, false) => &settings.light,
            (true, true) => &settings.reading_dark,
            (false, true) => &settings.reading_light,
        }
    };
    let normal = normal_color(dark, custom.as_ref());
    let mut highlighter = HighlightLines::new(syntax, theme);
    let mut tokens: Vec<Token> = Vec::new();
    let mut offset = 0;
    for line in LinesWithEndings::from(code) {
        let Ok(highlighted) = highlighter.highlight_line(line, syntaxes) else {
            return Vec::new();
        };
        for (style, text) in highlighted {
            let end = offset + text.len();
            let mut foreground = Color32::from_rgba_unmultiplied(
                style.foreground.r,
                style.foreground.g,
                style.foreground.b,
                style.foreground.a,
            );
            // Syntect groups Rust primitives with declaration keywords.
            // The measured reference leaves these types in the normal code color.
            if !reading
                && syntax.name == "Rust"
                && matches!(
                    text,
                    "u8" | "u16"
                        | "u32"
                        | "u64"
                        | "u128"
                        | "usize"
                        | "i8"
                        | "i16"
                        | "i32"
                        | "i64"
                        | "i128"
                        | "isize"
                        | "f32"
                        | "f64"
                        | "bool"
                        | "char"
                        | "str"
                )
            {
                foreground = normal;
            }
            if offset < end && foreground != normal {
                if let Some(previous) = tokens.last_mut()
                    && previous.range.end == offset
                    && previous.color == foreground
                {
                    previous.range.end = end;
                } else {
                    tokens.push(Token {
                        range: offset..end,
                        color: foreground,
                    });
                }
            }
            offset = end;
        }
    }
    tokens
}

/// Highlighting a note's code blocks on the UI thread is capped per frame;
/// the rest arrives from a background thread (27 Oct: opening a note with 375
/// blocks froze one frame for 764 ms).
const BUDGET: Duration = Duration::from_millis(8);

/// Tokens shared by every view, kept while recent frames use them.
#[derive(Default)]
struct Cache {
    tokens: HashMap<u64, (Arc<Vec<Token>>, u64)>,
    queued: HashSet<u64>,
}

impl Cache {
    fn lookup(&mut self, key: u64, pass: u64) -> Option<Arc<Vec<Token>>> {
        let (tokens, used) = self.tokens.get_mut(&key)?;
        *used = pass;
        Some(tokens.clone())
    }

    fn insert(&mut self, key: u64, tokens: Arc<Vec<Token>>, pass: u64) {
        // Each edit inside a block leaves its previous text behind.
        if self.tokens.len() >= 4096 {
            self.tokens.retain(|_, (_, used)| *used + 600 > pass);
        }
        self.tokens.insert(key, (tokens, pass));
        GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

fn cache() -> MutexGuard<'static, Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// A theme's syntax roles summarized for cache keys and worker jobs, so a
/// theme change never reuses tokens computed for another `--code-*` set.
/// `None` hashes differently than every `Some`, so the built-in theme keeps
/// one stable identity.
fn syntax_id(custom: Option<SyntaxColors>) -> u64 {
    let mut hasher = DefaultHasher::new();
    custom
        .map(|custom| {
            (
                custom.normal,
                custom.comment,
                custom.function,
                custom.important,
                custom.keyword,
                custom.operator,
                custom.property,
                custom.punctuation,
                custom.string,
                custom.tag,
                custom.value,
            )
        })
        .hash(&mut hasher);
    hasher.finish()
}

/// The active `--code-*` roles for this frame, or `None` outside the Custom
/// palette and when the theme declares none (so its colors and cache keys
/// match the built-in path exactly).
fn syntax(ui: &egui::Ui, dark: bool) -> Option<SyntaxColors> {
    crate::theme::custom_syntax(ui.ctx(), dark).filter(|custom| *custom != SyntaxColors::default())
}

fn key(code: &str, language: &str, dark: bool, reading: bool, syntax: u64) -> u64 {
    let mut hasher = DefaultHasher::new();
    (code, language, dark, reading, syntax).hash(&mut hasher);
    hasher.finish()
}

struct Job {
    key: u64,
    code: String,
    language: String,
    dark: bool,
    syntax: Option<SyntaxColors>,
    pass: u64,
    ctx: egui::Context,
}

fn finish(job: &Job) {
    let tokens = Arc::new(compute(
        &job.code,
        &job.language,
        job.dark,
        false,
        job.syntax,
    ));
    let mut cache = cache();
    cache.queued.remove(&job.key);
    cache.insert(job.key, tokens, job.pass);
}

enum Work {
    Block(Job),
    Source(SourceColors),
}

impl Work {
    fn run(self) -> egui::Context {
        match self {
            Self::Block(job) => {
                finish(&job);
                job.ctx
            }
            Self::Source(colors) => {
                let job = {
                    let mut state = colors.lock();
                    let job = state.pending.take().expect("one wake per pending source");
                    state.running = Some(job.key);
                    job
                };
                let tokens = Arc::new(compute(
                    &job.code,
                    &job.language,
                    job.dark,
                    false,
                    job.syntax,
                ));
                let mut state = colors.lock();
                state.running = None;
                if state.pending.is_none() {
                    state.ready = Some((job.key, tokens));
                    state.generation += 1;
                }
                job.ctx
            }
        }
    }
}

fn worker() -> &'static mpsc::Sender<Work> {
    static WORKER: OnceLock<mpsc::Sender<Work>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (sender, jobs) = mpsc::channel::<Work>();
        let _ = std::thread::Builder::new()
            .name("rustidian-highlight".into())
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    let mut ctx = job.run();
                    for job in jobs.try_iter() {
                        ctx = job.run();
                    }
                    ctx.request_repaint();
                }
            });
        sender
    })
}

/// Highlight `job` off the UI thread and repaint once it is ready.
fn queue(job: Job) {
    if !cache().queued.insert(job.key) {
        return;
    }
    if let Err(mpsc::SendError(Work::Block(job))) = worker().send(Work::Block(job)) {
        finish(&job);
    }
}

/// Keep only the latest waiting edit and one completed set of source colors.
/// Full files would otherwise accumulate in the shared code-block cache.
#[derive(Clone, Default)]
pub struct SourceColors(Arc<Mutex<SourceState>>);

#[derive(Default)]
struct SourceState {
    pending: Option<Job>,
    running: Option<u64>,
    ready: Option<(u64, Arc<Vec<Token>>)>,
    generation: u64,
}

impl SourceColors {
    fn lock(&self) -> MutexGuard<'_, SourceState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn generation(&self) -> u64 {
        self.lock().generation
    }

    fn tokens(&self, ui: &egui::Ui, text: &str, extension: &str) -> Arc<Vec<Token>> {
        let Some(language) = grammar(extension) else {
            return Arc::default();
        };
        let dark = ui.visuals().dark_mode;
        let pass = ui.ctx().cumulative_pass_nr();
        let custom = syntax(ui, dark);
        let key = key(text, &language, dark, false, syntax_id(custom));
        if let Some(tokens) = cache().lookup(key, pass) {
            return tokens;
        }
        let mut state = self.lock();
        if let Some((ready, tokens)) = &state.ready
            && *ready == key
        {
            return tokens.clone();
        }
        if state.pending.as_ref().map(|job| job.key).or(state.running) != Some(key) {
            let previous = state.pending.replace(Job {
                key,
                code: text.to_owned(),
                language,
                dark,
                syntax: custom,
                pass,
                ctx: ui.ctx().clone(),
            });
            if previous.is_none() && worker().send(Work::Source(self.clone())).is_err() {
                state.pending = None;
            }
        }
        Arc::default()
    }
}

static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Changes whenever a block's tokens arrive, so a cached layout knows to refresh.
pub fn generation() -> u64 {
    GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn highlights(ui: &egui::Ui, source: &str, parsed: &Markdown) -> Vec<Token> {
    let started = Instant::now();
    let dark = ui.visuals().dark_mode;
    let pass = ui.ctx().cumulative_pass_nr();
    let custom = syntax(ui, dark);
    let syntax = syntax_id(custom);
    // `BUDGET` spans every layout of one frame of this context.
    let spent_id = egui::Id::unique("highlight-budget");
    let budget = ui.ctx().data_mut(|data| {
        let spent = data.get_temp_mut_or_default::<(u64, Duration)>(spent_id);
        if spent.0 != pass {
            *spent = (pass, Duration::ZERO);
        }
        BUDGET.saturating_sub(spent.1)
    });
    let mut result = Vec::new();
    for block in &parsed.code_blocks {
        let Some(range) = block.content_range(source) else {
            continue;
        };
        let Some(language) = grammar(&block.language) else {
            continue;
        };
        let code = &source[range.clone()];
        let key = key(code, &language, dark, false, syntax);
        let cached = cache().lookup(key, pass);
        let tokens = match cached {
            Some(tokens) => tokens,
            None if started.elapsed() < budget && loaded(&language) => {
                let tokens = Arc::new(compute(code, &language, dark, false, custom));
                cache().insert(key, tokens.clone(), pass);
                tokens
            }
            None => {
                queue(Job {
                    key,
                    code: code.to_owned(),
                    language,
                    dark,
                    syntax: custom,
                    pass,
                    ctx: ui.ctx().clone(),
                });
                continue;
            }
        };
        result.extend(tokens.iter().map(|token| Token {
            range: token.range.start + range.start..token.range.end + range.start,
            color: token.color,
        }));
    }
    ui.ctx().data_mut(|data| {
        data.get_temp_mut_or_default::<(u64, Duration)>(spent_id).1 += started.elapsed();
    });
    result
}

/// The grammar name for a fence's language, or `None` for plain text.
fn grammar(language: &str) -> Option<String> {
    let token = language
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let language = match token.as_str() {
        "mjs" | "cjs" | "javascript" => "js",
        "typescript" | "mts" | "cts" => "ts",
        // Fancy-regex excludes Babel; TypeScriptReact handles JSX too.
        "jsx" | "typescriptreact" => "tsx",
        "pyw" | "python" => "py",
        "jsonc" => "json",
        "shell" | "sh" => "bash",
        _ => token.as_str(),
    };
    (!["", "text", "txt", "plain", "plaintext"]
        .iter()
        .any(|plain| language.eq_ignore_ascii_case(plain)))
    .then(|| language.to_owned())
}

/// Run the existing reading grammar on the stylesheet worker, away from the editor.
pub(crate) fn reading_tokens(
    body: &str,
    language: &str,
    dark: bool,
    colors: SyntaxColors,
) -> Vec<Token> {
    let Some(language) = grammar(language) else {
        return Vec::new();
    };
    compute(
        body,
        &language,
        dark,
        true,
        (colors != SyntaxColors::default()).then_some(colors),
    )
}

pub fn code_tokens(ui: &egui::Ui, body: &str, language: &str, reading: bool) -> Vec<Token> {
    let Some(language) = grammar(language) else {
        return Vec::new();
    };
    let dark = ui.visuals().dark_mode;
    let pass = ui.ctx().cumulative_pass_nr();
    let custom = syntax(ui, dark);
    let key = key(body, &language, dark, reading, syntax_id(custom));
    let cached = cache().lookup(key, pass);
    let tokens = cached.unwrap_or_else(|| {
        let tokens = Arc::new(compute(body, &language, dark, reading, custom));
        cache().insert(key, tokens.clone(), pass);
        tokens
    });
    tokens.to_vec()
}

pub fn source_job(
    colors: &SourceColors,
    ui: &egui::Ui,
    text: &str,
    path: &std::path::Path,
    width: f32,
    matched: Option<&Range<usize>>,
) -> egui::text::LayoutJob {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    let tokens = colors.tokens(ui, text, extension);
    let byte = |character| {
        text.char_indices()
            .nth(character)
            .map_or(text.len(), |(byte, _)| byte)
    };
    let matched = matched.map(|range| byte(range.start)..byte(range.end));
    let mut boundaries = vec![0, text.len()];
    for token in tokens.iter() {
        boundaries.extend([token.range.start, token.range.end]);
    }
    if let Some(range) = &matched {
        boundaries.extend([range.start, range.end]);
    }
    boundaries.sort_unstable();
    boundaries.dedup();
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    let mut token = 0;
    for range in boundaries.windows(2) {
        while token < tokens.len() && tokens[token].range.end <= range[0] {
            token += 1;
        }
        let color = tokens
            .get(token)
            .filter(|token| token.range.contains(&range[0]))
            .map_or(ui.visuals().text_color(), |token| token.color);
        job.append(
            &text[range[0]..range[1]],
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::monospace(crate::theme::document_size(ui, 16.0)),
                color,
                background: if matched
                    .as_ref()
                    .is_some_and(|matched| matched.contains(&range[0]))
                {
                    ui.visuals().selection.bg_fill
                } else {
                    Color32::TRANSPARENT
                },
                ..Default::default()
            },
        );
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cold_source_keeps_literal_text_and_eventually_colors_the_latest_edit() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx, true);
        let colors = SourceColors::default();
        let path = std::path::Path::new("edited.rs");
        let text = "let latest = \"سلام\";\r\n";
        let byte = egui::text::ByteIndex(text.find("سلام").unwrap());
        let mut colored = false;
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut first = true;
        while !colored {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                if first {
                    for old in ["let old = 1;", "let middle = 2;"] {
                        let job = source_job(&colors, ui, old, path, 800.0, None);
                        assert_eq!(job.text, old);
                    }
                }
                let job = source_job(&colors, ui, text, path, 800.0, None);
                assert_eq!(job.text, text);
                let color = job.format_at_byte(byte).color;
                if first {
                    assert_eq!(color, ui.visuals().text_color());
                    first = false;
                }
                colored = color == Color32::from_rgb(68, 207, 110);
            });
            output.textures_delta.clear();
            assert!(
                Instant::now() < deadline,
                "latest source colors never arrived"
            );
            if !colored {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    #[test]
    fn reading_and_editing_keep_their_measured_function_and_primitive_colors() {
        let code = "fn main() { let answer: u32 = 42; }\n";
        let ctx = egui::Context::default();
        for dark in [true, false] {
            crate::theme::apply(&ctx, dark);
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let normal = ui.visuals().weak_text_color();
                for reading in [false, true, false] {
                    let tokens = code_tokens(ui, code, "rust", reading);
                    let at = |needle: &str| {
                        let byte = code.find(needle).unwrap();
                        tokens
                            .iter()
                            .find(|token| token.range.contains(&byte))
                            .map_or(normal, |token| token.color)
                    };
                    assert_eq!(
                        at("main"),
                        if reading {
                            if dark {
                                Color32::from_rgb(224, 222, 113)
                            } else {
                                Color32::from_rgb(224, 172, 0)
                            }
                        } else {
                            normal
                        }
                    );
                    assert_eq!(
                        at("u32"),
                        if reading {
                            if dark {
                                Color32::from_rgb(250, 153, 205)
                            } else {
                                Color32::from_rgb(213, 57, 132)
                            }
                        } else {
                            normal
                        }
                    );
                }
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn rust_colors_follow_the_reference_and_keep_strings_comments_and_unicode_literal() {
        let source = "fn outside\n\n~~~rust\nfn main() {\n let answer: u32 = 42;\n let text = r###\"first\nfn pretend **literal** [[Wiki]] π 你好\n\"###;\n /* outer\n let fake = 99;\n */ let live = 3;\n println!(\"hello {answer}\");\n}\n~~~\n";
        for dark in [true, false] {
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, dark);
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let tokens = highlights(ui, source, &Markdown::parse(source));
                let at = |needle: &str| {
                    let byte = source.find(needle).unwrap();
                    tokens
                        .iter()
                        .find(|token| token.range.contains(&byte))
                        .map_or(ui.visuals().weak_text_color(), |token| token.color)
                };
                let keyword = if dark {
                    Color32::from_rgb(250, 153, 205)
                } else {
                    Color32::from_rgb(213, 57, 132)
                };
                let string = if dark {
                    Color32::from_rgb(68, 207, 110)
                } else {
                    Color32::from_rgb(8, 185, 78)
                };
                let comment = if dark {
                    crate::theme::DARK_FAINT
                } else {
                    Color32::from_rgb(171, 171, 171)
                };
                assert_eq!(at("fn main"), keyword);
                assert_eq!(at("let live"), keyword);
                assert_eq!(at("fn pretend"), string);
                assert_eq!(at("let fake"), comment);
                assert_eq!(at("u32"), ui.visuals().weak_text_color());
                assert_eq!(
                    at("println!"),
                    if dark {
                        Color32::from_rgb(83, 223, 221)
                    } else {
                        Color32::from_rgb(0, 191, 188)
                    }
                );
                assert!(!tokens.iter().any(|token| token.range.contains(&0)));
                assert!(
                    tokens
                        .iter()
                        .all(|token| source.get(token.range.clone()).is_some())
                );
                for plain in [
                    "~~~text\nfn plain() {}\n~~~",
                    "~~~missing-language\nfn plain() {}\n~~~",
                ] {
                    assert!(highlights(ui, plain, &Markdown::parse(plain)).is_empty());
                }
            });
            output.textures_delta.clear();
        }
    }

    #[test]
    fn language_files_and_fences_color_real_tokens_without_changing_text() {
        let cases: &[(&[&str], &str, Option<&str>)] = &[
            (
                &["ts", "typescript", "mts", "cts"],
                "const label: string = \"سلام\"; // comment\r\n",
                Some("comment"),
            ),
            (
                &["rs", "rust"],
                "let label = \"سلام\"; // comment\r\n",
                Some("comment"),
            ),
            (
                &["py", "python", "pyw"],
                "label = \"سلام\" # comment\r\n",
                Some("comment"),
            ),
            (
                &["js", "javascript", "mjs", "cjs"],
                "const label = \"سلام\"; // comment\r\n",
                Some("comment"),
            ),
            (
                &["tsx", "jsx", "typescriptreact"],
                "const node = <div title=\"سلام\">hello</div>; // comment\r\n",
                Some("comment"),
            ),
            (&["json", "jsonc"], "{\"label\": \"سلام\"}\r\n", None),
            (
                &["bash", "sh", "shell"],
                "label=\"سلام\" # comment\r\n",
                Some("comment"),
            ),
        ];
        for dark in [true, false] {
            let ctx = egui::Context::default();
            crate::theme::apply(&ctx, dark);
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let string_color = if dark {
                    Color32::from_rgb(68, 207, 110)
                } else {
                    Color32::from_rgb(8, 185, 78)
                };
                let comment_color = if dark {
                    crate::theme::DARK_FAINT
                } else {
                    Color32::from_rgb(171, 171, 171)
                };
                for &(aliases, body, comment) in cases {
                    for &alias in aliases {
                        for language in [
                            alias.to_owned(),
                            format!("{} options", alias.to_ascii_uppercase()),
                        ] {
                            for reading in [false, true] {
                                let tokens = code_tokens(ui, body, &language, reading);
                                let at = |needle: &str| {
                                    let byte = body.find(needle).unwrap();
                                    tokens
                                        .iter()
                                        .find(|token| token.range.contains(&byte))
                                        .map(|token| token.color)
                                };
                                assert_eq!(
                                    at("سلام"),
                                    Some(string_color),
                                    "{language}, reading={reading}"
                                );
                                if let Some(comment) = comment {
                                    assert_eq!(
                                        at(comment),
                                        Some(comment_color),
                                        "{language}, reading={reading}"
                                    );
                                }
                                assert!(
                                    tokens
                                        .iter()
                                        .all(|token| body.get(token.range.clone()).is_some())
                                );
                            }
                            let source = format!("~~~{language}\r\n{body}~~~\r\n");
                            let byte = source.find("سلام").unwrap();
                            let tokens = highlights(ui, &source, &Markdown::parse(&source));
                            assert!(
                                tokens.iter().any(|token| token.range.contains(&byte)
                                    && token.color == string_color),
                                "{language}"
                            );
                        }
                        let path = std::path::PathBuf::from(format!(
                            "example.{}",
                            alias.to_ascii_uppercase()
                        ));
                        let colors = SourceColors::default();
                        let job = source_job(&colors, ui, body, &path, 800.0, None);
                        assert_eq!(
                            job.text, body,
                            "{alias}: CRLF/Unicode source must stay literal"
                        );
                        let byte = body.find("سلام").unwrap();
                        assert_eq!(
                            job.format_at_byte(egui::text::ByteIndex(byte)).color,
                            string_color,
                            "{alias}"
                        );
                    }
                }
            });
            output.textures_delta.clear();
        }
    }

    fn scope_foreground(theme: &Theme, scope: &str) -> Option<Color> {
        theme
            .scopes
            .iter()
            .find(|item| item.scope == scope.parse().unwrap())
            .and_then(|item| item.style.foreground)
    }

    #[test]
    fn cache_keys_track_the_custom_syntax_theme() {
        let first = SyntaxColors {
            string: Some(Color32::from_rgb(1, 2, 3)),
            ..Default::default()
        };
        let second = SyntaxColors {
            string: Some(Color32::from_rgb(4, 5, 6)),
            ..Default::default()
        };
        assert_eq!(syntax_id(Some(first)), syntax_id(Some(first)));
        assert_ne!(syntax_id(Some(first)), syntax_id(Some(second)));
        assert_ne!(syntax_id(Some(first)), syntax_id(None));
        let built_in = key("code", "rust", true, false, syntax_id(None));
        assert_eq!(
            built_in,
            key("code", "rust", true, false, syntax_id(None)),
            "the built-in theme keeps a stable key"
        );
        assert_ne!(
            built_in,
            key("code", "rust", true, false, syntax_id(Some(first))),
            "a custom theme cannot reuse built-in tokens"
        );
        assert_ne!(
            built_in,
            key("other", "rust", true, false, syntax_id(None)),
            "content still distinguishes keys"
        );
    }

    #[test]
    fn custom_roles_recolor_only_the_scopes_they_name() {
        let custom = SyntaxColors {
            comment: Some(Color32::from_rgb(9, 9, 9)),
            property: Some(Color32::from_rgb(8, 8, 8)),
            ..Default::default()
        };
        let themed = palette(true, false, Some(&custom));
        let base = palette(true, false, None);
        assert_eq!(
            scope_foreground(&themed, "comment"),
            Some(color(Color32::from_rgb(9, 9, 9)))
        );
        for scope in [
            "string",
            "constant.numeric",
            "keyword, storage.type, storage.modifier",
            "keyword.operator",
        ] {
            assert_eq!(
                scope_foreground(&themed, scope),
                scope_foreground(&base, scope),
                "{scope} keeps its reference color when the theme omits the role"
            );
        }
        let property_scopes = "variable.other.property, entity.other.attribute-name, \
                 support.type.property-name, meta.property-name";
        assert_eq!(
            scope_foreground(&themed, property_scopes),
            Some(color(Color32::from_rgb(8, 8, 8))),
            "roles with no built-in scope extend the theme"
        );
        assert!(
            scope_foreground(&base, property_scopes).is_none(),
            "the built-in theme gains no scopes"
        );
        assert_eq!(
            themed.settings.foreground, base.settings.foreground,
            "--code-normal left unset keeps the muted fallback"
        );
        let normal = SyntaxColors {
            normal: Some(Color32::from_rgb(7, 7, 7)),
            ..Default::default()
        };
        let themed = palette(true, false, Some(&normal));
        assert_eq!(
            themed.settings.foreground,
            Some(color(Color32::from_rgb(7, 7, 7))),
            "--code-normal becomes the theme foreground"
        );
        assert_eq!(
            normal_color(true, Some(&normal)),
            Color32::from_rgb(7, 7, 7)
        );
        assert_eq!(normal_color(true, None), crate::theme::DARK_MUTED);
        assert_eq!(normal_color(false, None), crate::theme::LIGHT_MUTED);

        let translucent = SyntaxColors {
            string: Some(Color32::from_rgba_unmultiplied(255, 0, 0, 128)),
            ..Default::default()
        };
        assert_eq!(
            scope_foreground(&palette(true, false, Some(&translucent)), "string"),
            Some(Color {
                r: 255,
                g: 0,
                b: 0,
                a: 128
            }),
            "custom syntax alpha stays translucent instead of darkening"
        );
    }

    #[test]
    fn a_custom_function_color_applies_in_editing_and_reading() {
        let custom = SyntaxColors {
            function: Some(Color32::from_rgb(6, 6, 6)),
            ..Default::default()
        };
        for reading in [false, true] {
            let themed = palette(true, reading, Some(&custom));
            assert_eq!(
                scope_foreground(&themed, "entity.name.function"),
                Some(color(Color32::from_rgb(6, 6, 6)))
            );
        }
        let base = palette(true, false, None);
        assert!(
            scope_foreground(&base, "entity.name.function").is_none(),
            "editing keeps no function color without a custom role"
        );
    }
}
