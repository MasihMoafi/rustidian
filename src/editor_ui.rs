use eframe::egui::{
    self, Color32, FontFamily, FontId, Key, RichText, Stroke, TextEdit,
    text::{CCursor, CCursorRange, LayoutJob},
    widgets::text_edit::TextEditState,
};
use rustidian::{
    editor::{
        Markdown, complete_link, expanding_paragraph_range_at, find_matches, link_at,
        link_completion, replace_matches, wrap,
    },
    highlight::Color,
    search::FileMatcher,
    tab::Tab,
};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::Arc,
};

#[derive(Default)]
pub struct Find {
    pub open: bool,
    pub focus: bool,
    query: String,
    replace: String,
    replacing: bool,
    selected: usize,
    restore: Option<Range<usize>>,
    /// Scroll to a newly selected match without moving focus out of Find.
    scroll_to_match: Option<usize>,
    /// When the closed bar began waiting for the editor to take focus.
    restore_since: Option<f64>,
}

impl Find {
    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn take_scroll_to_match(&mut self) -> Option<usize> {
        self.scroll_to_match.take()
    }
}

struct LinkCandidate {
    label: String,
    target: String,
    block: Option<(std::path::PathBuf, rustidian::structure::Block)>,
}

impl LinkCandidate {
    fn probe(&self) -> String {
        self.block.as_ref().map_or_else(
            || self.target.clone(),
            |(path, block)| {
                format!(
                    "unmarked-block:{}:{}:{}",
                    path.display(),
                    block.range.start,
                    block.range.end
                )
            },
        )
    }
}

pub struct BlockCompletion {
    pub tab: u64,
    pub path: std::path::PathBuf,
    pub block: rustidian::structure::Block,
    pub completion: rustidian::editor::LinkCompletion,
    pub prefix: String,
}

fn link_candidates(
    vault: Option<&rustidian::vault::Vault>,
    document: &rustidian::vault::Document,
    completion: &rustidian::editor::LinkCompletion,
    files: &mut FileMatcher,
    open_notes: &[(&std::path::Path, &str)],
) -> Vec<LinkCandidate> {
    let query = &completion.query;
    let Some((note, fragment)) = query.split_once('#') else {
        return files
            .rank_links(query, 8)
            .into_iter()
            .map(|path| LinkCandidate {
                label: rustidian::paths::display_path(&path),
                target: rustidian::paths::wiki_destination(&path),
                block: None,
            })
            .collect();
    };
    let Some(vault) = vault else {
        return Vec::new();
    };
    let path = vault.resolve(&document.path, note).or_else(|| {
        let query = note.trim().to_lowercase();
        let mut matches = vault.notes.iter().filter(|note| {
            note.aliases
                .iter()
                .any(|alias| alias.to_lowercase() == query)
        });
        let path = matches.next()?.path.clone();
        matches.next().is_none().then_some(path)
    });
    let Some(path) = path else {
        return Vec::new();
    };
    let text = if path == document.path {
        document.text.as_str()
    } else if let Some(text) = open_notes
        .iter()
        .find_map(|(candidate, text)| (*candidate == path.as_path()).then_some(*text))
    {
        text
    } else if let Some(note) = vault.notes.iter().find(|note| note.path == path) {
        note.text.as_str()
    } else {
        return Vec::new();
    };
    let prefix = if note.trim().is_empty() {
        String::new()
    } else {
        rustidian::paths::wiki_destination(&path)
    };
    if let Some(query) = fragment.strip_prefix('^') {
        let query = query.trim().to_lowercase();
        let mut matches: Vec<_> = rustidian::structure::blocks(text)
            .into_iter()
            .filter(|block| {
                !(path == document.path
                    && block.range.start < completion.range.end
                    && block.range.end > completion.range.start)
            })
            .filter(|block| {
                block.label.to_lowercase().contains(&query)
                    || block
                        .id
                        .as_ref()
                        .is_some_and(|id| id.to_lowercase().contains(&query))
            })
            .collect();
        matches.sort_by_key(|block| {
            let id = block.id.as_deref().unwrap_or_default().to_lowercase();
            if block.id.is_none() {
                3
            } else if id == query {
                0
            } else if id.starts_with(&query) {
                1
            } else if id.contains(&query) {
                2
            } else {
                3
            }
        });
        return matches
            .into_iter()
            .take(8)
            .map(|block| {
                let label: String = block.label.chars().take(100).collect();
                if let Some(id) = &block.id {
                    LinkCandidate {
                        label: if label.contains(&format!("^{id}")) {
                            label
                        } else {
                            format!("{label}  ^{id}")
                        },
                        target: format!("{prefix}#^{id}"),
                        block: None,
                    }
                } else {
                    LinkCandidate {
                        label,
                        target: format!("{prefix}#^"),
                        block: Some((path.clone(), block)),
                    }
                }
            })
            .collect();
    }
    let query = fragment.trim().to_lowercase();
    let mut seen = HashSet::new();
    rustidian::structure::outline(text)
        .into_iter()
        .map(|heading| heading.title)
        .filter(|anchor| {
            anchor.to_lowercase().contains(&query)
                && !anchor.contains("]]")
                && !anchor.contains('|')
                && seen.insert(anchor.clone())
        })
        .take(8)
        .map(|label| LinkCandidate {
            target: format!("{prefix}#{label}"),
            label,
            block: None,
        })
        .collect()
}

#[derive(Default)]
pub struct Editor {
    pub jump: Option<usize>,
    pub reveal: Option<(u64, Range<usize>)>,
    pub focus: bool,
    pub error: Option<String>,
    pending_edit: Option<PendingEdit>,
    selection: Option<(u64, CCursorRange)>,
    source: String,
    /// Bumped whenever `source` is replaced, so a cached layout can name its text.
    source_version: u64,
    plain_text: bool,
    source_colors: crate::syntax::SourceColors,
    parsed: Markdown,
    sections: rustidian::folding::Sections,
    layout_cache: Option<LayoutCache>,
    tables: crate::table_ui::Tables,
    completion_key: String,
    completion_selected: usize,
    completion_dismissed: bool,
    completion_popup: Option<(egui::Id, egui::Rect)>,
    pub block_completion: Option<BlockCompletion>,
    pub embed_actions: Vec<crate::page_preview::Action>,
    embed_cache: egui_commonmark::CommonMarkCache,
    focus_range: Option<(egui::Id, CCursorRange)>,
    image_cursor: Option<(usize, usize)>,
    image_cursor_time: f64,
    pressed_link: Option<(u64, egui::PointerButton, String)>,
    /// The release of a right-click that opened the note menu, held back from egui.
    menu_release: bool,
    /// Text the note menu asked the sidebar search to find.
    pub search_request: Option<String>,
    deferred_input: Option<(u64, Vec<egui::Event>)>,
}

/// Where a right-click opens the note's own menu before egui sees it: egui's
/// press would first place the caret and drop the selection the menu acts on.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum MenuArea {
    #[default]
    Editor,
    Reading,
    /// A control inside the note with a menu of its own, such as a formula.
    Native,
}

#[derive(Clone)]
struct MenuTarget {
    rect: egui::Rect,
    layer: egui::LayerId,
    area: MenuArea,
}

fn menu_targets_id() -> egui::Id {
    egui::Id::unique("note-menu-targets")
}

fn menu_click_id() -> egui::Id {
    egui::Id::unique("note-menu-click")
}

/// Let a right-click inside `rect` open the menu of `area` in the next frame.
pub fn menu_target(ui: &egui::Ui, rect: egui::Rect, area: MenuArea) {
    let rect = rect.intersect(ui.clip_rect());
    if rect.is_positive() {
        let target = MenuTarget {
            rect,
            layer: ui.layer_id(),
            area,
        };
        ui.ctx().data_mut(|data| {
            data.get_temp_mut_or_default::<Vec<MenuTarget>>(menu_targets_id())
                .push(target)
        });
    }
}

/// The right-click held back for `area` in this frame, if any.
pub fn take_menu_click(ctx: &egui::Context, area: MenuArea) -> Option<egui::Pos2> {
    let frame = ctx.cumulative_frame_nr();
    ctx.data_mut(|data| {
        let (pos, owner, at) = data.get_temp::<(egui::Pos2, MenuArea, u64)>(menu_click_id())?;
        if at == frame && owner != area {
            return None;
        }
        data.remove::<(egui::Pos2, MenuArea, u64)>(menu_click_id());
        (at == frame).then_some(pos)
    })
}

type Histories = HashMap<std::path::PathBuf, TextEditState>;

fn selection_drag_id(id: egui::Id) -> egui::Id {
    id.with("selection-drag")
}

#[derive(Clone)]
struct ActiveLineFreeze {
    line: Option<Range<usize>>,
    released_at: Option<f64>,
}

fn active_line_freeze_id(id: egui::Id) -> egui::Id {
    id.with("active-line-freeze")
}

const ACTIVE_LINE_CLICK_FREEZE: f64 = 0.3;

/// True while a primary drag that started inside the note editor is held, the
/// gesture that extends a text selection. Read by the document scroller.
pub fn selection_dragging(ctx: &egui::Context, id: egui::Id) -> bool {
    ctx.data(|data| data.get_temp::<bool>(selection_drag_id(id)))
        .unwrap_or(false)
}

fn histories(root: &std::path::Path) -> egui::Id {
    egui::Id::unique(("document-edit-histories", root))
}

pub fn document_history(
    ctx: &egui::Context,
    root: &std::path::Path,
    path: &std::path::Path,
) -> TextEditState {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Histories>(histories(root))
            .entry(path.to_owned())
            .or_default()
            .clone()
    })
}

pub fn clear_layout_history(ctx: &egui::Context, root: &std::path::Path) {
    let states = ctx.data(|data| {
        data.get_temp::<Histories>(histories(root))
            .unwrap_or_default()
    });
    for mut state in states.into_values() {
        let mut history = state.undoer();
        history.clear_markers();
        state.set_undoer(history);
    }
}

pub fn record_document_edit(
    ctx: &egui::Context,
    root: &std::path::Path,
    before: &rustidian::vault::Document,
    after: &rustidian::vault::Document,
) {
    let mut state = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Histories>(histories(root))
            .entry(before.path.clone())
            .or_default()
            .clone()
    });
    let range = state
        .cursor
        .char_range()
        .unwrap_or_else(|| CCursorRange::one(CCursor::new(0)));
    let mut undoer = state.undoer();
    undoer.add_undo(&(range, before.text.clone()));
    undoer.feed_state(ctx.input(|input| input.time), &(range, after.text.clone()));
    undoer.add_undo(&(range, after.text.clone()));
    state.set_undoer(undoer);
}

pub fn relocate_histories(
    ctx: &egui::Context,
    root: &std::path::Path,
    from: &std::path::Path,
    to: &std::path::Path,
) {
    ctx.data_mut(|data| {
        let entries = data.get_temp_mut_or_default::<Histories>(histories(root));
        let moving: Vec<_> = entries
            .keys()
            .filter(|path| path.starts_with(from))
            .cloned()
            .collect();
        for path in moving {
            if let Some(state) = entries.remove(&path) {
                entries.insert(rustidian::paths::moved_path(&path, from, to, true), state);
            }
        }
    });
    crate::table_layout::relocate(ctx, from, to);
}

pub fn clear_document_history(ctx: &egui::Context, root: &std::path::Path, path: &std::path::Path) {
    let state = ctx.data_mut(|data| {
        data.get_temp_mut_or_default::<Histories>(histories(root))
            .get(path)
            .cloned()
    });
    if let Some(mut state) = state {
        state.clear_undoer();
    }
}

struct PendingEdit {
    tab: u64,
    path: std::path::PathBuf,
    source: String,
    operation: Edit,
    selection: Option<CCursorRange>,
}

enum Edit {
    Highlight(Color),
    NativeHighlight(rustidian::highlight::NativeColor),
    Insert { text: String, caret_back: usize },
    Wrap(&'static str, &'static str),
    Heading(usize),
}

/// The note menu's formatting, in Obsidian's order: label, shortcut, markers.
pub(crate) const FORMATS: [(&str, &str, &str, &str); 6] = [
    ("Bold", "Ctrl+B", "**", "**"),
    ("Italic", "Ctrl+I", "*", "*"),
    ("Strikethrough", "", "~~", "~~"),
    ("Highlight", "Ctrl+Shift+H", "==", "=="),
    ("Code", "", "`", "`"),
    ("Link", "", "[[", "]]"),
];

#[derive(Clone, PartialEq)]
struct LiveImage {
    range: Range<usize>,
    block: Option<Range<usize>>,
    uri: String,
    size: egui::Vec2,
    math: Option<usize>,
    note: Option<crate::note_embed_ui::Embed>,
    html: Option<String>,
    alt: String,
}

// Keep the original allocation alive so its pointer identifies the font
// layout safely. One cached value bounds memory while avoiding row/mesh
// cloning again on idle frames and repeated layout passes during typing.
/// Names the statements of the editor's frame that took long (5 Nov: one frame of a note with
/// many links froze for 80 s outside every timed step). `at(line)` charges the time since the
/// last call to the lines before `line`; the report is printed when the frame is dropped.
pub(crate) struct Checkpoints {
    start: std::time::Instant,
    last: std::time::Instant,
    slow: Vec<(u32, u128)>,
}

impl Checkpoints {
    pub(crate) fn new() -> Self {
        let now = std::time::Instant::now();
        Self {
            start: now,
            last: now,
            slow: Vec::new(),
        }
    }

    pub(crate) fn at(&mut self, line: u32) {
        let now = std::time::Instant::now();
        let took = (now - self.last).as_micros();
        self.last = now;
        if took > 100_000 {
            self.slow.push((line, took));
        }
    }
}

impl Drop for Checkpoints {
    fn drop(&mut self) {
        if self.start.elapsed() > std::time::Duration::from_millis(200) {
            for (line, took) in &self.slow {
                eprintln!(
                    "slow: editor show spent {} ms before line {line}",
                    took / 1000
                );
            }
        }
    }
}

/// Run `work`; a step that takes over 200 ms is named on stderr with the note's size, so a
/// large note that stalls shows which step it is (5 Nov: a 611 KB note froze for 83 s).
pub(crate) fn slow<T>(step: &str, bytes: usize, work: impl FnOnce() -> T) -> T {
    let started = std::time::Instant::now();
    let result = work();
    let elapsed = started.elapsed();
    if elapsed > std::time::Duration::from_millis(200) {
        eprintln!(
            "slow: {step} took {} ms ({bytes} bytes)",
            elapsed.as_millis()
        );
    }
    result
}

/// The last galley with everything it was built from. Rebuilding the layout
/// job for an unchanged note costs milliseconds in a large note, so a frame
/// without edits (or a second layouter call in the same frame) reuses it.
struct LayoutCache {
    key: LayoutKey,
    /// The font layout before folds, tables and images reshape it, by
    /// paragraph: an edit lays out only the paragraphs it changed.
    paragraphs: egui::text::ParagraphLayout,
    galley: Arc<egui::Galley>,
}

#[derive(Clone, PartialEq)]
struct LayoutKey {
    version: u64,
    width: f32,
    live: bool,
    plain_text: bool,
    path: std::path::PathBuf,
    active_line: Option<Range<usize>>,
    matched: Option<Range<usize>>,
    images: Vec<LiveImage>,
    hidden: Vec<Range<usize>>,
    tables: Vec<crate::table_ui::Placement>,
    theme: ThemeKey,
    syntax: u64,
    /// Galleys point into the font atlas; a new atlas or scale needs new ones.
    fonts: (u64, f32),
}

/// Everything `layout` reads from the theme.
#[derive(Clone, PartialEq)]
struct ThemeKey {
    style: usize,
    dark: bool,
    scale: f32,
    line_height: f32,
    text: Color32,
    weak: Color32,
    code_background: Color32,
    accent: Color32,
    /// Custom-theme roles coloring inline text and code; `None` on built-ins.
    roles: Option<crate::theme::custom::ColorRoles>,
}

impl ThemeKey {
    fn new(ui: &egui::Ui) -> Self {
        let visuals = ui.visuals();
        Self {
            style: Arc::as_ptr(&ui.ctx().global_style()) as usize,
            dark: visuals.dark_mode,
            scale: crate::theme::document_size(ui, 1.0),
            line_height: crate::theme::document_line_height(ui),
            text: visuals.text_color(),
            weak: visuals.weak_text_color(),
            code_background: visuals.code_bg_color,
            accent: visuals.hyperlink_color,
            roles: crate::theme::custom_roles(ui.ctx(), visuals.dark_mode),
        }
    }
}

struct Decorations<'a> {
    live: bool,
    active_line: Option<&'a Range<usize>>,
    matched: Option<&'a Range<usize>>,
    images: &'a [LiveImage],
}

/// Index the final wrapped rows once; decoration lookups must not rescan the galley.
struct PositionedText<'a> {
    output: &'a egui::text_edit::TextEditOutput,
    row_ends: Vec<usize>,
}

impl<'a> PositionedText<'a> {
    fn new(output: &'a egui::text_edit::TextEditOutput) -> Self {
        let mut character = 0;
        let row_ends = output
            .galley
            .rows
            .iter()
            .map(|row| {
                character += row.char_count_excluding_newline().0;
                let end = character;
                character += usize::from(row.ends_with_newline);
                end
            })
            .collect();
        Self { output, row_ends }
    }

    // Decoration positions prefer the preceding row at a soft-wrap boundary,
    // exactly as CCursor::new does. Interactive caret affinity stays in egui.
    fn at(&self, character: usize) -> egui::Rect {
        let row = self
            .row_ends
            .partition_point(|&end| end < character)
            .min(self.row_ends.len().saturating_sub(1));
        self.at_row(character, row)
    }

    /// Like `at`, but a soft-wrap boundary belongs to the following row, where
    /// an inline image that begins there is laid out.
    fn at_start(&self, character: usize) -> egui::Rect {
        let rows = &self.output.galley.rows;
        let mut row = self
            .row_ends
            .partition_point(|&end| end < character)
            .min(self.row_ends.len().saturating_sub(1));
        if self.row_ends.get(row) == Some(&character)
            && rows
                .get(row)
                .is_some_and(|placed| !placed.ends_with_newline)
            && row + 1 < rows.len()
        {
            row += 1;
        }
        self.at_row(character, row)
    }

    fn at_row(&self, character: usize, row: usize) -> egui::Rect {
        let Some(placed) = self.output.galley.rows.get(row) else {
            return egui::Rect::ZERO;
        };
        let start = if row == 0 {
            0
        } else {
            self.row_ends[row - 1] + usize::from(self.output.galley.rows[row - 1].ends_with_newline)
        };
        let x = placed.pos.x + placed.x_offset((character - start).into());
        egui::Rect::from_min_max(egui::pos2(x, placed.min_y()), egui::pos2(x, placed.max_y()))
    }
}

fn embedded_images(
    ui: &egui::Ui,
    text: &str,
    vault: Option<&rustidian::vault::Vault>,
    from: &std::path::Path,
    maths: &[rustidian::math::Span],
) -> Vec<LiveImage> {
    if !text.contains("![") && !rustidian::html_layout::has_image_tag(text) {
        return Vec::new();
    }
    let width_limit = (ui.available_width() - 4.0).max(1.0);
    rustidian::assets::embedded_images(text)
        .into_iter()
        .filter_map(|image| {
            if text[image.range.clone()].starts_with("![[")
                && crate::note_embed_ui::is_note(&image.target)
            {
                return None;
            }
            if maths.iter().any(|math| {
                math.range.start < image.range.end && math.range.end > image.range.start
            }) {
                return None;
            }
            if text[image.range.clone()].contains('\n') {
                return None;
            }
            let uri = rustidian::assets::image_uri(vault, from, &image.target)
                .unwrap_or_else(|| format!("rust-missing-image:{}", image.target));
            let mut failed = false;
            let natural = match ui
                .ctx()
                .try_load_image(&uri, egui::load::SizeHint::Width(width_limit.ceil() as u32))
            {
                Ok(egui::load::ImagePoll::Ready { image }) => {
                    egui::vec2(image.size[0] as f32, image.size[1] as f32)
                }
                Ok(egui::load::ImagePoll::Pending { size: Some(size) }) => size,
                Err(_) => {
                    failed = true;
                    egui::vec2(240.0, 26.0)
                }
                _ => egui::vec2(image.width.unwrap_or(180.0), image.height.unwrap_or(120.0)),
            };
            let width = if image.html {
                rustidian::html_layout::tokens(&text[image.range.clone()])
                    .into_iter()
                    .find_map(|token| match token {
                        rustidian::html_layout::Token::Tag(tag) => tag.length("width", width_limit),
                        _ => None,
                    })
            } else {
                image.width
            };
            let size = if failed || uri.starts_with("rust-missing-image:") {
                egui::vec2(width_limit.min(240.0), 26.0)
            } else {
                crate::media_ui::size(natural, width, image.height, width_limit)
            };
            Some(LiveImage {
                range: image.range,
                block: None,
                uri: if failed {
                    format!("rust-missing-image:{}", image.target)
                } else {
                    uri
                },
                size,
                html: None,
                alt: image.alt,
                math: None,
                note: None,
            })
        })
        .collect()
}

fn live_images(
    ui: &egui::Ui,
    text: &str,
    vault: Option<&rustidian::vault::Vault>,
    from: &std::path::Path,
    parsed: &Markdown,
    active_line: Option<&Range<usize>>,
    open_notes: &[(&std::path::Path, &str)],
) -> Vec<LiveImage> {
    let mut images = embedded_images(ui, text, vault, from, &parsed.maths);
    let blocks = &parsed.html_blocks;
    images.retain(|image| {
        !blocks
            .iter()
            .any(|block| block.range.contains(&image.range.start))
            && !rustidian::assets::is_video(std::path::Path::new(
                image
                    .uri
                    .strip_prefix("rust-missing-image:")
                    .unwrap_or(&image.uri),
            ))
    });
    let width = (ui.available_width() - 4.0).max(1.0);
    for block in blocks {
        if active_line
            .is_some_and(|line| line.start < block.range.end && line.end >= block.range.start)
        {
            continue;
        }
        let first_end = text[block.range.clone()]
            .find('\n')
            .map_or(block.range.end, |offset| block.range.start + offset);
        let source = text[block.range.clone()].to_owned();
        let source = if parsed
            .html_right
            .iter()
            .any(|range| range.contains(&block.range.start))
        {
            format!("<div align='right'>\n\n{source}\n\n</div>")
        } else if parsed
            .html_centered
            .iter()
            .any(|range| range.contains(&block.range.start))
        {
            format!("<div align='center'>\n\n{source}\n\n</div>")
        } else {
            source
        };
        let id = ui.make_persistent_id((
            "live-html",
            from,
            block.range.start,
            width.to_bits(),
            ui.visuals().dark_mode,
        ));
        images.push(LiveImage {
            range: block.range.start..first_end,
            block: Some(block.range.clone()),
            uri: String::new(),
            size: egui::vec2(width, crate::preview::fragment_height(ui.ctx(), id)),
            math: None,
            note: None,
            html: Some(source),
            alt: String::new(),
        });
    }
    for image in rustidian::assets::embedded_images(text) {
        if !rustidian::assets::is_video(std::path::Path::new(&image.target))
            || image.html
            || active_line
                .is_some_and(|line| line.start < image.range.end && line.end >= image.range.start)
        {
            continue;
        }
        let target = image.target.replace('&', "&amp;").replace('"', "&quot;");
        let first_end = text[image.range.clone()]
            .find('\n')
            .map_or(image.range.end, |offset| image.range.start + offset);
        let id = ui.make_persistent_id((
            "live-html",
            from,
            image.range.start,
            width.to_bits(),
            ui.visuals().dark_mode,
        ));
        images.push(LiveImage {
            range: image.range.start..first_end,
            block: Some(image.range),
            uri: String::new(),
            size: egui::vec2(width, crate::preview::fragment_height(ui.ctx(), id)),
            math: None,
            note: None,
            html: Some(format!("<video src=\"{target}\"></video>")),
            alt: image.alt,
        });
    }
    if let Some(vault) = vault {
        let mut occurrences = HashMap::new();
        for image in rustidian::assets::embedded_images(text) {
            if !text[image.range.clone()].starts_with("![[")
                || !crate::note_embed_ui::is_note(&image.target)
                || parsed.maths.iter().any(|math| {
                    math.range.start < image.range.end && math.range.end > image.range.start
                })
            {
                continue;
            }
            let occurrence = occurrences.entry(image.target.clone()).or_insert(0usize);
            let id = ui.make_persistent_id(("note-embed", from, &image.target, *occurrence));
            *occurrence += 1;
            let width = (ui.available_width() - 4.0).max(1.0);
            images.push(LiveImage {
                range: image.range,
                block: None,
                uri: String::new(),
                html: None,
                alt: String::new(),
                math: None,
                size: egui::vec2(width, crate::note_embed_ui::height(ui.ctx(), id, width)),
                note: Some(crate::note_embed_ui::Embed {
                    id,
                    source: crate::note_embed_ui::resolve(
                        vault,
                        from,
                        text,
                        open_notes,
                        from,
                        &image.target,
                    ),
                    target: image.target,
                }),
            });
        }
    }
    for block in &parsed.code_blocks {
        if !block.language.eq_ignore_ascii_case("mermaid")
            || active_line
                .is_some_and(|line| line.start < block.range.end && line.end >= block.range.start)
        {
            continue;
        }
        let Some(closing) = &block.closing else {
            continue;
        };
        let body = &text[(block.opening.end + 1).min(closing.start)..closing.start];
        if let Ok(Some((uri, size))) = crate::diagrams::image(ui, body) {
            images.push(LiveImage {
                range: block.opening.clone(),
                block: Some(block.range.clone()),
                uri,
                size,
                html: None,
                alt: String::new(),
                math: None,
                note: None,
            });
        }
    }
    for (ordinal, math) in parsed.maths.iter().enumerate() {
        if parsed
            .callouts
            .iter()
            .any(|callout| callout.header.contains(&math.range.start))
        {
            continue;
        }
        if active_line
            .is_some_and(|line| line.start < math.range.end && line.end >= math.range.start)
        {
            continue;
        }
        // Inline line breaks cannot be collapsed without moving editing positions.
        if !math.display && text[math.range.clone()].contains('\n') {
            continue;
        }
        let style = parsed
            .spans
            .get(
                parsed
                    .spans
                    .partition_point(|span| span.range.end <= math.range.start),
            )
            .filter(|span| span.range.contains(&math.range.start))
            .map(|span| span.style)
            .unwrap_or_default();
        let color = if let Some([r, g, b, a]) = style.html.color {
            Color32::from_rgba_unmultiplied(r, g, b, a)
        } else if style.link {
            crate::theme::accent(ui)
        } else if style.heading > 0 {
            crate::theme::heading(ui, style.heading)
        } else if style.strong {
            crate::theme::bold_text(ui)
        } else if style.italic {
            crate::theme::italic_text(ui)
        } else if style.quote {
            crate::theme::blockquote_text(ui)
        } else {
            ui.visuals().text_color()
        };
        if let Ok(Some(formula)) = crate::math_ui::image(
            ui,
            &math.formula,
            math.display,
            crate::theme::prose_size(ui, style.heading),
            color,
        ) {
            let scale = (ui.available_width().max(1.0) / formula.size.x).min(1.0);
            let opening_end = text[math.range.clone()]
                .find('\n')
                .map_or(math.range.end, |offset| math.range.start + offset);
            images.push(LiveImage {
                range: if math.display {
                    math.range.start..opening_end
                } else {
                    math.range.clone()
                },
                block: math.display.then(|| math.range.clone()),
                uri: formula.uri,
                size: formula.size * scale,
                html: None,
                alt: String::new(),
                math: Some(ordinal),
                note: None,
            });
        }
    }
    images.sort_by_key(|image| image.range.start);
    images
}

pub fn match_preview(ui: &mut egui::Ui, preview: &rustidian::query::Preview) -> egui::Response {
    let normal = egui::TextFormat {
        font_id: FontId::proportional(12.0),
        color: ui.visuals().text_color(),
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    job.append(&preview.before, 0.0, normal.clone());
    job.append(
        &preview.matched,
        0.0,
        egui::TextFormat {
            background: ui.visuals().selection.bg_fill,
            color: crate::theme::accent(ui),
            ..normal.clone()
        },
    );
    job.append(&preview.after, 0.0, normal);
    ui.add(egui::Label::new(job).selectable(false).truncate())
}

pub fn find_bar(ui: &mut egui::Ui, find: &mut Find, tab: &mut Tab, id: egui::Id) {
    if !find.open {
        return;
    }
    let mut matches = find_matches(&tab.document.text, &find.query);
    find.selected = find.selected.min(matches.len().saturating_sub(1));
    let mut select = false;
    crate::theme::control_row(ui, |ui| {
        crate::ui_probe::record(ui.ctx(), "find-bar", ui.max_rect());
        let label = ui.add_sized(
            egui::vec2(
                crate::theme::space::XXL + crate::theme::space::S,
                crate::theme::space::CONTROL,
            ),
            egui::Label::new(RichText::new("Find").size(14.0)),
        );
        let response = ui.add(crate::theme::text_field(
            TextEdit::singleline(&mut find.query)
                .id_salt("find-note")
                .desired_width(220.0),
        ));
        crate::ui_probe::record(ui.ctx(), "find-input", response.rect);
        crate::ui_probe::record(ui.ctx(), "find-label", label.rect);
        if find.focus {
            response.request_focus();
            find.focus = false;
            if !find.query.is_empty() {
                select = true;
            }
        }
        if response.changed() {
            matches = find_matches(&tab.document.text, &find.query);
            find.selected = 0;
            select = true;
        }
        ui.label(
            RichText::new(if matches.is_empty() {
                "No results".into()
            } else {
                format!("{} / {}", find.selected + 1, matches.len())
            })
            .size(14.0)
            .weak(),
        );
        let previous = crate::theme::icon_button(ui, crate::theme::Icon::Back, "Previous match");
        crate::ui_probe::record(ui.ctx(), "find-previous", previous.rect);
        if previous.clicked() && !matches.is_empty() {
            find.selected = (find.selected + matches.len() - 1) % matches.len();
            select = true;
        }
        let next = crate::theme::icon_button(ui, crate::theme::Icon::Forward, "Next match");
        crate::ui_probe::record(ui.ctx(), "find-next", next.rect);
        if (next.clicked()
            || response.has_focus()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)))
            && !matches.is_empty()
        {
            find.selected = (find.selected + 1) % matches.len();
            select = true;
        }
        ui.toggle_value(&mut find.replacing, "Replace");
        if crate::theme::icon_button(ui, crate::theme::Icon::Close, "Close find").clicked()
            || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            find.open = false;
            select = true;
            ui.memory_mut(|m| m.request_focus(id));
        }
    });
    if find.open
        && let Some(range) = matches.get(find.selected)
    {
        let text = &tab.document.text;
        let start = text
            .char_indices()
            .nth(range.start)
            .map_or(text.len(), |(i, _)| i);
        let end = start
            + text[start..]
                .char_indices()
                .nth(range.len())
                .map_or(text.len() - start, |(i, _)| i);
        let preview = rustidian::query::Preview::from_match(text, start..end, 48);
        ui.horizontal(|ui| {
            ui.add_space(crate::theme::space::S);
            let line = match_preview(ui, &preview);
            crate::ui_probe::record(ui.ctx(), "find-preview", line.rect);
        });
    }
    if find.replacing {
        crate::theme::control_row(ui, |ui| {
            ui.add_sized(
                egui::vec2(
                    crate::theme::space::XXL + crate::theme::space::S,
                    crate::theme::space::CONTROL,
                ),
                egui::Label::new(RichText::new("With").size(14.0)),
            );
            ui.add(crate::theme::text_field(
                TextEdit::singleline(&mut find.replace).desired_width(220.0),
            ));
            if ui
                .add_enabled(!matches.is_empty(), egui::Button::new("Replace"))
                .clicked()
                && let Some(range) = matches.get(find.selected)
            {
                replace_chars(&mut tab.document.text, range.clone(), &find.replace);
                tab.edited();
            }
            if ui
                .add_enabled(!matches.is_empty(), egui::Button::new("Replace all"))
                .clicked()
                && replace_matches(&mut tab.document.text, &matches, &find.replace)
            {
                tab.edited();
            }
        });
    }
    if select {
        let matches = find_matches(&tab.document.text, &find.query);
        if let Some(range) = matches.get(find.selected.min(matches.len().saturating_sub(1))) {
            find.restore = Some(range.clone());
            find.restore_since = None;
            find.scroll_to_match = find.open.then_some(range.start);
            let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(range.start),
                CCursor::new(range.end),
            )));
            state.store(ui.ctx(), id);
        } else {
            find.restore = None;
            find.restore_since = None;
            find.scroll_to_match = None;
        }
    }
    ui.separator();
}

fn replace_chars(text: &mut String, range: Range<usize>, replacement: &str) {
    let offsets: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    text.replace_range(offsets[range.start]..offsets[range.end], replacement);
}

/// Make each line the selection touches a heading of `level`, or body text when
/// every one already is that heading, like Obsidian's heading commands; blank
/// lines among several stay blank. Takes and returns the selection in characters.
fn toggle_heading(text: &mut String, characters: Range<usize>, level: usize) -> Range<usize> {
    let byte = |character: usize| {
        text.char_indices()
            .nth(character)
            .map_or(text.len(), |(index, _)| index)
    };
    let (start, end) = (byte(characters.start), byte(characters.end));
    let first = text[..start].rfind('\n').map_or(0, |index| index + 1);
    let last = text[end..]
        .find('\n')
        .map_or(text.len(), |index| end + index);
    let lines: Vec<&str> = text[first..last].split('\n').collect();
    let several = lines.len() > 1;
    let skipped = |line: &str| several && line.trim().is_empty();
    let marker = format!("{} ", "#".repeat(level));
    let prefix = |line: &str| {
        let hashes = line.bytes().take_while(|byte| *byte == b'#').count();
        if (1..=6).contains(&hashes) && line[hashes..].starts_with(' ') {
            hashes + 1
        } else {
            0
        }
    };
    let remove = lines
        .iter()
        .filter(|line| !skipped(line))
        .all(|line| line.starts_with(&marker));
    let mut rebuilt = String::new();
    let mut ends = [characters.start, characters.end];
    let mut mapped = [false; 2];
    let mut old_line = text[..first].chars().count();
    let mut new_line = old_line;
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            rebuilt.push('\n');
        }
        let (old_prefix, new_prefix) = if skipped(line) {
            (0, "")
        } else if remove {
            (prefix(line), "")
        } else {
            (prefix(line), marker.as_str())
        };
        rebuilt.push_str(new_prefix);
        rebuilt.push_str(&line[old_prefix..]);
        let length = line.chars().count();
        for (end, done) in ends.iter_mut().zip(&mut mapped) {
            if !*done && *end <= old_line + length {
                *end = new_line + new_prefix.len() + (*end - old_line).saturating_sub(old_prefix);
                *done = true;
            }
        }
        old_line += length + 1;
        new_line += new_prefix.len() + length - old_prefix + 1;
    }
    text.replace_range(first..last, &rebuilt);
    ends[0]..ends[1]
}

// Completion and Markdown Enter run before TextEdit. Apply only the plain text
// preceding their first key; other editing/navigation stays with TextEdit in order.
fn text_before_action(events: &mut Vec<egui::Event>) -> Option<String> {
    let Some(end) = events.iter().position(|event| {
        matches!(
            event,
            egui::Event::Key {
                key: Key::Tab | Key::Enter,
                pressed: true,
                ..
            }
        )
    }) else {
        return Some(String::new());
    };
    if !events[..end].iter().all(|event| match event {
        egui::Event::Text(_) | egui::Event::Key { pressed: false, .. } => true,
        egui::Event::ModifiersChanged(_) => true,
        egui::Event::Key {
            key:
                Key::ShiftLeft
                | Key::ShiftRight
                | Key::ControlLeft
                | Key::ControlRight
                | Key::AltLeft
                | Key::AltRight
                | Key::SuperLeft
                | Key::SuperRight,
            ..
        } => true,
        egui::Event::Key { key, modifiers, .. } => {
            !modifiers.command
                && !modifiers.ctrl
                && !modifiers.alt
                && !matches!(
                    key,
                    Key::ArrowDown
                        | Key::ArrowLeft
                        | Key::ArrowRight
                        | Key::ArrowUp
                        | Key::Home
                        | Key::End
                        | Key::PageUp
                        | Key::PageDown
                        | Key::Backspace
                        | Key::Delete
                        | Key::Insert
                        | Key::Escape
                        | Key::Copy
                        | Key::Cut
                        | Key::Paste
                )
        }
        _ => false,
    }) {
        return None;
    }
    let mut text = String::new();
    let mut index = 0;
    events.retain(|event| {
        let before = index < end;
        index += 1;
        if before && let egui::Event::Text(value) = event {
            if value != "\n" && value != "\r" {
                text.push_str(value);
            }
            false
        } else {
            true
        }
    });
    Some(text)
}

fn action_matches(
    input: &egui::InputState,
    modifiers: egui::Modifiers,
    keys: &[Key],
) -> Option<usize> {
    let (index, key, event_modifiers) =
        input.events.iter().enumerate().find_map(|(index, event)| {
            if let egui::Event::Key {
                key: key @ (Key::Tab | Key::Enter),
                pressed: true,
                modifiers,
                ..
            } = event
            {
                Some((index, *key, *modifiers))
            } else {
                None
            }
        })?;
    (keys.contains(&key) && event_modifiers.matches_exact(modifiers)).then_some(index)
}

fn consume_action(ui: &egui::Ui, modifiers: egui::Modifiers, keys: &[Key]) -> bool {
    ui.input_mut(|input| {
        if let Some(index) = action_matches(input, modifiers, keys) {
            input.events.remove(index);
            true
        } else {
            false
        }
    })
}

impl Editor {
    pub fn selected_text(&self, tab: &Tab) -> Option<String> {
        let (_, range) = self.selection.filter(|(owner, range)| {
            *owner == tab.id() && range.primary.index != range.secondary.index
        })?;
        let range = range.as_sorted_char_range();
        Some(
            tab.document
                .text
                .chars()
                .skip(range.start.0)
                .take(range.end.0 - range.start.0)
                .collect(),
        )
    }
    pub fn raw_input(
        &mut self,
        ctx: &egui::Context,
        raw: &mut egui::RawInput,
        editing_tab: Option<u64>,
        live: bool,
    ) {
        if let Some((owner, events)) = self.deferred_input.take()
            && Some(owner) == editing_tab
        {
            raw.events.splice(0..0, events);
        }
        self.hold_menu_click(ctx, raw);
        self.tables
            .raw_input(ctx, raw, editing_tab.filter(|_| live));
    }

    /// Keep a right-click on selected or reading text from egui and open the
    /// note menu for it; elsewhere egui places the caret and opens it itself.
    fn hold_menu_click(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let targets = ctx
            .data_mut(|data| data.remove_temp::<Vec<MenuTarget>>(menu_targets_id()))
            .unwrap_or_default();
        let frame = ctx.cumulative_frame_nr();
        raw.events.retain(|event| {
            let egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                ..
            } = event
            else {
                return true;
            };
            if !pressed {
                return !std::mem::take(&mut self.menu_release);
            }
            let layer = ctx.layer_id_at(*pos);
            let under =
                |target: &&MenuTarget| Some(target.layer) == layer && target.rect.contains(*pos);
            if targets
                .iter()
                .filter(under)
                .any(|target| target.area == MenuArea::Native)
            {
                return true;
            }
            let Some(target) = targets.iter().find(under) else {
                return true;
            };
            ctx.data_mut(|data| data.insert_temp(menu_click_id(), (*pos, target.area, frame)));
            self.menu_release = true;
            false
        });
    }

    pub fn highlight(&mut self, tab: &Tab, color: Color) {
        self.edit(tab, Edit::Highlight(color));
    }

    pub fn native_highlight(&mut self, tab: &Tab, color: rustidian::highlight::NativeColor) {
        self.edit(tab, Edit::NativeHighlight(color));
    }

    pub fn selection_range(&self, tab: &Tab) -> Option<CCursorRange> {
        self.selection
            .filter(|(id, range)| *id == tab.id() && range.primary.index != range.secondary.index)
            .map(|(_, range)| range)
    }

    pub fn dictation_selection(&self, tab: &Tab) -> Option<CCursorRange> {
        self.selection
            .filter(|(id, _)| *id == tab.id())
            .map(|(_, range)| range)
    }

    pub fn caret_at_end(&mut self, tab: &Tab) -> CCursorRange {
        let range = CCursorRange::one(CCursor::new(tab.document.text.chars().count()));
        self.selection = Some((tab.id(), range));
        self.jump = Some(range.primary.index.0);
        self.focus = true;
        range
    }

    pub fn insert_dictation(&mut self, tab: &Tab, text: String, selection: CCursorRange) {
        self.pending_edit = Some(PendingEdit {
            tab: tab.id(),
            path: tab.document.path.clone(),
            source: tab.document.text.clone(),
            operation: Edit::Insert {
                text,
                caret_back: 0,
            },
            selection: Some(selection),
        });
        self.focus = true;
    }

    pub fn insert_text(&mut self, tab: &Tab, text: String) {
        self.edit(
            tab,
            Edit::Insert {
                text,
                caret_back: 0,
            },
        );
    }

    pub fn insert_wiki_link(&mut self, tab: &Tab, text: String) {
        self.edit(
            tab,
            Edit::Insert {
                text,
                caret_back: 2,
            },
        );
    }

    fn edit(&mut self, tab: &Tab, operation: Edit) {
        self.pending_edit = Some(PendingEdit {
            tab: tab.id(),
            path: tab.document.path.clone(),
            source: tab.document.text.clone(),
            operation,
            selection: self
                .selection
                .filter(|(id, _)| *id == tab.id())
                .map(|(_, range)| range),
        });
        self.focus = true;
    }

    /// Obsidian's editor menu: the clipboard, then formatting for the selection.
    /// Actions run on the selection the editor held when the menu opened.
    fn note_menu(&mut self, ui: &mut egui::Ui, tab: &Tab, id: egui::Id, body_start: usize) {
        crate::theme::menu_style(ui);
        ui.set_min_width(240.0);
        let selected = self
            .selection
            .filter(|(owner, range)| {
                *owner == tab.id() && range.primary.index != range.secondary.index
            })
            .map(|(_, range)| {
                let range = range.as_sorted_char_range();
                tab.document
                    .text
                    .chars()
                    .skip(range.start.0)
                    .take(range.end.0 - range.start.0)
                    .collect::<String>()
            });
        let item = |ui: &mut egui::Ui, label: &str, shortcut: &str, enabled: bool| {
            let mut button = egui::Button::new(label);
            if !shortcut.is_empty() {
                button = button.shortcut_text(shortcut);
            }
            let response = ui.add_enabled(enabled, button);
            crate::ui_probe::record(ui.ctx(), format!("editor-menu:{label}"), response.rect);
            response.clicked()
        };
        let mut done = false;
        if item(ui, "Cut", "Ctrl+X", selected.is_some())
            && let Some(text) = &selected
        {
            ui.ctx().copy_text(text.clone());
            self.edit(
                tab,
                Edit::Insert {
                    text: String::new(),
                    caret_back: 0,
                },
            );
            done = true;
        }
        if item(ui, "Copy", "Ctrl+C", selected.is_some())
            && let Some(text) = &selected
        {
            ui.ctx().copy_text(text.clone());
            self.focus = true;
            done = true;
        }
        if item(ui, "Paste", "Ctrl+V", true) {
            // The editor takes focus again in the next frame, then receives the paste.
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            self.focus = true;
            done = true;
        }
        if item(ui, "Select all", "Ctrl+A", true) {
            set_cursor_range(
                ui.ctx(),
                id,
                CCursorRange::two(
                    CCursor::new(body_start),
                    CCursor::new(tab.document.text.chars().count()),
                ),
            );
            self.focus = true;
            done = true;
        }
        let selection = self
            .selection
            .filter(|(owner, _)| *owner == tab.id())
            .map(|(_, range)| range);
        let byte_at = |character: usize| {
            tab.document
                .text
                .char_indices()
                .nth(character)
                .map_or(tab.document.text.len(), |(byte, _)| byte)
        };
        let selection_bytes = selection.map(|range| {
            if range.primary.index == range.secondary.index {
                (byte_at(range.primary.index.0), None)
            } else {
                let sorted = range.as_sorted_char_range();
                (
                    byte_at(sorted.end.0.saturating_sub(1)),
                    Some(byte_at(sorted.start.0)..byte_at(sorted.end.0)),
                )
            }
        });
        let characters = |bytes: Range<usize>| {
            tab.document.text[..bytes.start].chars().count()
                ..tab.document.text[..bytes.end].chars().count()
        };
        let paragraph = selection_bytes.and_then(|(byte, selected)| {
            expanding_paragraph_range_at(&tab.document.text, byte, selected)
        });
        if item(ui, "Select paragraph", "", paragraph.is_some())
            && let Some(bytes) = paragraph
        {
            let range = characters(bytes);
            set_cursor_range(
                ui.ctx(),
                id,
                CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end)),
            );
            self.focus = true;
            done = true;
        }
        ui.separator();
        if item(ui, "Read aloud", "Ctrl+Shift+R", selected.is_some())
            && let Some(text) = &selected
        {
            let text = rustidian::speech_text::snap(&tab.document.text, text);
            crate::read_aloud_service::speak(ui.ctx(), rustidian::speech_text::chunks(&text));
            done = true;
        }
        ui.separator();
        for (label, shortcut, opening, closing) in FORMATS {
            if item(ui, label, shortcut, true) {
                self.edit(tab, Edit::Wrap(opening, closing));
                done = true;
            }
        }
        // Colour the selection, or the word at the caret, with one click.
        ui.horizontal(|ui| {
            ui.label("Color");
            let dark = ui.visuals().dark_mode;
            for color in rustidian::highlight::NativeColor::ALL {
                let [r, g, b, _] = color.rgba(dark);
                let (rect, response) =
                    ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
                let fill = egui::Color32::from_rgb(r, g, b);
                let ring = if response.hovered() {
                    ui.visuals().strong_text_color()
                } else {
                    egui::Color32::TRANSPARENT
                };
                ui.painter()
                    .circle(rect.center(), 8.0, fill, egui::Stroke::new(1.5, ring));
                let name = color.command().trim_start_matches("Toggle ");
                crate::ui_probe::record(ui.ctx(), format!("editor-menu:{name}"), rect);
                if response.on_hover_text(name).clicked() {
                    self.native_highlight(tab, color);
                    done = true;
                }
            }
        });
        ui.separator();
        for level in 1..=3 {
            if item(ui, format!("Heading {level}").as_str(), "", true) {
                self.edit(tab, Edit::Heading(level));
                done = true;
            }
        }
        if let Some(text) = &selected {
            ui.separator();
            if item(ui, "Search for selection", "", true) {
                self.search_request = Some(text.split_whitespace().collect::<Vec<_>>().join(" "));
                done = true;
            }
        }
        if done {
            ui.close();
            ui.ctx().request_repaint();
        }
    }

    fn import_images(
        &mut self,
        ui: &egui::Ui,
        tab: &Tab,
        id: egui::Id,
        vault: Option<&mut rustidian::vault::Vault>,
    ) -> Option<(String, egui::Pos2)> {
        use image::ImageEncoder;
        if !ui.is_enabled()
            || ui.is_sizing_pass()
            || !ui
                .ctx()
                .memory(|memory| memory.allows_interaction(ui.layer_id()))
            || tab.document.is_plain_text()
        {
            return None;
        }
        let vault = vault?;
        let paste = self.has_focus(ui.ctx(), id);
        let drop_rect = egui::Rect::from_min_max(
            ui.cursor().min,
            egui::pos2(ui.max_rect().right(), ui.clip_rect().bottom()),
        )
        .intersect(ui.clip_rect());
        let drop_at = ui
            .input(|input| input.pointer.hover_pos())
            .filter(|pos| drop_rect.contains(*pos));
        crate::ui_probe::record(ui.ctx(), "image-drop-target", drop_rect);
        ui.input_mut(|input| {
            if paste {
                for event in &mut input.events {
                    if let egui::Event::PasteImage(image) = event {
                        let saved = (|| {
                            let rgba: Vec<u8> = image
                                .pixels
                                .iter()
                                .flat_map(|pixel| pixel.to_srgba_unmultiplied())
                                .collect();
                            let mut png = Vec::new();
                            image::codecs::png::PngEncoder::new_with_quality(
                                &mut png,
                                image::codecs::png::CompressionType::Fast,
                                image::codecs::png::FilterType::Adaptive,
                            )
                            .write_image(
                                &rgba,
                                image.size[0].try_into().map_err(|_| "Image is too wide.")?,
                                image.size[1].try_into().map_err(|_| "Image is too tall.")?,
                                image::ExtendedColorType::Rgba8,
                            )
                            .map_err(|error| format!("Cannot encode pasted image: {error}"))?;
                            let name = format!(
                                "Pasted image {}.png",
                                chrono::Local::now().format("%Y%m%d%H%M%S")
                            );
                            vault.import_attachment_from(
                                &tab.document.path,
                                std::path::Path::new(&name),
                                &png,
                            )
                        })();
                        *event = match saved {
                            Ok(path) => egui::Event::Paste(format!(
                                "![[{}]]",
                                rustidian::paths::wiki_destination(&path)
                            )),
                            Err(error) => {
                                self.error = Some(error);
                                egui::Event::Paste(String::new())
                            }
                        };
                    }
                }
            }
            let pos = drop_at?;
            let mut links = Vec::new();
            for file in std::mem::take(&mut input.raw.dropped_files) {
                if !rustidian::assets::is_image(file.path()) {
                    input.raw.dropped_files.push(file);
                    continue;
                }
                let saved = (|| {
                    if let Ok(relative) = file.path().strip_prefix(&vault.root)
                        && vault.attachments.iter().any(|path| path == relative)
                    {
                        return Ok(relative.to_path_buf());
                    }
                    let bytes = file.bytes()?;
                    let name = file.path().file_name().ok_or("Invalid image name.")?;
                    vault.import_attachment_from(
                        &tab.document.path,
                        std::path::Path::new(name),
                        &bytes,
                    )
                })();
                match saved {
                    Ok(path) => links.push(format!(
                        "![[{}]]",
                        rustidian::paths::wiki_destination(&path)
                    )),
                    Err(error) => self.error = Some(error),
                }
            }
            (!links.is_empty()).then(|| (links.join("\n"), pos))
        })
    }

    pub fn has_focus(&self, ctx: &egui::Context, id: egui::Id) -> bool {
        ctx.memory(|memory| memory.has_focus(id)) || self.tables.has_focus(ctx, id)
    }

    fn choose_link_candidate(
        &mut self,
        ctx: &egui::Context,
        tab: &mut Tab,
        id: egui::Id,
        completion: &rustidian::editor::LinkCompletion,
        candidate: &LinkCandidate,
    ) {
        if let Some((path, block)) = &candidate.block {
            self.block_completion = Some(BlockCompletion {
                tab: tab.id(),
                path: path.clone(),
                block: block.clone(),
                completion: completion.clone(),
                prefix: candidate.target.clone(),
            });
        } else {
            let caret = complete_link(&mut tab.document.text, completion, &candidate.target);
            set_cursor(ctx, id, caret);
            tab.edited();
        }
        ctx.memory_mut(|memory| memory.request_focus(id));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        tab: &mut Tab,
        id: egui::Id,
        find: &mut Find,
        files: &mut FileMatcher,
        mut vault: Option<&mut rustidian::vault::Vault>,
        open_notes: &[(&std::path::Path, &str)],
    ) -> Option<String> {
        let mut cp = Checkpoints::new();
        cp.at(1349);
        if self
            .reveal
            .as_ref()
            .is_some_and(|(target, _)| *target == tab.id())
        {
            let (_, range) = self.reveal.take().expect("target tab was checked");
            self.jump = Some(range.start);
            self.focus_range = Some((
                id,
                CCursorRange::two(CCursor::new(range.end), CCursor::new(range.start)),
            ));
            self.focus = true;
        }
        cp.at(1362);
        let dropped = self.import_images(ui, tab, id, vault.as_deref_mut());
        cp.at(1363);
        let vault = vault.as_deref();
        cp.at(1364);
        if let Some(vault) = vault {
            let mut local = TextEditState::load(ui.ctx(), id).unwrap_or_default();
            let shared = ui.ctx().data_mut(|data| {
                data.get_temp_mut_or_default::<Histories>(histories(&vault.root))
                    .entry(tab.document.path.clone())
                    .or_insert_with(|| local.clone())
                    .clone()
            });
            local.share_undoer_with(&shared);
            local.store(ui.ctx(), id);
        }
        cp.at(1375);
        if self.pending_edit.as_ref().is_some_and(|edit| {
            edit.tab != tab.id()
                || edit.path != tab.document.path
                || edit.source != tab.document.text
        }) {
            self.pending_edit = None;
            self.error = Some("This note changed before the edit was applied. Select the text or insertion point again.".into());
            ui.ctx().request_repaint();
        }
        cp.at(1384);
        if self.focus {
            // A closing modal remains the top interaction layer for one pass.
            // Keep the request until the editor can register its focus interest.
            if !ui.is_sizing_pass() && ui.memory(|memory| memory.allows_interaction(ui.layer_id()))
            {
                ui.memory_mut(|memory| memory.request_focus(id));
            }
            ui.ctx().request_repaint();
        }
        cp.at(1393);
        let live = tab.view == rustidian::tab::View::Live;
        cp.at(1394);
        let callout_input = ui.input(|input| input.events.iter().any(|event| matches!(
            event,
            egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Cut | egui::Event::Ime(_)
        ) || matches!(event, egui::Event::Key { key, pressed: true, .. } if !matches!(key, Key::S | Key::Escape))));
        cp.at(1398);
        self.tables.begin(ui, tab, id, live);
        cp.at(1399);
        let mut callout_change = None;
        cp.at(1400);
        let mut follow = None;
        cp.at(1401);
        let header_end = if live {
            rustidian::metadata::frontmatter(&tab.document.text)
                .ok()
                .flatten()
                .map_or(0, |properties| properties.range.end)
        } else {
            0
        };
        cp.at(1409);
        let body_start = tab.document.text[..header_end].chars().count();
        cp.at(1410);
        if header_end > 0 {
            let header = &tab.document.text[..header_end];
            let changed = ui.ctx().data_mut(|data| {
                let previous = data.get_temp_mut_or_default::<String>(id.with("properties"));
                if previous == header {
                    false
                } else {
                    header.clone_into(previous);
                    true
                }
            });
            if changed && let Some(mut state) = TextEditState::load(ui.ctx(), id) {
                state.clear_undoer();
                state.store(ui.ctx(), id);
            }
        }
        cp.at(1426);
        if body_start > 0 && ui.memory(|memory| memory.has_focus(id)) {
            let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
            if let Some(mut cursor) = state.cursor.char_range() {
                cursor.primary.index.0 = cursor.primary.index.0.max(body_start);
                cursor.secondary.index.0 = cursor.secondary.index.0.max(body_start);
                if ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, Key::A)) {
                    cursor = CCursorRange::two(
                        CCursor::new(body_start),
                        CCursor::new(tab.document.text.chars().count()),
                    );
                }
                if cursor.is_empty() && cursor.primary.index.0 == body_start {
                    ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Backspace));
                }
                state.cursor.set_char_range(Some(cursor));
                state.store(ui.ctx(), id);
            }
        }
        cp.at(1444);
        let jump = self.jump.take();
        cp.at(1445);
        if let Some(character) = jump {
            set_cursor(ui.ctx(), id, character);
        }
        cp.at(1448);
        if let Some((target, range)) = self.focus_range {
            if target != id {
                self.focus_range = None;
            } else {
                ui.memory_mut(|memory| memory.request_focus(id));
                if ui.memory(|memory| memory.owns_ime_events(id)) {
                    set_cursor_range(ui.ctx(), id, range);
                    self.focus_range = None;
                }
                ui.ctx().request_repaint();
            }
        }
        cp.at(1460);
        let mut action_handled = false;
        cp.at(1461);
        let mut action_ready = true;
        cp.at(1462);
        if ui.memory(|m| m.has_focus(id)) {
            let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
            if let Some(mut selection) = state.cursor.char_range() {
                if let Some(text) = ui.input_mut(|input| {
                    // Let the text widget pair punctuation before a queued editor action.
                    let native_text = !tab.document.is_plain_text()
                        && input
                            .events
                            .iter()
                            .take_while(|event| {
                                !matches!(
                                    event,
                                    egui::Event::Key {
                                        key: Key::Tab | Key::Enter,
                                        pressed: true,
                                        ..
                                    }
                                )
                            })
                            .any(|event| {
                                matches!(event, egui::Event::Text(text)
                            if text.chars().any(|c| !c.is_alphanumeric() && !c.is_whitespace()))
                            });
                    if native_text {
                        None
                    } else {
                        text_before_action(&mut input.events)
                    }
                }) {
                    if !text.is_empty() {
                        let mut undoer = state.undoer();
                        if !selection.is_empty() {
                            undoer.add_undo(&(selection, tab.document.text.clone()));
                        }
                        undoer.feed_state(
                            ui.input(|input| input.time),
                            &(selection, tab.document.text.clone()),
                        );
                        let range = selection.as_sorted_char_range();
                        let caret = range.start.0 + text.chars().count();
                        replace_chars(&mut tab.document.text, range.start.0..range.end.0, &text);
                        selection = CCursorRange::one(CCursor::new(caret));
                        state.cursor.set_char_range(Some(selection));
                        undoer.feed_state(
                            ui.input(|input| input.time),
                            &(selection, tab.document.text.clone()),
                        );
                        state.set_undoer(undoer);
                        state.store(ui.ctx(), id);
                        tab.edited();
                    }
                } else {
                    action_ready = false;
                    // Apply preceding native edits before a queued Tab or Enter.
                    let events = ui.input_mut(|input| {
                        let index = input.events.iter().position(|event| {
                            matches!(
                                event,
                                egui::Event::Key {
                                    key: Key::Tab | Key::Enter,
                                    pressed: true,
                                    ..
                                }
                            )
                        })?;
                        Some(input.events.split_off(index))
                    });
                    if let Some(events) = events {
                        self.deferred_input = Some((tab.id(), events));
                        ui.ctx().request_repaint();
                    }
                }
            } else {
                action_ready = false;
            }
        }
        cp.at(1538);
        if action_ready && ui.memory(|m| m.has_focus(id)) {
            let cursor = TextEditState::load(ui.ctx(), id)
                .and_then(|s| s.cursor.char_range())
                .map(|c| c.primary.index.0);
            if let Some(cursor) = cursor {
                let completion = link_completion(&tab.document.text, cursor);
                let key = completion
                    .as_ref()
                    .map(|c| {
                        format!(
                            "{}:{}:{}",
                            tab.document.path.display(),
                            c.range.start,
                            c.query
                        )
                    })
                    .unwrap_or_default();
                if self.completion_key != key {
                    self.completion_key = key;
                    self.completion_selected = 0;
                    self.completion_dismissed = false;
                }
                if consume_action(ui, egui::Modifiers::COMMAND, &[Key::Enter]) {
                    follow = link_at(&tab.document.text, cursor);
                    action_handled = true;
                } else if let Some(completion) = completion
                    && !self.completion_dismissed
                {
                    let candidates =
                        link_candidates(vault, &tab.document, &completion, files, open_notes);
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                        self.completion_dismissed = true;
                    }
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowDown))
                        && let Some(selected) = rustidian::shared_behavior::typeahead_move(
                            self.completion_selected,
                            candidates.len(),
                            rustidian::shared_behavior::TypeaheadMove::Down,
                        )
                    {
                        self.completion_selected = selected;
                    }
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::ArrowUp))
                        && let Some(selected) = rustidian::shared_behavior::typeahead_move(
                            self.completion_selected,
                            candidates.len(),
                            rustidian::shared_behavior::TypeaheadMove::Up,
                        )
                    {
                        self.completion_selected = selected;
                    }
                    if let Some(candidate) = candidates.get(self.completion_selected)
                        && consume_action(ui, egui::Modifiers::NONE, &[Key::Tab, Key::Enter])
                    {
                        self.choose_link_candidate(ui.ctx(), tab, id, &completion, candidate);
                        action_handled = true;
                    }
                }
            }
        }
        cp.at(1587);
        if action_ready && !action_handled && ui.memory(|memory| memory.has_focus(id)) {
            let modifiers = [egui::Modifiers::NONE, egui::Modifiers::SHIFT]
                .into_iter()
                .find(|modifiers| {
                    ui.input(|input| action_matches(input, *modifiers, &[Key::Tab]).is_some())
                });
            let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
            if let Some(modifiers) = modifiers
                && let Some(selection) = state.cursor.char_range()
            {
                let selected = selection.as_sorted_char_range();
                let before = tab.document.text.clone();
                if (!tab.document.is_plain_text() || !selection.is_empty() || modifiers.shift)
                    && let Some(range) = rustidian::editor::markdown_indent(
                        &mut tab.document.text,
                        selected.start.0..selected.end.0,
                        modifiers.shift,
                    )
                {
                    // Preserve event order, including another Tab queued in this frame.
                    let events = ui.input_mut(|input| {
                        let index = action_matches(input, modifiers, &[Key::Tab]).unwrap();
                        input.events.split_off(index + 1)
                    });
                    consume_action(ui, modifiers, &[Key::Tab]);
                    self.deferred_input = Some((tab.id(), events));
                    ui.ctx().request_repaint();
                    action_handled = true;
                    if tab.document.text != before {
                        let mut undoer = state.undoer();
                        undoer.add_undo(&(selection, before));
                        let (primary, secondary) =
                            if selection.primary.index < selection.secondary.index {
                                (range.start, range.end)
                            } else {
                                (range.end, range.start)
                            };
                        let cursor =
                            CCursorRange::two(CCursor::new(secondary), CCursor::new(primary));
                        state.cursor.set_char_range(Some(cursor));
                        undoer.add_undo(&(cursor, tab.document.text.clone()));
                        state.set_undoer(undoer);
                        state.store(ui.ctx(), id);
                        tab.edited();
                    }
                }
            }
        }
        cp.at(1635);
        if action_ready
            && !action_handled
            && !tab.document.is_plain_text()
            && ui.memory(|memory| memory.has_focus(id))
            && ui.input(|input| {
                action_matches(input, egui::Modifiers::NONE, &[Key::Enter]).is_some()
            })
        {
            let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
            if let Some(selection) = state.cursor.char_range() {
                let selection = selection.as_sorted_char_range();
                if let Some(range) = rustidian::editor::markdown_enter(
                    &mut tab.document.text,
                    selection.start.0..selection.end.0,
                ) {
                    consume_action(ui, egui::Modifiers::NONE, &[Key::Enter]);
                    state.cursor.set_char_range(Some(CCursorRange::two(
                        CCursor::new(range.start),
                        CCursor::new(range.end),
                    )));
                    state.store(ui.ctx(), id);
                    tab.edited();
                }
            }
        }
        cp.at(1660);
        if !find.open && find.restore.is_some() {
            if ui.memory(|m| m.owns_ime_events(id)) {
                let range = find.restore.take().unwrap();
                find.restore_since = None;
                let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
                state.cursor.set_char_range(Some(CCursorRange::two(
                    CCursor::new(range.start),
                    CCursor::new(range.end),
                )));
                state.store(ui.ctx(), id);
            } else {
                // Focus went elsewhere as the bar closed. Wait briefly for the
                // editor to take it, then drop the selection instead of
                // redrawing an idle window forever.
                let now = ui.input(|input| input.time);
                if now - *find.restore_since.get_or_insert(now) < 0.5 {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(16));
                } else {
                    find.restore = None;
                    find.restore_since = None;
                }
            }
        }
        cp.at(1684);
        if ui.memory(|m| m.has_focus(id)) {
            // VS Code line moves: Alt+Up/Down carries the touched lines with their selection.
            let line_move = if ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::ArrowUp)) {
                Some(true)
            } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::ArrowDown)) {
                Some(false)
            } else {
                None
            };
            if let Some(up) = line_move {
                let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
                if let Some(selection) = state.cursor.char_range() {
                    let sorted = selection.as_sorted_char_range();
                    let characters = sorted.start.0..sorted.end.0;
                    let mut undoer = state.undoer();
                    let before = (selection, tab.document.text.clone());
                    if let Some(range) =
                        rustidian::editor::move_lines(&mut tab.document.text, characters, up)
                    {
                        undoer.add_undo(&before);
                        let cursor =
                            CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end));
                        state.cursor.set_char_range(Some(cursor));
                        undoer.add_undo(&(cursor, tab.document.text.clone()));
                        state.set_undoer(undoer);
                        state.store(ui.ctx(), id);
                        tab.edited();
                    }
                }
            }
            let pending = self.pending_edit.take();
            // Typing `*`, `_`, a backtick, `~` or `=` over a selection wraps it instead of
            // replacing it, so `**` makes bold. The typed character never reaches TextEdit.
            let typed = {
                let selected = TextEditState::load(ui.ctx(), id)
                    .and_then(|state| state.cursor.char_range())
                    .is_some_and(|range| range.primary.index != range.secondary.index);
                selected
                    .then(|| {
                        ui.input_mut(|input| {
                            let position = input.events.iter().position(|event| {
                                matches!(event, egui::Event::Text(text)
                                    if text.chars().count() == 1
                                        && text.chars().next().is_some_and(|c| rustidian::editor::WRAP_ON_TYPE.contains(&c)))
                            })?;
                            match input.events.remove(position) {
                                egui::Event::Text(text) => text.chars().next(),
                                _ => None,
                            }
                        })
                    })
                    .flatten()
            };
            if let Some(marker) = typed {
                let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
                if let Some(selection) = state.cursor.char_range() {
                    let mut undoer = state.undoer();
                    undoer.add_undo(&(selection, tab.document.text.clone()));
                    let sorted = selection.as_sorted_char_range();
                    let range = rustidian::editor::surround(
                        &mut tab.document.text,
                        sorted.start.0..sorted.end.0,
                        marker,
                    );
                    let cursor =
                        CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end));
                    state.cursor.set_char_range(Some(cursor));
                    undoer.add_undo(&(cursor, tab.document.text.clone()));
                    state.set_undoer(undoer);
                    state.store(ui.ctx(), id);
                    tab.edited();
                }
            }
            let shortcut = [
                (Key::B, egui::Modifiers::COMMAND, "**"),
                (Key::I, egui::Modifiers::COMMAND, "*"),
                (
                    Key::H,
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    "==",
                ),
            ]
            .into_iter()
            .find_map(|(key, modifiers, marker)| {
                ui.input_mut(|i| i.consume_key(modifiers, key))
                    .then_some((marker, marker))
            });
            let operation = pending.as_ref().map(|edit| &edit.operation);
            let markers = match operation {
                Some(Edit::Highlight(color)) => Some(color.markers()),
                Some(Edit::Wrap(opening, closing)) => Some((*opening, *closing)),
                Some(Edit::Insert { .. } | Edit::NativeHighlight(_) | Edit::Heading(_)) => None,
                None => shortcut,
            };
            if markers.is_some()
                || matches!(
                    operation,
                    Some(Edit::Insert { .. } | Edit::NativeHighlight(_) | Edit::Heading(_))
                )
            {
                let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
                if let Some(selection) = pending
                    .as_ref()
                    .and_then(|edit| edit.selection)
                    .or_else(|| state.cursor.char_range())
                {
                    let mut undoer = state.undoer();
                    undoer.add_undo(&(selection, tab.document.text.clone()));
                    let selection_range = selection.as_sorted_char_range();
                    let characters = selection_range.start.0..selection_range.end.0;
                    let range = if let Some(Edit::NativeHighlight(color)) = operation {
                        rustidian::highlight::toggle_native(
                            &mut tab.document.text,
                            characters,
                            *color,
                        )
                    } else if let Some(Edit::Insert { text, caret_back }) = operation {
                        let caret =
                            characters.start + text.chars().count().saturating_sub(*caret_back);
                        replace_chars(&mut tab.document.text, characters, text);
                        caret..caret
                    } else if let Some(Edit::Heading(level)) = operation {
                        toggle_heading(&mut tab.document.text, characters, *level)
                    } else {
                        let (opening, closing) = markers.unwrap();
                        wrap(&mut tab.document.text, characters, opening, closing)
                    };
                    let cursor =
                        CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end));
                    state.cursor.set_char_range(Some(cursor));
                    undoer.add_undo(&(cursor, tab.document.text.clone()));
                    state.set_undoer(undoer);
                    state.store(ui.ctx(), id);
                    tab.edited();
                }
            }
        }
        cp.at(1792);
        let plain_text = tab.document.is_plain_text();
        if self.plain_text != plain_text || self.source != tab.document.text {
            self.plain_text = plain_text;
            if plain_text {
                self.parsed = Markdown::default();
                self.sections = Default::default();
            } else {
                let bytes = tab.document.text.len();
                self.parsed = slow("parse", bytes, || Markdown::parse(&tab.document.text));
                self.sections = slow("sections", bytes, || {
                    rustidian::folding::Sections::new(&tab.document.text, &self.parsed)
                });
            }
            self.source.clone_from(&tab.document.text);
            self.source_version += 1;
        }
        cp.at(1801);
        let folds_id = id.with("editing-folds");
        cp.at(1802);
        let callouts_id = id.with("callout-folds");
        cp.at(1803);
        let mut callout_folds = ui
            .ctx()
            .data(|data| data.get_temp::<HashMap<String, bool>>(callouts_id))
            .unwrap_or_default();
        cp.at(1807);
        let reveal = jump.or_else(|| find.restore.as_ref().map(|range| range.start));
        cp.at(1808);
        if let Some(character) = reveal {
            reveal_callouts(
                &tab.document.text,
                &self.parsed,
                character,
                &mut callout_folds,
            );
        }
        cp.at(1816);
        let mut collapsed = ui.ctx().data(|data| {
            data.get_temp::<HashSet<String>>(folds_id)
                .unwrap_or_default()
        });
        cp.at(1820);
        if let Some(character) = jump {
            self.sections.reveal(character, &mut collapsed);
        }
        cp.at(1823);
        if let Some(range) = &find.restore {
            self.sections.reveal(range.start, &mut collapsed);
        }
        cp.at(1826);
        let cursor = TextEditState::load(ui.ctx(), id).and_then(|s| s.cursor.char_range());
        cp.at(1827);
        if let Some(cursor) = cursor {
            self.sections
                .expand_at(cursor.primary.index.0, &mut collapsed);
        }
        // One walk over the text per cursor end; a caret needs only one.
        cp.at(1832);
        let byte_of = |character: usize| {
            tab.document
                .text
                .char_indices()
                .nth(character)
                .map_or(tab.document.text.len(), |(i, _)| i)
        };
        cp.at(1839);
        let cursor_bytes = cursor.map(|cursor| {
            let [first, last] = cursor.sorted_cursors();
            let first_byte = byte_of(first.index.0);
            let last_byte = if last.index == first.index {
                first_byte
            } else {
                byte_of(last.index.0)
            };
            (first_byte, last_byte)
        });
        cp.at(1849);
        let mut active_line_freeze = if live {
            ui.ctx()
                .data(|data| data.get_temp::<ActiveLineFreeze>(active_line_freeze_id(id)))
        } else {
            ui.ctx().data_mut(|data| {
                data.remove::<ActiveLineFreeze>(active_line_freeze_id(id));
            });
            None
        };
        if let Some(freeze) = &active_line_freeze {
            let expired = !ui
                .input(|input| input.pointer.button_down(egui::PointerButton::Primary))
                && freeze.released_at.is_some_and(|released| {
                    ui.input(|input| input.time) - released >= ACTIVE_LINE_CLICK_FREEZE
                });
            if expired {
                ui.ctx().data_mut(|data| {
                    data.remove::<ActiveLineFreeze>(active_line_freeze_id(id));
                });
                active_line_freeze = None;
            }
        }
        let active_line = if let Some(freeze) = &active_line_freeze {
            freeze.line.clone()
        } else if live && ui.memory(|m| m.has_focus(id)) {
            cursor_bytes.map(|(first_byte, byte)| {
                let start = tab.document.text[..first_byte]
                    .rfind('\n')
                    .map_or(0, |i| i + 1);
                let end = tab.document.text[byte..]
                    .find('\n')
                    .map_or(tab.document.text.len(), |i| byte + i);
                start..end
            })
        } else {
            None
        };
        cp.at(1862);
        let caret = active_line.as_ref().and(cursor.zip(cursor_bytes)).and_then(
            |(cursor, (first_byte, _))| (cursor.primary == cursor.secondary).then_some(first_byte),
        );
        cp.at(1865);
        let selected_match = if find.open {
            find_matches(&tab.document.text, &find.query)
                .get(find.selected)
                .cloned()
        } else {
            None
        };
        cp.at(1872);
        let source = &self.source;
        cp.at(1873);
        let parsed = &self.parsed;
        cp.at(1874);
        let sections = &self.sections;
        cp.at(1875);
        let layout_cache = &mut self.layout_cache;
        cp.at(1876);
        let source_version = self.source_version;
        cp.at(1877);
        let tables = &mut self.tables;
        cp.at(1878);
        let mut table_placements = Vec::new();
        cp.at(1879);
        let from = &tab.document.path;
        cp.at(1880);
        let source_colors = &self.source_colors;
        cp.at(1881);
        let mut images = if live {
            live_images(
                ui,
                source,
                vault,
                from,
                parsed,
                active_line.as_ref(),
                open_notes,
            )
        } else {
            Vec::new()
        };
        cp.at(1894);
        retain_visible_images(&mut images, sections, &collapsed);
        cp.at(1895);
        let active_image = images.iter().any(|image| {
            active_line
                .as_ref()
                .is_some_and(|line| line.start < image.range.end && line.end >= image.range.start)
        });
        cp.at(1900);
        let mut updated_parsed = None;
        cp.at(1901);
        let mut layouter = |ui: &egui::Ui,
                            buffer: &dyn egui::TextBuffer,
                            width: f32|
         -> Arc<egui::Galley> {
            let text = buffer.as_str();
            if text == source && updated_parsed.take().is_some() && live {
                images = live_images(
                    ui,
                    source,
                    vault,
                    from,
                    parsed,
                    active_line.as_ref(),
                    open_notes,
                );
                retain_visible_images(&mut images, sections, &collapsed);
            }
            // An edit moves the caret to its end; the line there is the active one,
            // which the next frame's caret confirms. Using the pre-edit line would
            // style the new text as inactive for one frame and lay out twice.
            let active_line = match &active_line {
                Some(line) if text != source => Some(edited_line(source, text, line)),
                line => line.clone(),
            };
            let parsed = if plain_text || text == source {
                parsed
            } else {
                updated_parsed = Some(Markdown::parse(text));
                if live {
                    images = live_images(
                        ui,
                        text,
                        vault,
                        from,
                        updated_parsed.as_ref().unwrap(),
                        active_line.as_ref(),
                        open_notes,
                    );
                }
                updated_parsed.as_ref().unwrap()
            };
            let updated_sections;
            let current_sections = if !plain_text && text != source && !collapsed.is_empty() {
                updated_sections = rustidian::folding::Sections::new(text, parsed);
                &updated_sections
            } else {
                sections
            };
            retain_visible_images(&mut images, current_sections, &collapsed);
            images.retain(|image| {
                !parsed
                    .tables
                    .iter()
                    .any(|table| table.range.contains(&image.range.start))
            });
            let mut hidden = current_sections.hidden(&collapsed);
            if live {
                for (callout, key) in parsed.callouts.iter().zip(callout_keys(parsed)) {
                    if callout_folds
                        .get(&key)
                        .copied()
                        .unwrap_or(callout.folded.unwrap_or(false))
                        && !callout.body.is_empty()
                    {
                        let start = text[..callout.body.start].chars().count();
                        hidden.push(start..start + text[callout.body.clone()].chars().count());
                    }
                }
                // A line of only wrapper tags (`<div align="center">`) takes no room unless edited.
                for line in &parsed.html_tag_lines {
                    if images.iter().any(|image| {
                        image.html.is_some()
                            && image
                                .block
                                .as_ref()
                                .is_some_and(|block| block.contains(&line.start))
                    }) {
                        continue;
                    }
                    if !active_line
                        .as_ref()
                        .is_some_and(|active| active.start < line.end && active.end >= line.start)
                    {
                        hidden.push(
                            text[..line.start].chars().count()..text[..line.end].chars().count(),
                        );
                    }
                }
                for image in &images {
                    if let Some(block) = &image.block {
                        let start = (image.range.end + 1).min(block.end);
                        hidden
                            .push(text[..start].chars().count()..text[..block.end].chars().count());
                    }
                }
                hidden.sort_by_key(|range| range.start);
                let mut merged: Vec<Range<usize>> = Vec::new();
                for range in hidden {
                    if let Some(previous) = merged
                        .last_mut()
                        .filter(|previous| previous.end >= range.start)
                    {
                        previous.end = previous.end.max(range.end);
                    } else {
                        merged.push(range);
                    }
                }
                hidden = merged;
                images.retain(|image| {
                    let character = text[..image.range.start].chars().count();
                    !hidden.iter().any(|range| range.contains(&character))
                });
            }
            table_placements = if live {
                tables.prepare(
                    ui,
                    (&tab.document.path, text),
                    &parsed.tables,
                    active_line.as_ref(),
                    caret,
                    &hidden,
                )
            } else {
                Vec::new()
            };
            let key = LayoutKey {
                version: if text == source {
                    source_version
                } else {
                    source_version + 1
                },
                width,
                live,
                plain_text,
                path: from.to_owned(),
                active_line: active_line.clone(),
                matched: selected_match.clone(),
                images: images.clone(),
                hidden,
                tables: table_placements.clone(),
                theme: ThemeKey::new(ui),
                syntax: if plain_text {
                    source_colors.generation()
                } else {
                    crate::syntax::generation()
                },
                fonts: (
                    ui.fonts(|fonts| fonts.layout_generation()),
                    ui.ctx().pixels_per_point(),
                ),
            };
            if text == source
                && let Some(cached) = layout_cache.as_ref()
                && cached.key == key
            {
                return cached.galley.clone();
            }
            let hidden = &key.hidden;
            let job = if plain_text {
                slow("source job", text.len(), || {
                    crate::syntax::source_job(
                        source_colors,
                        ui,
                        text,
                        from,
                        width,
                        selected_match.as_ref(),
                    )
                })
            } else {
                slow("layout job", text.len(), || {
                    layout(
                        ui,
                        text,
                        parsed,
                        width,
                        Decorations {
                            live,
                            active_line: active_line.as_ref(),
                            matched: selected_match.as_ref(),
                            images: &images,
                        },
                    )
                })
            };
            let previous = layout_cache
                .as_ref()
                .filter(|cached| cached.key.fonts == key.fonts)
                .map(|cached| &cached.paragraphs);
            let indents = if !plain_text {
                slow("paragraph indents", text.len(), || {
                    paragraph_indents(text, parsed, &job, live)
                })
            } else {
                Vec::new()
            };
            let (original, paragraphs) = slow("font layout", text.len(), || {
                ui.fonts_mut(|fonts| fonts.layout_job_incremental_indented(job, previous, &indents))
            });
            let mut galley = original;
            slow("space rows", text.len(), || {
                space_rows(
                    &mut galley,
                    text,
                    parsed,
                    live,
                    &images,
                    active_line.as_ref(),
                )
            });
            reserve_table_rows(&mut galley, &table_placements);
            if !hidden.is_empty() {
                collapse_rows(&mut galley, hidden);
            }
            if live && !plain_text {
                center_rows(&mut galley, text, &parsed.html_centered, 0.5);
                center_rows(&mut galley, text, &parsed.html_right, 1.0);
            }
            *layout_cache = Some(LayoutCache {
                key,
                paragraphs,
                galley: galley.clone(),
            });
            galley
        };
        cp.at(2091);
        let text_height = layouter(ui, &tab.document.text, ui.available_width())
            .size()
            .y;
        cp.at(2094);
        let minimum_height = (text_height + ui.clip_rect().height() / 2.0)
            .max(ui.clip_rect().bottom() - ui.cursor().top());
        cp.at(2095);
        let selection = ui.visuals().selection.bg_fill;
        cp.at(2096);
        let cursor_style = ui.visuals().text_cursor.clone();
        cp.at(2097);
        let quote_background = ui.painter().add(egui::Shape::Noop);
        let code_background = ui.painter().add(egui::Shape::Noop);
        cp.at(2098);
        let callout_background = ui.painter().add(egui::Shape::Noop);
        cp.at(2099);
        let selection_shape = ui.painter().add(egui::Shape::Noop);
        cp.at(2100);
        let bulk_edit = ui.memory(|memory| memory.has_focus(id))
            && ui.input(|input| {
                input.events.iter().any(|event| match event {
                    egui::Event::Paste(text) => !text.is_empty(),
                    egui::Event::Cut => cursor.is_some_and(|range| !range.is_empty()),
                    egui::Event::Key {
                        key: Key::Backspace | Key::Delete,
                        pressed: true,
                        ..
                    } => cursor.is_some_and(|range| !range.is_empty()),
                    _ => false,
                })
            });
        cp.at(2113);
        let selection_typing = ui.memory(|memory| memory.has_focus(id))
            && cursor.is_some_and(|range| !range.is_empty())
            && ui.input(|input| {
                input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Text(text) if !text.is_empty()))
            });
        cp.at(2121);
        let save_undo = |ctx: &egui::Context, text: &str| {
            if let Some(mut state) = TextEditState::load(ctx, id)
                && let Some(range) = state.cursor.char_range()
            {
                let mut undoer = state.undoer();
                undoer.add_undo(&(range, text.to_owned()));
                state.set_undoer(undoer);
                state.store(ctx, id);
            }
        };
        cp.at(2131);
        if bulk_edit || selection_typing {
            save_undo(ui.ctx(), &tab.document.text);
        }
        cp.at(2134);
        // TextEdit paints before the task overlays. Use the previous widget's
        // current hit test so only a caret under the hovered box disappears.
        let task_caret_id = id.with("task-caret");
        let hide_task_caret = live
            && caret.is_some_and(|byte| {
                ui.data(|data| data.get_temp::<(usize, egui::Id)>(task_caret_id))
                    .filter(|(at, _)| *at == byte)
                    .and_then(|(_, widget)| ui.ctx().read_response(widget))
                    .is_some_and(|response| response.hovered())
            });
        let output = slow("text edit", tab.document.text.len(), || {
            ui.scope(|ui| {
                if active_image {
                    ui.visuals_mut().selection.bg_fill = Color32::TRANSPARENT;
                    ui.visuals_mut().text_cursor.stroke.color = Color32::TRANSPARENT;
                    // The image line paints its own caret below.
                    ui.visuals_mut().text_cursor.blink = false;
                }
                if hide_task_caret {
                    ui.visuals_mut().text_cursor.stroke.color = Color32::TRANSPARENT;
                }
                TextEdit::multiline(&mut tab.document.text)
                    .id(id)
                    .auto_pair(!plain_text)
                    .desired_width(f32::INFINITY)
                    .desired_rows(1)
                    .min_size(egui::vec2(0.0, minimum_height))
                    .frame(egui::Frame::NONE)
                    .font(FontId::new(
                        crate::theme::document_size(ui, 18.0),
                        crate::theme::fonts::text("regular"),
                    ))
                    .layouter(&mut layouter)
                    .event_filter(egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    })
                    .show(ui)
            })
            .inner
        });
        cp.at(2162);
        if live {
            let now = ui.input(|input| input.time);
            let primary_down =
                ui.input(|input| input.pointer.button_down(egui::PointerButton::Primary));
            if (primary_down && output.response.is_pointer_button_down_on())
                || output.response.clicked()
            {
                ui.ctx().data_mut(|data| {
                    data.insert_temp(
                        active_line_freeze_id(id),
                        ActiveLineFreeze {
                            line: active_line.clone(),
                            released_at: None,
                        },
                    );
                });
            } else if let Some(mut freeze) = ui
                .ctx()
                .data(|data| data.get_temp::<ActiveLineFreeze>(active_line_freeze_id(id)))
            {
                if primary_down {
                    ui.ctx().data_mut(|data| {
                        data.remove::<ActiveLineFreeze>(active_line_freeze_id(id));
                    });
                } else {
                    let released_at = freeze.released_at.unwrap_or(now);
                    freeze.released_at = Some(released_at);
                    let elapsed = now - released_at;
                    if elapsed >= ACTIVE_LINE_CLICK_FREEZE {
                        ui.ctx().data_mut(|data| {
                            data.remove::<ActiveLineFreeze>(active_line_freeze_id(id));
                        });
                    } else {
                        ui.ctx().data_mut(|data| {
                            data.insert_temp(active_line_freeze_id(id), freeze);
                        });
                        ui.ctx()
                            .request_repaint_after(std::time::Duration::from_secs_f64(
                                ACTIVE_LINE_CLICK_FREEZE - elapsed,
                            ));
                    }
                }
            }
        }
        // The document scroller reads this to run edge auto-scroll while a
        // selection drag leaves the viewport (egui itself never scrolls for it).
        // Written only when the state flips: a same-value write every frame
        // broke plain drag selections in the editor (ux context-menu check).
        let dragging = output.response.dragged_by(egui::PointerButton::Primary);
        if selection_dragging(ui.ctx(), id) != dragging {
            ui.ctx().data_mut(|data| {
                data.insert_temp(selection_drag_id(id), dragging);
            });
        }
        if bulk_edit && output.response.changed() {
            save_undo(ui.ctx(), &tab.document.text);
        }
        cp.at(2165);
        if self.focus
            && !ui.is_sizing_pass()
            && ui.memory(|memory| memory.allows_interaction(ui.layer_id()))
        {
            output.response.request_focus();
            // Window activation can follow later. Once the real editor owns
            // keyboard input, repeated requests would steal it from other fields.
            self.focus = !ui.memory(|memory| memory.has_focus(id));
            ui.ctx().request_repaint();
        }
        cp.at(2175);
        crate::ui_probe::record(ui.ctx(), "editor", output.response.rect);
        editor_speakers(ui, &output, id, &tab.document.text, &images);
        cp.at(2176);
        if crate::ui_probe::enabled() {
            crate::ui_probe::metric(
                ui.ctx(),
                "window-focused",
                f32::from(u8::from(ui.input(|input| input.focused))),
            );
            crate::ui_probe::metric(
                ui.ctx(),
                "editor-memory-focus",
                f32::from(u8::from(ui.memory(|memory| memory.has_focus(id)))),
            );
            crate::ui_probe::metric(
                ui.ctx(),
                "editor-focus-request",
                f32::from(u8::from(self.focus)),
            );
        }
        cp.at(2193);
        if output.response.has_focus() {
            crate::ui_probe::record(ui.ctx(), "editor-focused", output.response.rect);
            if let Some(range) = output.cursor_range {
                let caret = output.galley.pos_from_cursor(range.primary);
                crate::ui_probe::record(
                    ui.ctx(),
                    "editor-caret",
                    caret
                        .translate(output.galley_pos.to_vec2())
                        .expand2(egui::vec2(1.0, 0.0)),
                );
            }
        }
        cp.at(2206);
        if output.response.has_focus()
            && let Some(range) = output.cursor_range
        {
            self.selection = Some((tab.id(), range));
        }
        // A right-click on the selection keeps it for the menu (see hold_menu_click).
        cp.at(2212);
        if output.response.has_focus()
            && let Some(range) = output.cursor_range
            && range.primary.index != range.secondary.index
            && ui.memory(|memory| memory.allows_interaction(ui.layer_id()))
        {
            for rect in selection_rects(ui, &output, range, &images, &tab.document.text) {
                menu_target(ui, rect, MenuArea::Editor);
            }
        }
        cp.at(2221);
        let mut menu = egui::Popup::context_menu(&output.response);
        cp.at(2222);
        if take_menu_click(ui.ctx(), MenuArea::Editor).is_some() {
            menu = menu.open_memory(Some(egui::SetOpenCommand::Bool(true)));
        }
        cp.at(2225);
        if let Some(menu) = menu.show(|ui| self.note_menu(ui, tab, id, body_start)) {
            crate::ui_probe::record(ui.ctx(), "editor-menu", menu.response.rect);
        }
        cp.at(2228);
        if header_end > 0 && !tab.document.text.starts_with(&self.source[..header_end]) {
            tab.document.text.clone_from(&self.source);
            self.focus_range = Some((id, CCursorRange::one(CCursor::new(body_start))));
            ui.ctx().request_repaint();
            images.clear();
            updated_parsed = None;
        }
        cp.at(2235);
        let edited = updated_parsed.is_some() || (plain_text && self.source != tab.document.text);
        if let Some(parsed) = updated_parsed {
            self.sections = rustidian::folding::Sections::new(&tab.document.text, &parsed);
            self.parsed = parsed;
        }
        if edited {
            self.source.clone_from(&tab.document.text);
            // The layouter's last call laid out this text under the next version.
            self.source_version += 1;
        }
        cp.at(2242);
        if output.response.changed() {
            tab.edited();
            ui.ctx().request_repaint();
        }
        cp.at(2246);
        if callout_input
            && output.response.has_focus()
            && let Some(cursor) = output.cursor_range
            && reveal_callouts(
                &tab.document.text,
                &self.parsed,
                cursor.primary.index.0,
                &mut callout_folds,
            )
        {
            ui.ctx().request_repaint();
        }
        cp.at(2258);
        let positioned = slow("row ends", tab.document.text.len(), || {
            PositionedText::new(&output)
        });
        cp.at(2261);
        slow("heading folds", tab.document.text.len(), || {
            paint_heading_folds(ui, &positioned, &self.sections, &mut collapsed)
        });
        cp.at(2264);
        if live {
            let mut hidden = self.sections.hidden(&collapsed);
            for (callout, key) in self.parsed.callouts.iter().zip(callout_keys(&self.parsed)) {
                if callout_folds
                    .get(&key)
                    .copied()
                    .unwrap_or(callout.folded.unwrap_or(false))
                {
                    let start = tab.document.text[..callout.body.start].chars().count();
                    hidden.push(
                        start..start + tab.document.text[callout.body.clone()].chars().count(),
                    );
                }
            }
            let task_clip = output.text_clip_rect.intersect(ui.clip_rect());
            for (ordinal, task) in self.parsed.tasks.iter().enumerate() {
                let character = task.character;
                if hidden.iter().any(|range| range.contains(&character)) {
                    continue;
                }
                let point = positioned
                    .at(character)
                    .translate(output.galley_pos.to_vec2());
                let size = crate::theme::document_size(ui, 18.0);
                let rect = egui::Rect::from_center_size(
                    egui::pos2(point.min.x + size / 2.0, point.center().y),
                    egui::vec2(size, size),
                );
                if !rect.intersects(task_clip) {
                    continue;
                }
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt((id, "task", ordinal))
                        .max_rect(rect),
                );
                child.set_clip_rect(task_clip);
                let mut checked = task.checked;
                let response = crate::theme::checkbox(&mut child, &mut checked);
                if let Some(byte) = caret.filter(|byte| task.prefix.contains(byte)) {
                    ui.data_mut(|data| data.insert_temp(task_caret_id, (byte, response.id)));
                }
                crate::ui_probe::record(ui.ctx(), format!("task-live:{ordinal}"), response.rect);
                if response.clicked() {
                    crate::table_ui::checkpoint(ui.ctx(), id, &tab.document.text);
                    if rustidian::editor::toggle_task_at(&mut tab.document.text, task.marker_start)
                    {
                        crate::table_ui::checkpoint(ui.ctx(), id, &tab.document.text);
                        ui.memory_mut(|memory| memory.request_focus(id));
                        tab.edited();
                        ui.ctx().request_repaint();
                    }
                }
            }
            if let Some(action) = paint_callouts(
                ui,
                &positioned,
                &self.source,
                &self.parsed,
                active_line.as_ref(),
                &mut callout_folds,
                callout_background,
            ) {
                match action {
                    CalloutAction::Follow(link) => follow = Some(link),
                    CalloutAction::Kind(ordinal, kind) => {
                        callout_change = Some((self.parsed.callouts[ordinal].clone(), kind));
                        ui.ctx().request_repaint();
                    }
                }
            }
            ui.ctx()
                .data_mut(|data| data.insert_temp(callouts_id, callout_folds));
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(folds_id, collapsed));
        cp.at(2336);
        paint_code_blocks(
            ui,
            &positioned,
            &self.source,
            self.parsed
                .code_blocks
                .iter()
                .enumerate()
                .filter(|(_, block)| {
                    !images
                        .iter()
                        .any(|image| image.block.as_ref() == Some(&block.range))
                }),
            live,
            active_line.as_ref(),
            code_background,
        );
        cp.at(2353);
        paint_markers(
            ui,
            &positioned,
            &self.source,
            &self.parsed,
            live,
            active_line.as_ref(),
            quote_background,
        );
        cp.at(2361);
        for (ordinal, image) in images.iter().enumerate() {
            let active = active_line
                .as_ref()
                .is_some_and(|line| line.start < image.range.end && line.end >= image.range.start);
            let character = tab.document.text[..image.range.start].chars().count();
            let caret = if active || image.block.is_some() {
                positioned.at(character)
            } else {
                positioned.at_start(character)
            };
            let mut origin = output.galley_pos + caret.min.to_vec2();
            if image.block.is_some() && image.math.is_none() {
                origin.x = output.galley_pos.x;
            }
            let rect = egui::Rect::from_min_size(
                origin
                    + egui::vec2(
                        if active || image.block.is_some() && image.math.is_none() {
                            0.0
                        } else {
                            -image.size.x
                        },
                        if active {
                            crate::theme::document_line_height(ui)
                        } else if image.math.is_some() && image.block.is_none() {
                            (caret.height() - image.size.y).max(0.0) / 2.0
                        } else {
                            0.0
                        },
                    ),
                image.size,
            );
            ui.expand_to_include_rect(rect);
            if let Some(note) = &image.note {
                if let Some(vault) = vault
                    && ui.is_rect_visible(rect)
                {
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt((id, "note-embed", note.id))
                            .max_rect(egui::Rect::from_min_size(
                                rect.min,
                                egui::vec2(rect.width(), f32::INFINITY),
                            )),
                    );
                    child.set_clip_rect(rect.intersect(ui.clip_rect()));
                    let mut context = crate::note_embed_ui::Context::new(
                        vault,
                        &tab.document,
                        open_notes,
                        &mut self.embed_actions,
                        &mut self.error,
                    );
                    if context.show(
                        &mut child,
                        &mut self.embed_cache,
                        &tab.document.path,
                        note,
                        true,
                    ) {
                        let start = tab.document.text[..image.range.start].chars().count();
                        let end = tab.document.text[..image.range.end].chars().count();
                        self.focus_range = Some((
                            id,
                            CCursorRange::two(CCursor::new(end), CCursor::new(start)),
                        ));
                        ui.ctx().request_repaint();
                    }
                    crate::ui_probe::record(ui.ctx(), format!("embed:{ordinal}"), rect);
                    if active {
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("embed-source:{ordinal}"),
                            egui::Rect::from_min_size(
                                origin,
                                egui::vec2(
                                    ui.available_width(),
                                    crate::theme::document_line_height(ui),
                                ),
                            ),
                        );
                    }
                }
                continue;
            }
            if let Some(source) = &image.html {
                let id = ui.make_persistent_id((
                    "live-html",
                    &tab.document.path,
                    image.range.start,
                    image.size.x.to_bits(),
                    ui.visuals().dark_mode,
                ));
                // Keep measuring off-screen children too: their heights place everything after them.
                let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(
                    egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), f32::INFINITY)),
                ));
                child.set_clip_rect(ui.clip_rect());
                if let Some(link) = crate::preview::show_fragment(
                    &mut child,
                    &mut self.embed_cache,
                    source,
                    &tab.document.path,
                    id,
                    vault,
                ) {
                    follow = Some(link);
                }
                if rect.contains(ui.input(|input| input.pointer.hover_pos().unwrap_or_default())) {
                    let edit = ui.put(
                        egui::Rect::from_min_size(
                            rect.right_top() - egui::vec2(82.0, 0.0),
                            egui::vec2(82.0, crate::theme::space::ROW),
                        ),
                        egui::Button::new("Edit HTML"),
                    );
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("html-edit:{}", image.range.start),
                        edit.rect,
                    );
                    if edit.clicked() {
                        let source_range = image.block.as_ref().unwrap_or(&image.range);
                        let start = tab.document.text[..source_range.start].chars().count();
                        self.focus_range =
                            Some((output.response.id, CCursorRange::one(CCursor::new(start))));
                        output.response.request_focus();
                        ui.ctx().request_repaint();
                    }
                }
                crate::ui_probe::record(ui.ctx(), format!("html-live:{}", image.range.start), rect);
                continue;
            }
            if image.uri.starts_with("rust-missing-image:") {
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                crate::media_ui::broken(&mut child, &image.alt, false);
                continue;
            }
            let widget = egui::Image::new(&image.uri)
                .fit_to_exact_size(image.size)
                .sense(egui::Sense::click());
            let response = if let Some(math) = image.math {
                // Revealing one source removes its image. Keep the remaining
                // formulas' interaction identities stable across that change.
                ui.push_id((id, "live-math", math), |ui| ui.put(rect, widget))
                    .inner
            } else {
                ui.put(rect, widget)
            };
            crate::ui_probe::record(ui.ctx(), format!("embed:{ordinal}"), response.rect);
            if let Some(math) = image.math {
                crate::ui_probe::record(
                    ui.ctx(),
                    format!(
                        "math-live:{}:{math}",
                        if image.block.is_some() {
                            "display"
                        } else {
                            "inline"
                        }
                    ),
                    response.rect,
                );
            } else if image.block.is_some() {
                crate::ui_probe::record(ui.ctx(), "mermaid-live", response.rect);
            }
            if active {
                crate::ui_probe::record(
                    ui.ctx(),
                    format!("embed-source:{ordinal}"),
                    egui::Rect::from_min_size(
                        origin,
                        egui::vec2(ui.available_width(), crate::theme::document_line_height(ui)),
                    ),
                );
            }
            if response.clicked() {
                let source_range = image.block.as_ref().unwrap_or(&image.range);
                let start = tab.document.text[..source_range.start].chars().count();
                let end = tab.document.text[..source_range.end].chars().count();
                self.focus_range = Some((
                    id,
                    CCursorRange::two(CCursor::new(end), CCursor::new(start)),
                ));
                ui.ctx().request_repaint();
            }
        }
        cp.at(2489);
        let table_origins: Vec<_> = table_placements
            .iter()
            .map(|table| {
                let caret = positioned.at(table.characters.start);
                egui::pos2(output.galley_pos.x, output.galley_pos.y + caret.top())
            })
            .collect();
        cp.at(2496);
        if let Some(link) = self
            .tables
            .show(ui, tab, id, &table_placements, &table_origins)
        {
            follow = Some(link);
        }
        cp.at(2502);
        if let Some(character) = self.tables.take_exit() {
            self.focus_range = Some((id, CCursorRange::one(CCursor::new(character))));
        }
        cp.at(2505);
        if active_image && output.response.has_focus() {
            paint_image_selection(
                ui,
                &output,
                &images,
                &tab.document.text,
                selection_shape,
                selection,
            );
            if let Some(range) = output.cursor_range {
                let key = (range.primary.index.0, range.secondary.index.0);
                let now = ui.input(|input| input.time);
                if self.image_cursor != Some(key) || output.response.changed() {
                    self.image_cursor = Some(key);
                    self.image_cursor_time = now;
                }
                let cycle = (cursor_style.on_duration + cursor_style.off_duration) as f64;
                let phase = if cycle > 0.0 {
                    (now - self.image_cursor_time).max(0.0) % cycle
                } else {
                    0.0
                };
                let on = cursor_style.on_duration as f64;
                if !cursor_style.blink || cycle <= 0.0 || phase < on {
                    let caret = output.galley.pos_from_cursor(range.primary);
                    let top = output.galley_pos + caret.min.to_vec2();
                    ui.painter().line_segment(
                        [
                            top,
                            top + egui::vec2(0.0, crate::theme::document_line_height(ui)),
                        ],
                        cursor_style.stroke,
                    );
                }
                if cursor_style.blink && cycle > 0.0 {
                    let until_transition = if phase < on {
                        on - phase
                    } else {
                        cycle - phase
                    };
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_secs_f64(
                            until_transition.max(0.001),
                        ));
                }
            }
        }
        cp.at(2534);
        if jump.is_some() {
            output.response.request_focus();
            ui.ctx().request_repaint();
        }
        let scroll_to_match = find.scroll_to_match.take();
        if let Some(character) = jump.or(scroll_to_match) {
            let rect = output
                .galley
                .pos_from_cursor(CCursor::new(character))
                .translate(output.galley_pos.to_vec2());
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
        }
        crate::read_aloud_service::mark_heard(
            ui,
            id,
            &tab.document.text,
            &output.galley,
            output.galley_pos,
        );
        if crate::ui_probe::enabled()
            && let Some(range) = &selected_match
        {
            let rect = output
                .galley
                .pos_from_cursor(CCursor::new(range.start))
                .translate(output.galley_pos.to_vec2())
                .expand2(egui::vec2(1.0, 0.0));
            crate::ui_probe::record(ui.ctx(), "find-match", rect);
        }
        cp.at(2543);
        let pressed_button = ui.input(|input| {
            [egui::PointerButton::Primary, egui::PointerButton::Middle]
                .into_iter()
                .find(|button| input.pointer.button_pressed(*button))
        });
        cp.at(2548);
        if pressed_button.is_some() {
            self.pressed_link = None;
        }
        cp.at(2551);
        let mut hovered_link: Option<(String, egui::Rect, usize)> = None;
        if let Some(pointer) = output.response.hover_pos() {
            let character = output
                .galley
                .cursor_from_pos(pointer - output.galley_pos)
                .index
                .0;
            let byte = tab
                .document
                .text
                .char_indices()
                .nth(character)
                .map_or(tab.document.text.len(), |(byte, _)| byte);
            let index = self
                .parsed
                .spans
                .partition_point(|span| span.range.end <= byte);
            let link =
                self.parsed.spans.get(index).is_some_and(|span| {
                    span.style.link && !span.style.code && !span.style.property
                });
            let rendered = live
                && !active_line
                    .as_ref()
                    .is_some_and(|line| line.contains(&byte));
            let visible_hit = !link
                || !rendered
                || self.parsed.spans.get(index).is_some_and(|span| {
                    if span.style.hidden {
                        return false;
                    }
                    let start =
                        character - tab.document.text[span.range.start..byte].chars().count();
                    let end = start + tab.document.text[span.range.clone()].chars().count();
                    selection_rects(
                        ui,
                        &output,
                        CCursorRange::two(CCursor::new(start), CCursor::new(end)),
                        &images,
                        &tab.document.text,
                    )
                    .iter()
                    .any(|rect| rect.contains(pointer))
                });
            if link && (rendered || ui.input(|input| input.modifiers.command)) && visible_hit {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                if let Some(target) = link_at(&tab.document.text, character)
                    && let Some(span) = self.parsed.spans.get(index)
                {
                    let start = tab.document.text[..span.range.start].chars().count();
                    let end = start + tab.document.text[span.range.clone()].chars().count();
                    let first = output.galley.pos_from_cursor(CCursor::new(start));
                    let last = output.galley.pos_from_cursor(CCursor::new(end));
                    let anchor = first.union(last).translate(output.galley_pos.to_vec2());
                    hovered_link = Some((target.clone(), anchor, character));
                    if ui.input(|input| input.modifiers.command) {
                        crate::page_preview::offer(ui, &tab.document.path, &target, anchor);
                    }
                }
                if let Some(button) = pressed_button
                    && let Some(target) = link_at(&tab.document.text, character)
                {
                    self.pressed_link = Some((tab.id(), button, target));
                }
            }
        }
        cp.at(2595);
        if self
            .pressed_link
            .as_ref()
            .is_some_and(|(_, button, _)| ui.input(|input| input.pointer.button_released(*button)))
            && let Some((tab_id, button, target)) = self.pressed_link.take()
            && tab_id == tab.id()
            && output.response.clicked_by(button)
        {
            follow = Some(target);
        }
        cp.at(2605);
        if crate::ui_probe::enabled() {
            // Table cells can edit the document after this frame's text layout.
            // Probe the same source that owns the parsed ranges and galley.
            let mut character = 0;
            for span in &self.parsed.spans {
                let length = self.source[span.range.clone()].chars().count();
                if span.style.link
                    && !span.style.hidden
                    && !span.style.code
                    && !span.style.property
                    && let Some(target) = link_at(&self.source, character)
                {
                    let first = output.galley.pos_from_cursor(CCursor::new(character));
                    let last = output
                        .galley
                        .pos_from_cursor(CCursor::new(character + length.min(3)));
                    crate::ui_probe::record(
                        ui.ctx(),
                        format!("editor-link:{target}"),
                        first.union(last).translate(output.galley_pos.to_vec2()),
                    );
                }
                character += length;
            }
        }
        // Keep the popup alive while its button owns the press/release sequence.
        cp.at(2631);
        let pointer_in_completion = self.completion_popup.take().is_some_and(|(target, rect)| {
            target == id
                && ui.input(|input| {
                    input
                        .pointer
                        .interact_pos()
                        .is_some_and(|pos| rect.contains(pos))
                })
        });
        cp.at(2640);
        let completion_cursor = output.cursor_range.or_else(|| {
            pointer_in_completion
                .then(|| {
                    TextEditState::load(ui.ctx(), id).and_then(|state| state.cursor.char_range())
                })
                .flatten()
        });
        cp.at(2647);
        if (output.response.has_focus() || pointer_in_completion)
            && !self.completion_dismissed
            && let Some(cursor) = completion_cursor
            && let Some(completion) = link_completion(&tab.document.text, cursor.primary.index.0)
        {
            let candidates = link_candidates(vault, &tab.document, &completion, files, open_notes);
            let caret = output
                .galley
                .pos_from_cursor(cursor.primary)
                .translate(output.galley_pos.to_vec2());
            let screen = ui.ctx().content_rect();
            let height = (candidates.len().max(1) as f32 * 34.0 + 18.0).min(310.0);
            let position = egui::pos2(
                caret.left().min(screen.right() - 350.0).max(screen.left()),
                if caret.bottom() + height < screen.bottom() {
                    caret.bottom() + 4.0
                } else {
                    (caret.top() - height).max(screen.top())
                },
            );
            let mut chosen = None;
            let popup = egui::Area::new(id.with("link-completion"))
                .order(egui::Order::Foreground)
                .fixed_pos(position)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(330.0);
                        for (index, candidate) in candidates.iter().enumerate() {
                            let is_selected = index == self.completion_selected;
                            let response = ui.add(
                                egui::Button::new(RichText::new(&candidate.label).size(14.0))
                                    .selected(is_selected)
                                    .frame_when_inactive(is_selected)
                                    .min_size(egui::vec2(330.0, crate::theme::space::CONTROL)),
                            );
                            crate::ui_probe::record(
                                ui.ctx(),
                                format!("link-completion:{}", candidate.probe()),
                                response.rect,
                            );
                            if response.clicked() {
                                chosen = Some(index);
                            }
                        }
                        if candidates.is_empty() {
                            ui.label(
                                RichText::new(if completion.query.contains('#') {
                                    "No matching headings or blocks."
                                } else {
                                    "No matching files. Finish the link to create a note."
                                })
                                .size(13.0)
                                .weak(),
                            );
                        }
                    });
                });
            self.completion_popup = Some((id, popup.response.rect));
            if let Some(candidate) = chosen.and_then(|index| candidates.get(index)) {
                self.choose_link_candidate(ui.ctx(), tab, id, &completion, candidate);
            }
        }

        // Notion-style link strip: hovering a rendered link offers its target,
        // Open, and an x that strips the markup while keeping the visible text.
        cp.at(2680);
        let popup_key = id.with("link-hover-state");
        if let Some((target, anchor, character)) = &hovered_link {
            ui.ctx().data_mut(|data| {
                data.insert_temp(popup_key, (target.clone(), *anchor, *character));
            });
        }
        let stored_link = ui
            .ctx()
            .data_mut(|data| data.get_temp::<(String, egui::Rect, usize)>(popup_key));
        if let Some((target, anchor, character)) = stored_link {
            let screen = ui.ctx().content_rect();
            let position = egui::pos2(
                anchor.left().min(screen.right() - 250.0).max(screen.left()),
                if anchor.top() - screen.top() >= 48.0 {
                    anchor.top() - 48.0
                } else {
                    anchor.bottom() + 4.0
                },
            );
            let mut open_clicked = false;
            let mut unlink_clicked = false;
            let popup = egui::Area::new(id.with("link-unlink"))
                .order(egui::Order::Foreground)
                .fixed_pos(position)
                .show(ui.ctx(), |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = crate::theme::space::S;
                            let mut label =
                                rustidian::paths::decode(&target).unwrap_or_else(|| target.clone());
                            if label.chars().count() > 34 {
                                label = label.chars().take(33).collect::<String>() + "…";
                            }
                            ui.label(RichText::new(label).size(12.5).weak());
                            let (open, unlink) = crate::theme::link_actions(ui);
                            crate::ui_probe::record(ui.ctx(), "editor-link-open", open.rect);
                            open_clicked = open.clicked();
                            crate::ui_probe::record(ui.ctx(), "editor-link-unlink", unlink.rect);
                            crate::ui_probe::record(ui.ctx(), "editor-link-popup", ui.min_rect());
                            if unlink.clicked() {
                                unlink_clicked = true;
                            }
                        });
                    });
                });
            crate::page_preview::reserve_link_controls(ui.ctx(), anchor, popup.response.rect);
            if open_clicked {
                follow = Some(target.clone());
            }
            if unlink_clicked {
                let mut state = TextEditState::load(ui.ctx(), id).unwrap_or_default();
                let previous = state
                    .cursor
                    .char_range()
                    .unwrap_or_else(|| CCursorRange::one(CCursor::new(character)));
                let mut undoer = state.undoer();
                let before = (previous, tab.document.text.clone());
                if let Some(range) = rustidian::editor::unlink_at(&mut tab.document.text, character)
                {
                    undoer.add_undo(&before);
                    let cursor =
                        CCursorRange::two(CCursor::new(range.start), CCursor::new(range.end));
                    state.cursor.set_char_range(Some(cursor));
                    undoer.add_undo(&(cursor, tab.document.text.clone()));
                    state.set_undoer(undoer);
                    state.store(ui.ctx(), id);
                    tab.edited();
                    self.focus = true;
                    ui.memory_mut(|memory| memory.request_focus(id));
                    ui.ctx().request_repaint();
                }
                ui.ctx().data_mut(|data| {
                    data.remove::<(String, egui::Rect, usize)>(popup_key);
                });
            } else {
                let pointer = ui.input(|input| input.pointer.interact_pos());
                let over_link = pointer.is_some_and(|pos| anchor.expand(4.0).contains(pos));
                let over_popup =
                    pointer.is_some_and(|pos| popup.response.rect.expand(8.0).contains(pos));
                if !over_link && !over_popup && hovered_link.is_none() {
                    ui.ctx().data_mut(|data| {
                        data.remove::<(String, egui::Rect, usize)>(popup_key);
                    });
                }
            }
        }
        // Finish source-indexed overlays before changing a marker's byte length.
        cp.at(2709);
        if let Some((callout, kind)) = callout_change {
            crate::table_ui::checkpoint(ui.ctx(), id, &tab.document.text);
            if callout.change_kind(&mut tab.document.text, kind) {
                crate::table_ui::checkpoint(ui.ctx(), id, &tab.document.text);
                tab.edited();
                self.focus = true;
                ui.ctx().request_repaint();
            }
        }
        cp.at(2718);
        if let Some(vault) = vault
            && let Some(state) = TextEditState::load(ui.ctx(), id)
        {
            ui.ctx().data_mut(|data| {
                data.get_temp_mut_or_default::<Histories>(histories(&vault.root))
                    .insert(tab.document.path.clone(), state);
            });
        }
        cp.at(2726);
        if let Some((text, pos)) = dropped {
            let cursor = output.galley.cursor_from_pos(pos - output.galley_pos);
            self.selection = Some((tab.id(), CCursorRange::one(cursor)));
            self.insert_text(tab, text);
            ui.ctx().request_repaint();
        }
        follow
    }
}

fn set_cursor(ctx: &egui::Context, id: egui::Id, caret: usize) {
    set_cursor_range(ctx, id, CCursorRange::one(CCursor::new(caret)));
}

fn set_cursor_range(ctx: &egui::Context, id: egui::Id, range: CCursorRange) {
    let mut state = TextEditState::load(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(range));
    state.store(ctx, id);
}

fn retain_visible_images(
    images: &mut Vec<LiveImage>,
    sections: &rustidian::folding::Sections,
    collapsed: &HashSet<String>,
) {
    if collapsed.is_empty() {
        return;
    }
    images.retain(|image| {
        !sections.0.iter().any(|section| {
            collapsed.contains(&section.key) && section.body.contains(&image.range.start)
        })
    });
}

fn callout_keys(parsed: &Markdown) -> Vec<String> {
    let mut occurrences = HashMap::new();
    parsed
        .callouts
        .iter()
        .map(|callout| {
            let identity = format!("{}\u{1f}{}", callout.identifier, callout.title);
            let count = occurrences.entry(identity.clone()).or_insert(0);
            let key = format!("{identity}\u{1f}{count}");
            *count += 1;
            key
        })
        .collect()
}

fn reveal_callouts(
    source: &str,
    parsed: &Markdown,
    character: usize,
    folded: &mut HashMap<String, bool>,
) -> bool {
    let mut changed = false;
    for (callout, key) in parsed.callouts.iter().zip(callout_keys(parsed)) {
        let start = source[..callout.body.start].chars().count();
        let end = start + source[callout.body.clone()].chars().count();
        if ((start..end).contains(&character)
            || start < end && character == end && end == source.chars().count())
            && folded
                .get(&key)
                .copied()
                .unwrap_or(callout.folded.unwrap_or(false))
        {
            folded.insert(key, false);
            changed = true;
        }
    }
    changed
}

enum CalloutAction {
    Follow(String),
    Kind(usize, rustidian::callouts::Kind),
}

#[allow(clippy::too_many_arguments)]
fn paint_callouts(
    ui: &mut egui::Ui,
    positioned: &PositionedText<'_>,
    source: &str,
    parsed: &Markdown,
    active_line: Option<&Range<usize>>,
    folded: &mut HashMap<String, bool>,
    background: egui::layers::ShapeIdx,
) -> Option<CalloutAction> {
    let output = positioned.output;
    let mut shapes = Vec::new();
    let mut action = None;
    for (ordinal, (callout, key)) in parsed.callouts.iter().zip(callout_keys(parsed)).enumerate() {
        let start = source[..callout.header.start].chars().count();
        let first = positioned.at(start).translate(output.galley_pos.to_vec2());
        if first.height() <= 0.0 {
            continue;
        }
        let last_byte = callout.range.start
            + source[callout.range.clone()]
                .trim_end_matches(['\r', '\n'])
                .len();
        let end = source[..last_byte].chars().count();
        let last = positioned.at(end).translate(output.galley_pos.to_vec2());
        let depth = parsed
            .callouts
            .iter()
            .filter(|parent| {
                parent.range.start < callout.range.start
                    && parent.range.contains(&callout.range.start)
            })
            .count();
        let rect = egui::Rect::from_min_max(
            egui::pos2(
                output.response.rect.left() + depth as f32 * 24.0,
                first.top(),
            ),
            egui::pos2(
                output.response.rect.right(),
                last.bottom().max(first.bottom()),
            ),
        );
        if !rect.intersects(ui.clip_rect()) {
            continue;
        }
        shapes.push(egui::Shape::rect_filled(
            rect,
            7,
            crate::callout_ui::background(ui, callout.kind),
        ));
        let collapsed = folded
            .get(&key)
            .copied()
            .unwrap_or(callout.folded.unwrap_or(false));
        if !collapsed && !callout.body.is_empty() {
            let body = positioned
                .at(source[..callout.body.start].chars().count())
                .translate(output.galley_pos.to_vec2());
            crate::ui_probe::record(
                ui.ctx(),
                format!("callout-body:{ordinal}"),
                egui::Rect::from_min_max(egui::pos2(rect.left(), body.top()), rect.max),
            );
        }
        let active = active_line.is_some_and(|line| {
            line.start < callout.header.end && line.end >= callout.header.start
        });
        if active {
            continue;
        }
        let header_rect = egui::Rect::from_min_max(
            rect.min + egui::vec2(24.0, 12.0),
            egui::pos2(rect.right() - 12.0, first.bottom() - 12.0),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt(("live-callout", ordinal))
                .max_rect(header_rect),
            |ui| {
                let (header, link) = crate::callout_ui::header(ui, callout, ordinal, collapsed);
                if let Some(link) = link {
                    action = Some(CalloutAction::Follow(link));
                } else if header.clicked() && callout.folded.is_some() {
                    folded.insert(key, !collapsed);
                    set_cursor(ui.ctx(), output.response.id, start);
                    ui.memory_mut(|memory| memory.surrender_focus(output.response.id));
                    ui.ctx().request_repaint();
                }
                if header.double_clicked() {
                    set_cursor(
                        ui.ctx(),
                        output.response.id,
                        source[..callout.marker.end].chars().count(),
                    );
                    ui.memory_mut(|memory| memory.request_focus(output.response.id));
                    ui.ctx().request_repaint();
                }
                if header.secondary_clicked() {
                    ui.memory_mut(|memory| memory.surrender_focus(output.response.id));
                }
                header.context_menu(|ui| {
                    crate::theme::menu_style(ui);
                    for kind in rustidian::callouts::Kind::ALL {
                        let response = ui.selectable_label(kind == callout.kind, kind.identifier());
                        crate::ui_probe::record(
                            ui.ctx(),
                            format!("callout-type:{}", kind.identifier()),
                            response.rect,
                        );
                        if response.clicked() {
                            action = Some(CalloutAction::Kind(ordinal, kind));
                            ui.close();
                        }
                    }
                });
            },
        );
    }
    ui.painter().set(background, egui::Shape::Vec(shapes));
    action
}

fn reserve_table_rows(galley: &mut Arc<egui::Galley>, tables: &[crate::table_ui::Placement]) {
    if tables.is_empty() {
        return;
    }
    let galley = Arc::make_mut(galley);
    let heights: Vec<_> = galley
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            galley
                .rows
                .get(index + 1)
                .map_or(galley.rect.max.y, |next| next.pos.y)
                - row.pos.y
        })
        .collect();
    let mut character = 0;
    let mut offset = 0.0;
    let mut table_index = 0;
    let mut bounds = egui::Rect::NOTHING;
    for (index, row) in galley.rows.iter_mut().enumerate() {
        while tables
            .get(table_index)
            .is_some_and(|table| table.characters.end <= character)
        {
            table_index += 1;
        }
        let length = row.char_count_including_newline().0;
        row.pos.y += offset;
        if let Some(table) = tables
            .get(table_index)
            .filter(|table| table.characters.contains(&character))
        {
            let height = if character == table.characters.start {
                table.height() + 2.0
            } else {
                0.0
            };
            let mut data = row.row.clone_without_visuals();
            data.size.y = height;
            row.row = Arc::new(data);
            offset += height - heights[index];
        } else {
            bounds |= row.visuals.mesh_bounds.translate(row.pos.to_vec2());
        }
        character += length;
    }
    galley.rect.max.y += offset;
    galley.mesh_bounds = bounds;
}

fn collapse_rows(galley: &mut Arc<egui::Galley>, hidden: &[Range<usize>]) {
    if hidden.is_empty() {
        return;
    }
    let galley = Arc::make_mut(galley);
    let heights: Vec<_> = galley
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            galley
                .rows
                .get(index + 1)
                .map_or(galley.rect.max.y, |next| next.pos.y)
                - row.pos.y
        })
        .collect();
    let mut character = 0;
    let mut removed = 0.0;
    let mut hidden_index = 0;
    let total = galley.job.text.chars().count();
    let mut bounds = egui::Rect::NOTHING;
    for (index, row) in galley.rows.iter_mut().enumerate() {
        let length = row.char_count_including_newline().0;
        row.pos.y -= removed;
        while hidden
            .get(hidden_index)
            .is_some_and(|range| range.end <= character && character != total)
        {
            hidden_index += 1;
        }
        if hidden.get(hidden_index).is_some_and(|range| {
            range.contains(&character) || character == range.end && character == total
        }) {
            removed += heights[index];
            let mut data = row.row.clone_without_visuals();
            data.size.y = 0.0;
            row.row = Arc::new(data);
        } else {
            bounds |= row.visuals.mesh_bounds.translate(row.pos.to_vec2());
        }
        character += length;
    }
    galley.rect.max.y -= removed;
    galley.mesh_bounds = bounds;
}

/// Rows inside `align="center"` HTML sit in the middle of the page, as GitHub shows them.
fn center_rows(
    galley: &mut Arc<egui::Galley>,
    text: &str,
    centered: &[Range<usize>],
    fraction: f32,
) {
    let width = galley.job.wrap.max_width;
    if centered.is_empty() || !width.is_finite() {
        return;
    }
    let ranges: Vec<_> = centered
        .iter()
        .map(|range| {
            text[..range.start].chars().count()..text[..range.end.min(text.len())].chars().count()
        })
        .collect();
    let galley = Arc::make_mut(galley);
    let mut character = 0;
    let mut bounds = egui::Rect::NOTHING;
    let mut right = galley.rect.max.x;
    for row in &mut galley.rows {
        let length = row.char_count_including_newline().0;
        if ranges.iter().any(|range| range.contains(&character)) {
            row.pos.x += ((width - row.row.size.x) * fraction).max(0.0);
            right = right.max(row.pos.x + row.row.size.x);
        }
        if row.row.size.y > 0.0 {
            bounds |= row.visuals.mesh_bounds.translate(row.pos.to_vec2());
        }
        character += length;
    }
    galley.rect.max.x = right;
    galley.mesh_bounds = bounds;
}

fn paint_heading_folds(
    ui: &mut egui::Ui,
    positioned: &PositionedText<'_>,
    sections: &rustidian::folding::Sections,
    collapsed: &mut HashSet<String>,
) {
    let output = positioned.output;
    for (index, section) in sections.0.iter().enumerate() {
        let heading = positioned
            .at(section.heading_chars.start)
            .translate(output.galley_pos.to_vec2());
        if heading.height() <= 0.0 {
            continue;
        }
        let row = egui::Rect::from_min_max(
            egui::pos2(output.response.rect.left(), heading.top()),
            egui::pos2(output.response.rect.right(), heading.bottom()),
        );
        if !row.intersects(ui.clip_rect()) {
            continue;
        }
        crate::ui_probe::record(ui.ctx(), format!("edit-heading:{index}"), row);
        if section.body_chars.is_empty() {
            continue;
        }
        let folded = collapsed.contains(&section.key);
        let body = positioned
            .at(section.body_chars.start)
            .translate(output.galley_pos.to_vec2());
        if !folded && body.height() > 0.0 {
            crate::ui_probe::record(
                ui.ctx(),
                format!("edit-body:{index}"),
                body.expand2(egui::vec2(8.0, 0.0)),
            );
        }
        let rect = egui::Rect::from_center_size(
            egui::pos2(row.left() - 16.0, row.center().y),
            egui::vec2(16.0, 18.0),
        );
        let toggle = ui.interact(
            rect,
            output.response.id.with(("heading-fold", &section.key)),
            egui::Sense::click(),
        );
        crate::ui_probe::record(ui.ctx(), format!("edit-fold:{index}"), rect);
        if toggle.clicked() {
            output.response.request_focus();
            if folded {
                collapsed.remove(&section.key);
            } else {
                collapsed.insert(section.key.clone());
                if let Some(mut state) = TextEditState::load(ui.ctx(), output.response.id)
                    && state.cursor.char_range().is_some_and(|cursor| {
                        section.body_chars.contains(&cursor.primary.index.0)
                            || cursor.primary.index.0 == section.body_chars.end
                                && section.body_chars.end == output.galley.end().index.0
                    })
                {
                    state
                        .cursor
                        .set_char_range(Some(CCursorRange::one(CCursor::new(
                            section.heading_chars.end.saturating_sub(1),
                        ))));
                    state.store(ui.ctx(), output.response.id);
                }
            }
            ui.ctx().request_repaint();
        }
        if folded
            || row.contains(ui.input(|input| input.pointer.hover_pos().unwrap_or_default()))
            || toggle.hovered()
            || toggle.has_focus()
        {
            crate::theme::disclosure(ui, if folded { 0.0 } else { 1.0 }, &toggle);
        }
        toggle.on_hover_text(if folded {
            "Expand section"
        } else {
            "Collapse section"
        });
    }
}

fn space_rows(
    galley: &mut Arc<egui::Galley>,
    source: &str,
    parsed: &Markdown,
    live: bool,
    images: &[LiveImage],
    active_line: Option<&Range<usize>>,
) {
    let galley = Arc::make_mut(galley);
    let mut character = 0;
    let mut byte = 0;
    let mut offset = 0.0;
    let mut line_start = true;
    let mut list_line = false;
    let mut scalars = source.chars();
    let active_images: Vec<_> = images
        .iter()
        .filter(|image| {
            active_line
                .is_some_and(|line| line.start < image.range.end && line.end >= image.range.start)
        })
        .map(|image| {
            (
                source[..image.range.end].chars().count() - 1,
                image.size.y + 16.0,
            )
        })
        .collect();
    for row in &mut galley.rows {
        if live && line_start && parsed.heading_starts.binary_search(&byte).is_ok() {
            offset += 16.0;
        }
        if line_start {
            list_line = parsed.item_starts.binary_search(&byte).is_ok();
            if list_line {
                offset += 1.35;
            }
        }
        row.pos.y += offset;
        let length = row.char_count_excluding_newline().0;
        let row_end = character + length;
        let extra = active_images
            .iter()
            .filter_map(|&(closing, height)| {
                (closing >= character && closing < row_end).then_some(height)
            })
            .fold(0.0, f32::max);
        if extra > 0.0 {
            Arc::make_mut(&mut row.row).size.y += extra;
            offset += extra;
        }
        line_start = row.ends_with_newline;
        character = row_end + usize::from(row.ends_with_newline);
        byte += scalars
            .by_ref()
            .take(length + usize::from(row.ends_with_newline))
            .map(char::len_utf8)
            .sum::<usize>();
        if list_line && (line_start || byte == source.len()) {
            offset += 1.35;
        }
    }
    galley.rect.max.y += offset;
    galley.mesh_bounds.max.y += offset;
}

fn paint_code_blocks<'a>(
    ui: &egui::Ui,
    positioned: &PositionedText<'_>,
    source: &str,
    blocks: impl Iterator<Item = (usize, &'a rustidian::editor::CodeBlock)>,
    live: bool,
    active_line: Option<&Range<usize>>,
    background: egui::layers::ShapeIdx,
) {
    let output = positioned.output;
    let mut shapes = Vec::new();
    let mut previous_byte = 0;
    let mut character = 0;
    for (ordinal, block) in blocks {
        character += source[previous_byte..block.range.start].chars().count();
        let start = character;
        let end_byte = block.range.end
            - (source[block.range.clone()].len()
                - source[block.range.clone()]
                    .trim_end_matches(['\r', '\n'])
                    .len());
        character += source[block.range.start..end_byte].chars().count();
        let end = character;
        previous_byte = end_byte;
        let first = positioned.at(start);
        let last = positioned.at(end);
        if first.height() <= 0.0 && last.height() <= 0.0 {
            continue;
        }
        let rect = egui::Rect::from_min_max(
            egui::pos2(
                output.response.rect.left(),
                output.galley_pos.y + first.top(),
            ),
            egui::pos2(
                output.response.rect.right(),
                output.galley_pos.y + last.bottom(),
            ),
        );
        if !rect.intersects(ui.clip_rect()) {
            continue;
        }
        shapes.push(egui::Shape::rect_filled(
            rect,
            6,
            ui.visuals().code_bg_color,
        ));
        crate::ui_probe::record(ui.ctx(), format!("code-block:{ordinal}"), rect);
        let active = !live
            || active_line
                .is_some_and(|line| line.start < block.range.end && line.end >= block.range.start);
        if active {
            crate::ui_probe::record(ui.ctx(), format!("code-source:{ordinal}"), rect);
        }
        if let Some(code) = block.content(source) {
            crate::code_ui::copy(
                ui,
                output.response.id.with(block.range.start),
                rect,
                code,
                ordinal,
                false,
            );
        }
        if !ui.rect_contains_pointer(rect)
            && !active
            && let Some(language) = block.language.split_whitespace().next()
        {
            ui.painter().text(
                rect.right_top() + egui::vec2(-12.0, 6.0),
                egui::Align2::RIGHT_TOP,
                language,
                FontId::proportional(12.0),
                ui.visuals().weak_text_color(),
            );
        }
    }
    ui.painter().set(background, egui::Shape::Vec(shapes));
}

fn paint_markers(
    ui: &egui::Ui,
    positioned: &PositionedText<'_>,
    source: &str,
    parsed: &Markdown,
    live: bool,
    active_line: Option<&Range<usize>>,
    quote_background: egui::layers::ShapeIdx,
) {
    let output = positioned.output;
    let mut previous_byte = 0;
    let mut character = 0;
    let mut position = |byte| {
        if byte < previous_byte {
            previous_byte = 0;
            character = 0;
        }
        character += source[previous_byte..byte].chars().count();
        previous_byte = byte;
        positioned
            .at(character)
            .translate(output.galley_pos.to_vec2())
    };
    for (ordinal, range) in parsed.setext_markers.iter().enumerate() {
        let start = position(range.start);
        let end = position(range.end);
        crate::ui_probe::record(
            ui.ctx(),
            format!("setext:{ordinal}"),
            egui::Rect::from_min_max(start.min, egui::pos2(end.left(), end.bottom())),
        );
    }
    if !live {
        ui.painter()
            .set(quote_background, egui::Shape::Vec(Vec::new()));
        return;
    }
    // `--blockquote-background-color` fills each quote line's real block area
    // behind the text (a reserved slot below the galley, not a per-glyph
    // highlight), and `--blockquote-border-color` paints the same bar.
    let quote_fill = crate::theme::blockquote_background(ui);
    let mut fills = Vec::new();
    let bar = crate::theme::blockquote_border(ui).color;
    for (ordinal, quote) in parsed.quotes.iter().enumerate() {
        if parsed
            .callouts
            .iter()
            .any(|callout| callout.range.contains(&quote.range.end))
        {
            continue;
        }
        let start = position(quote.range.start);
        let end_byte = source[quote.range.end..]
            .find('\n')
            .map_or(source.len(), |end| quote.range.end + end);
        let end = position(end_byte);
        let active = active_line
            .is_some_and(|line| line.start <= quote.range.start && line.end >= quote.range.end);
        let left = start.left() - 17.0 * quote.depth as f32;
        let rect = egui::Rect::from_min_max(
            egui::pos2(left, start.top()),
            egui::pos2(output.response.rect.right(), end.bottom()),
        );
        if let Some(fill) = quote_fill {
            fills.push(egui::Shape::rect_filled(rect, 0.0, fill));
        }
        for depth in 0..quote.depth {
            ui.painter().rect_filled(
                egui::Rect::from_min_max(
                    rect.min + egui::vec2(17.0 * depth as f32, 0.0),
                    egui::pos2(left + 17.0 * depth as f32 + 2.0, rect.bottom()),
                ),
                0.0,
                bar,
            );
        }
        crate::ui_probe::record(ui.ctx(), format!("quote:{ordinal}"), rect);
        if active {
            crate::ui_probe::record(ui.ctx(), format!("quote-source:{ordinal}"), rect);
        }
    }
    ui.painter().set(quote_background, egui::Shape::Vec(fills));
}

fn paint_image_selection(
    ui: &egui::Ui,
    output: &egui::text_edit::TextEditOutput,
    images: &[LiveImage],
    source: &str,
    shape: egui::layers::ShapeIdx,
    color: Color32,
) {
    let Some(range) = output.cursor_range else {
        return;
    };
    let shapes = selection_rects(ui, output, range, images, source)
        .into_iter()
        .map(|rect| egui::Shape::rect_filled(rect, 0.0, color))
        .collect();
    ui.painter().set(shape, egui::Shape::Vec(shapes));
}

#[derive(Clone)]
struct SpeechBlock {
    index: usize,
    heading: u8,
    range: std::ops::Range<usize>,
    section_end: usize,
    start: usize,
    end: usize,
}

fn collect_speech_blocks(source: &str) -> Vec<SpeechBlock> {
    let mut raw: Vec<(u8, std::ops::Range<usize>)> = Vec::new();
    let mut item_stack: Vec<(std::ops::Range<usize>, bool, Option<usize>)> = Vec::new();
    for (event, range) in pulldown_cmark::Parser::new(source).into_offset_iter() {
        match event {
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Heading { level, .. }) => {
                if let Some(item) = item_stack.last_mut() {
                    item.1 = true;
                }
                let heading = match level {
                    pulldown_cmark::HeadingLevel::H1 => 1,
                    pulldown_cmark::HeadingLevel::H2 => 2,
                    pulldown_cmark::HeadingLevel::H3 => 3,
                    pulldown_cmark::HeadingLevel::H4 => 4,
                    pulldown_cmark::HeadingLevel::H5 => 5,
                    pulldown_cmark::HeadingLevel::H6 => 6,
                };
                raw.push((heading, range));
            }
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Paragraph) => {
                if let Some(item) = item_stack.last_mut() {
                    item.1 = true;
                }
                raw.push((0, range));
            }
            pulldown_cmark::Event::Start(pulldown_cmark::Tag::Item) => {
                item_stack.push((range, false, None));
            }
            pulldown_cmark::Event::Start(
                pulldown_cmark::Tag::List(_)
                | pulldown_cmark::Tag::BlockQuote(_)
                | pulldown_cmark::Tag::CodeBlock(_),
            ) => {
                if let Some(item) = item_stack.last_mut()
                    && item.2.is_none()
                {
                    item.2 = Some(range.start);
                }
            }
            pulldown_cmark::Event::End(pulldown_cmark::TagEnd::Item) => {
                if let Some((item_range, has_para, first_nested)) = item_stack.pop()
                    && !has_para
                {
                    let end =
                        first_nested.map_or(item_range.end, |nested| nested.min(item_range.end));
                    if item_range.start < end && !source[item_range.start..end].trim().is_empty() {
                        raw.push((0, item_range.start..end));
                    }
                }
            }
            _ => {}
        }
    }
    raw.sort_by_key(|(_, range)| range.start);

    let mut byte = 0;
    let mut chars = 0;
    let mut blocks: Vec<SpeechBlock> = Vec::with_capacity(raw.len());
    for (index, (heading, mut range)) in raw.into_iter().enumerate() {
        while range.end > range.start && matches!(source.as_bytes()[range.end - 1], b'\n' | b'\r') {
            range.end -= 1;
        }
        chars += source[byte..range.start].chars().count();
        let start = chars;
        chars += source[range.start..range.end].chars().count();
        byte = range.end;
        blocks.push(SpeechBlock {
            index,
            heading,
            range,
            section_end: source.len(),
            start,
            end: chars,
        });
    }
    for i in 0..blocks.len() {
        let heading = blocks[i].heading;
        blocks[i].section_end = if heading == 0 {
            blocks[i].range.end
        } else {
            blocks[i + 1..]
                .iter()
                .find(|later| later.heading > 0 && later.heading <= heading)
                .map_or(source.len(), |later| later.range.start)
        };
    }
    blocks
}

/// Show speakers for the selection, headings (sections), paragraphs and tight list items beneath the pointer.
fn editor_speakers(
    ui: &mut egui::Ui,
    output: &egui::text_edit::TextEditOutput,
    id: egui::Id,
    source: &str,
    images: &[LiveImage],
) {
    let shown = id.with("editor-read-aloud-shown");
    let pressed = ui.input(|input| {
        input
            .pointer
            .primary_pressed()
            .then(|| input.pointer.interact_pos())
            .flatten()
    });
    if let Some(text) = crate::read_aloud_service::selection_speaker_pressed(
        ui,
        shown,
        id.with("read-aloud-selection"),
    ) {
        crate::read_aloud_service::speak(ui.ctx(), rustidian::speech_text::chunks(&text));
        return;
    }
    let clip = ui.clip_rect();
    let (anchor, text) = if output.response.has_focus()
        && let Some(range) = output.cursor_range
        && !range.is_empty()
        && !ui.input(|input| input.pointer.any_down())
    {
        let sorted = range.as_sorted_char_range();
        let selected: String = source
            .chars()
            .skip(sorted.start.0)
            .take(sorted.end.0 - sorted.start.0)
            .collect();
        let text = rustidian::speech_text::snap(source, &selected);
        let caret = output
            .galley
            .pos_from_cursor(range.primary)
            .translate(output.galley_pos.to_vec2());
        (Some(caret.right_bottom() + egui::vec2(10.0, 6.0)), text)
    } else {
        (None, String::new())
    };
    if let Some(rect) = crate::read_aloud_service::floating_button_rect(clip, anchor) {
        let text = if anchor.is_none() {
            source.to_owned()
        } else {
            text
        };
        crate::ui_probe::record(ui.ctx(), "read-aloud-selection", rect);
        crate::read_aloud_service::floating_speaker_button(
            ui,
            rect,
            clip,
            id.with("read-aloud-selection"),
            "Read aloud",
        );
        ui.ctx()
            .data_mut(|data| data.insert_temp(shown, (rect, text)));
    } else {
        ui.ctx()
            .data_mut(|data| data.remove::<(egui::Rect, String)>(shown));
    }

    let Some(pointer) = ui.input(|input| input.pointer.hover_pos()) else {
        return;
    };
    if !output
        .response
        .rect
        .expand(24.0)
        .intersect(ui.clip_rect())
        .contains(pointer)
    {
        return;
    }
    type Blocks = (String, Vec<SpeechBlock>);
    let cache_id = id.with("editor-speech-blocks");
    let cached = ui
        .ctx()
        .data(|data| data.get_temp::<std::sync::Arc<Blocks>>(cache_id));
    let blocks = cached.filter(|cache| cache.0 == source).unwrap_or_else(|| {
        let cache = std::sync::Arc::new((source.to_owned(), collect_speech_blocks(source)));
        ui.ctx()
            .data_mut(|data| data.insert_temp(cache_id, cache.clone()));
        cache
    });
    let character = output
        .galley
        .cursor_from_pos(pointer - output.galley_pos)
        .index
        .0;
    let clip = ui.clip_rect();
    let nearest = blocks.1.partition_point(|block| block.end < character);
    for block in blocks.1.iter().skip(nearest.saturating_sub(1)).take(4) {
        let block_range = CCursorRange::two(CCursor::new(block.start), CCursor::new(block.end));
        let rects = selection_rects(ui, output, block_range, images, source);
        let Some(first) = rects.first().copied() else {
            continue;
        };
        let block_bounds = rects.iter().copied().fold(first, egui::Rect::union);
        crate::ui_probe::record(
            ui.ctx(),
            format!("editor-speech-block:{}", block.index),
            first,
        );
        // The heading disclosure occupies the left gutter. A paragraph speaker
        // takes the gutter when it fits, else the end of the first or last row,
        // and never covers text: a packed paragraph shows no speaker.
        let (x, y) = if block.heading > 0 {
            (
                (first.right() + 12.0).min(clip.right() - 12.0),
                first.center().y,
            )
        } else if first.left() - 28.0 >= clip.left() {
            (first.left() - 20.0, first.center().y)
        } else if first.right() + 33.0 <= clip.right() {
            (first.right() + 12.0, first.center().y)
        } else if let Some(last) = rects
            .last()
            .copied()
            .filter(|last| last != &first && last.right() + 33.0 <= clip.right())
        {
            (last.right() + 12.0, last.center().y)
        } else {
            continue;
        };
        let speaker = egui::Rect::from_center_size(egui::pos2(x, y), egui::vec2(18.0, 18.0));
        if !crate::read_aloud::text_speakers_hidden()
            && block_bounds
                .union(speaker)
                .expand2(egui::vec2(6.0, 2.0))
                .contains(pointer)
            && (pressed.is_some() || !ui.input(|input| input.pointer.any_down()))
        {
            crate::ui_probe::record(
                ui.ctx(),
                format!("read-aloud-block:{}", block.index),
                speaker,
            );
            let hint = if block.heading > 0 {
                "Read this section aloud"
            } else {
                "Read this paragraph aloud"
            };
            if crate::read_aloud_service::speaker_button(
                ui,
                speaker,
                id.with(("read-aloud-block", block.index)),
                hint,
            ) {
                crate::read_aloud_service::speak(
                    ui.ctx(),
                    rustidian::speech_text::chunks(&source[block.range.start..block.section_end]),
                );
            }
            break;
        }
    }
}

/// The painted rectangles of `range`, row by row, in screen coordinates.
fn selection_rects(
    ui: &egui::Ui,
    output: &egui::text_edit::TextEditOutput,
    range: CCursorRange,
    images: &[LiveImage],
    source: &str,
) -> Vec<egui::Rect> {
    let [start, end] = range.sorted_cursors();
    let mut character = 0;
    let mut selected = Vec::new();
    for row in &output.galley.rows {
        let length = row.char_count_excluding_newline().0;
        let row_end = character + length;
        if start.index.0 <= row_end && end.index.0 > character {
            let from = start.index.0.saturating_sub(character).min(length);
            let to = end.index.0.saturating_sub(character).min(length);
            let image_row = images.iter().any(|image| {
                let first = source[..image.range.start].chars().count();
                first >= character && first <= row_end
            });
            let height = if image_row {
                crate::theme::document_line_height(ui)
            } else {
                row.height()
            };
            let mut rects = row.selection_rects(from..to);
            if end.index.0 > row_end {
                rects.push(egui::Rect::from_min_size(
                    egui::pos2(row.size.x, 0.0),
                    egui::vec2(4.0, height),
                ));
            }
            for mut rect in rects {
                rect.max.y = height;
                selected.push(
                    rect.translate(output.galley_pos.to_vec2() + row.pos.to_vec2())
                        .intersect(output.text_clip_rect),
                );
            }
        }
        character = row_end + usize::from(row.ends_with_newline);
    }
    selected
}

/// The line holding the end of the change from `before` to `after`.
fn edited_line(before: &str, after: &str, previous: &Range<usize>) -> Range<usize> {
    let mut prefix = before
        .bytes()
        .zip(after.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !after.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let suffix = before[prefix..]
        .bytes()
        .rev()
        .zip(after[prefix..].bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let mut end = after.len() - suffix;
    while !after.is_char_boundary(end) {
        end += 1;
    }
    if before.len() == after.len() && prefix == after.len() {
        return previous.clone();
    }
    // An insertion that repeats what precedes it (Enter at the end of a line
    // adds a newline before the existing one) happened at the earlier place.
    if prefix + suffix == before.len() {
        while prefix > 0
            && end > prefix
            && after.as_bytes()[prefix - 1] == after.as_bytes()[end - 1]
            && after.is_char_boundary(prefix - 1)
            && after.is_char_boundary(end - 1)
        {
            prefix -= 1;
            end -= 1;
        }
    }
    let start = after[..end].rfind('\n').map_or(0, |i| i + 1);
    let end = after[end..].find('\n').map_or(after.len(), |i| end + i);
    start..end
}

/// Quote and fenced code-block padding belong to every visual row, including wrapped rows.
#[cfg_attr(not(test), allow(dead_code))]
fn quote_indents(text: &str, parsed: &Markdown, job: &LayoutJob) -> Vec<f32> {
    paragraph_indents(text, parsed, job, true)
}

fn paragraph_indents(text: &str, parsed: &Markdown, job: &LayoutJob, live: bool) -> Vec<f32> {
    if (!live || parsed.quotes.is_empty()) && parsed.code_blocks.is_empty() {
        return Vec::new();
    }
    let lines: Vec<_> = if live {
        parsed
            .quotes
            .iter()
            .map(|quote| {
                let start = text[..quote.range.start].rfind('\n').map_or(0, |i| i + 1);
                let end = text[quote.range.end..]
                    .find('\n')
                    .map_or(text.len(), |i| quote.range.end + i + 1);
                let callouts = parsed
                    .callouts
                    .iter()
                    .filter(|callout| callout.range.contains(&quote.range.start))
                    .count();
                (
                    start..end,
                    17.0 * quote.depth as f32 + 7.0 * callouts as f32,
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut current = 0;
    let mut code_index = 0;
    let mut first = true;
    let mut indents = Vec::new();
    for ((byte, _), display) in text.char_indices().zip(job.text.chars()) {
        while current < lines.len() && lines[current].0.end <= byte {
            current += 1;
        }
        while parsed
            .code_blocks
            .get(code_index)
            .is_some_and(|block| block.range.end <= byte)
        {
            code_index += 1;
        }
        if first {
            let quote_indent = lines
                .get(current)
                .filter(|(range, _)| range.contains(&byte))
                .map_or(0.0, |(_, indent)| *indent);
            let code_indent = if parsed
                .code_blocks
                .get(code_index)
                .is_some_and(|block| block.range.contains(&byte))
            {
                crate::code_ui::HORIZONTAL_INSET
            } else {
                0.0
            };
            indents.push(quote_indent + code_indent);
        }
        first = display == '\n';
    }
    indents
}

fn layout(
    ui: &egui::Ui,
    text: &str,
    parsed: &Markdown,
    width: f32,
    decorations: Decorations<'_>,
) -> LayoutJob {
    let Decorations {
        live,
        active_line,
        matched,
        images,
    } = decorations;
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let font_scale = crate::theme::document_size(ui, 1.0);
    let body_height = crate::theme::document_line_height(ui);
    let colors = crate::syntax::highlights(ui, text, parsed);
    let callout_heights: Vec<_> = if live {
        parsed
            .callouts
            .iter()
            .map(|callout| {
                let title = crate::preview::TableCell::new(&callout.title);
                let depth = parsed
                    .callouts
                    .iter()
                    .filter(|parent| {
                        parent.range.start < callout.range.start
                            && parent.range.contains(&callout.range.start)
                    })
                    .count();
                let header_width = width - 24.0 * depth as f32 - 36.0;
                let height = title
                    .layout(ui, true, crate::callout_ui::title_width(header_width))
                    .size()
                    .y
                    + 24.0;
                (callout.header.clone(), height)
            })
            .collect()
    } else {
        Vec::new()
    };
    let bold = crate::theme::fonts::text("bold");
    let semibold = crate::theme::fonts::text("semibold");
    let italic = crate::theme::fonts::text("italic");
    let mut character = 0;
    // Spans and code blocks are both in text order: walk the blocks once.
    let mut code_index = 0;
    let mut after_task_anchor = false;
    for span in &parsed.spans {
        // Split at line boundaries so a multiline emphasis doesn't reveal all its markers.
        let mut start = span.range.start;
        for section in text[span.range.clone()].split_inclusive('\n') {
            let end = start + section.len();
            let style = span.style;
            let active = active_line.is_some_and(|line| start <= line.end && end > line.start);
            while parsed
                .code_blocks
                .get(code_index)
                .is_some_and(|block| block.range.end <= start)
            {
                code_index += 1;
            }
            let code_block = parsed
                .code_blocks
                .get(code_index)
                .filter(|block| block.range.contains(&start));
            let code_active = code_block.is_some_and(|block| {
                active_line.is_some_and(|line| {
                    line.start < block.range.end && line.end >= block.range.start
                })
            });
            let image = images.iter().find(|image| {
                let content_end = if image.block.is_some() {
                    start + section.trim_end_matches(['\r', '\n']).len()
                } else {
                    end
                };
                start >= image.range.start && content_end <= image.range.end
            });
            // A rendered child owns its breaks and height. Splitting its hidden source
            // again would reserve the child's full height for every <br>.
            let html_break = live && style.html_break && image.is_none();
            let hidden = live
                && (style.html_break
                    || style.task_marker
                    || style.property
                    || style.hidden && (!active || style.color_marker) && !style.image
                    || style.quote_marker && !active
                    || style.fence && !code_active
                    || style.callout_header && !active
                    || image.is_some() && !active);
            let size = if hidden {
                0.01
            } else if style.heading > 0 {
                crate::theme::prose_size(ui, style.heading) / font_scale
            } else if style.block_code {
                crate::code_ui::FONT_SIZE
            } else if style.code {
                16.0
            } else {
                18.0
            };
            let size = size
                * font_scale
                * if live && style.html.script.is_some() {
                    0.75
                } else {
                    1.0
                };
            let want_bold = style.html.bold.unwrap_or(style.strong);
            let want_italic = style.html.italic.unwrap_or(style.italic);
            let family = if style.code || style.math {
                FontFamily::Monospace
            } else if style.heading == 1 || style.html.bold == Some(true) {
                bold.clone()
            } else if want_bold {
                semibold.clone()
            } else if want_italic {
                italic.clone()
            } else {
                crate::theme::fonts::text("regular")
            };
            let uses_italic_family =
                !style.code && !style.math && style.heading != 1 && !want_bold && want_italic;
            // The theme's `--code-*`/`--code-text` fallback for ordinary code,
            // keeping the muted fallback when the theme leaves it unset.
            let roles = crate::theme::custom_roles(ui.ctx(), ui.visuals().dark_mode);
            let code_role = roles.and_then(|roles| roles.interface.code_text);
            // Bare `==…==` and `<mark>` spans are default document highlights,
            // so `--text-highlight-bg` recolors them; explicit mark/span/native
            // colors keep their own paint.
            let theme_mark = (style.default_mark && style.native_highlight.is_none())
                .then(|| crate::theme::highlight(ui))
                .flatten()
                .map(|color| color.to_srgba_unmultiplied());
            let document_highlight = style
                .native_highlight
                .map(|color| color.rgba(ui.visuals().dark_mode))
                .or(theme_mark.or(style.highlight));
            let color = if hidden {
                Color32::TRANSPARENT
            } else if style.marker {
                crate::theme::marker(ui)
            } else if let Some([red, green, blue, alpha]) = style.html.color {
                Color32::from_rgba_unmultiplied(red, green, blue, alpha)
            } else if style.link {
                crate::theme::accent(ui)
            } else if style.heading > 0 {
                crate::theme::heading(ui, style.heading)
            } else if style.block_code {
                code_role.unwrap_or_else(|| ui.visuals().weak_text_color())
            } else if live && style.task_checked && !style.code {
                ui.visuals().weak_text_color()
            } else if style.code {
                crate::theme::inline_code_text(ui)
            } else if want_bold {
                // Bold wins over italic when both are set on the same text.
                crate::theme::bold_text(ui)
            } else if want_italic {
                crate::theme::italic_text(ui)
            } else if style.quote
                && !parsed
                    .callouts
                    .iter()
                    .any(|callout| callout.range.contains(&start))
            {
                crate::theme::blockquote_text(ui)
            } else {
                ui.visuals().text_color()
            };
            let color = if live && !hidden && !style.marker && style.html.color.is_none() {
                document_highlight.map_or(color, |highlight| {
                    crate::theme::highlight_text(ui, color, highlight)
                })
            } else {
                color
            };
            let count = if matched.is_some() {
                section.chars().count()
            } else {
                0
            };
            let highlighted = matched
                .is_some_and(|range| character < range.end && character + count > range.start);
            let break_display;
            let display = if html_break {
                break_display = section.replace('<', "\n");
                break_display.as_str()
            } else if live && style.bullet && !active && !style.task_marker {
                "•"
            } else {
                section
            };
            let quote_indent = if live && style.quote_marker {
                parsed
                    .quotes
                    .binary_search_by_key(&start, |quote| quote.range.start)
                    .map_or(0.0, |index| {
                        let callout_depth = parsed
                            .callouts
                            .iter()
                            .filter(|callout| {
                                callout.range.contains(&start) || callout.range.contains(&end)
                            })
                            .count();
                        17.0 * parsed.quotes[index].depth as f32 + 7.0 * callout_depth as f32
                    })
            } else {
                0.0
            };
            let list_indent = if live && style.task_depth > 0 {
                crate::theme::task_indent(usize::from(style.task_depth))
            } else if live && after_task_anchor {
                crate::theme::document_size(ui, 18.0) + 4.0
            } else if live && style.bullet && !style.task_marker {
                crate::theme::bullet_indent(usize::from(style.bullet_depth))
            } else {
                0.0
            };
            let code_indent =
                if code_block.is_some() && (start == 0 || text[..start].ends_with('\n')) {
                    crate::code_ui::HORIZONTAL_INSET
                } else {
                    0.0
                };
            after_task_anchor = style.task_depth > 0;
            let leading = code_indent
                + quote_indent
                + list_indent
                + image
                    .filter(|image| !active && start == image.range.start)
                    .map_or(0.0, |image| image.size.x);
            let format = egui::TextFormat {
                font_id: FontId::new(size, family),
                color,
                breakable: !hidden,
                line_height: Some(if html_break {
                    0.01
                } else if live && style.callout_header && !active {
                    callout_heights
                        .iter()
                        .find(|(range, _)| range.contains(&start))
                        .map_or(body_height, |(_, height)| *height)
                } else if live && style.property {
                    0.01
                } else if let Some(image) = image.filter(|_| !active) {
                    if image.math.is_some() && image.block.is_none() {
                        image.size.y.max(body_height)
                    } else {
                        image.size.y + 16.0
                    }
                } else if style.block_code {
                    crate::code_ui::LINE_HEIGHT * font_scale
                } else if section == "\n" {
                    body_height
                } else if style.heading > 0 {
                    size.max(24.0 * font_scale) * 1.2
                } else {
                    body_height
                }),
                valign: if live && style.html.script == Some(1) {
                    egui::Align::Min
                } else if live && style.html.script == Some(-1) {
                    egui::Align::Max
                } else if image.is_some() && active {
                    egui::Align::Min
                } else {
                    egui::Align::Center
                },
                italics: want_italic
                    && (!uses_italic_family
                        || !crate::theme::fonts::text_has_true_italic(ui.ctx())),
                extra_letter_spacing: if style.heading > 0 {
                    -0.025 * size
                } else {
                    0.0
                },
                // `--strikethrough-color` paints only the line, not the text.
                strikethrough: if style.html.strike.unwrap_or(style.strike) {
                    crate::theme::strikethrough(ui, color)
                } else {
                    Stroke::NONE
                },
                underline: if live
                    && style.html.underline.unwrap_or(style.link)
                    && !style.marker
                    && !hidden
                {
                    Stroke::new(1.0, color)
                } else {
                    Stroke::NONE
                },
                background: if let Some([red, green, blue, alpha]) =
                    document_highlight.filter(|_| live && !hidden)
                {
                    Color32::from_rgba_unmultiplied(red, green, blue, alpha)
                } else if highlighted {
                    Color32::from_rgba_unmultiplied(170, 135, 20, 95)
                } else if style.code && !style.block_code && !hidden {
                    crate::theme::inline_code_background(ui)
                } else {
                    Color32::TRANSPARENT
                },
                ..Default::default()
            };
            if code_block.is_some() && style.block_code && !style.fence && !hidden {
                crate::code_ui::append_colored(&mut job, display, start, leading, format, &colors);
            } else {
                job.append(display, leading, format);
            }
            character += count;
            start = end;
        }
    }
    job
}

#[cfg(test)]
mod tests {
    #[test]
    fn dictation_replaces_the_selected_unicode_characters() {
        let mut text = "A سلام Z".to_owned();
        super::replace_chars(&mut text, 2..6, "hello");
        assert_eq!(text, "A hello Z");
        super::replace_chars(&mut text, 7..7, "!");
        assert_eq!(text, "A hello! Z");
    }

    #[test]
    fn heading_menu_toggles_the_lines_of_the_selection() {
        // (text, selection, level) -> (text, selection), selections in characters.
        for (text, selection, level, expected, expected_selection) in [
            ("Title", 2..2, 1, "# Title", 4..4),
            ("# Title", 3..3, 1, "Title", 1..1),
            ("## Title", 5..5, 1, "# Title", 4..4),
            ("a\n\nb", 0..4, 2, "## a\n\n## b", 3..10),
            ("سلام", 4..4, 3, "### سلام", 8..8),
            ("# a\n# b", 0..7, 1, "a\nb", 0..3),
            ("# a\nb", 0..5, 1, "# a\n# b", 2..7),
            ("intro\nTitle\nend", 8..8, 2, "intro\n## Title\nend", 11..11),
            ("", 0..0, 1, "# ", 2..2),
        ] {
            let mut edited = text.to_owned();
            let selection = super::toggle_heading(&mut edited, selection, level);
            assert_eq!(
                (edited.as_str(), selection),
                (expected, expected_selection),
                "{text:?}"
            );
        }
    }

    #[test]
    fn edited_line_is_the_line_where_the_change_ends() {
        let before = "one\ntwo\nthree";
        let previous = 4..7;
        assert_eq!(
            super::edited_line(before, "one\ntwo!\nthree", &previous),
            4..8
        );
        assert_eq!(
            super::edited_line(before, "one\ntw\nthree", &previous),
            4..6
        );
        assert_eq!(
            super::edited_line(before, "one\ntwo\n\nthree", &previous),
            8..8
        );
        assert_eq!(
            super::edited_line(before, "one\ntwoo\nthree", &previous),
            4..8
        );
        assert_eq!(super::edited_line(before, "one\nthree", &previous), 4..9);
        assert_eq!(
            super::edited_line(before, "one\ntwo\nthree πx", &previous),
            8..17
        );
        assert_eq!(
            super::edited_line(before, "πne\ntwo\nthree", &previous),
            0..4
        );
        assert_eq!(super::edited_line(before, before, &previous), previous);
    }

    /// The paragraph-reusing layout must equal egui's own layout of the same
    /// job after any edit, and must reuse every unchanged paragraph.
    #[test]
    fn incremental_layout_matches_full_layout_across_random_edits() {
        use egui::text::{LayoutJob, TextFormat};
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let formats = [
            TextFormat {
                font_id: FontId::new(14.0, FontFamily::Proportional),
                ..Default::default()
            },
            TextFormat {
                font_id: FontId::new(12.0, FontFamily::Monospace),
                color: Color32::RED,
                ..Default::default()
            },
            TextFormat {
                font_id: FontId::new(18.0, FontFamily::Name("bold".into())),
                italics: true,
                underline: Stroke::new(1.0, Color32::GREEN),
                line_height: Some(30.0),
                ..Default::default()
            },
        ];
        let job_of = |pieces: &[(String, TextFormat)], width: f32| {
            let mut job = LayoutJob {
                first_row_min_height: 20.0,
                ..Default::default()
            };
            job.wrap.max_width = width;
            for (text, format) in pieces {
                job.append(text, 0.0, format.clone());
            }
            job
        };
        let alphabet: Vec<char> = "ab c\nd\nπ e".chars().collect();
        let mut rng = fastrand::Rng::with_seed(20261027);
        let mut pieces: Vec<(String, TextFormat)> = (0..12)
            .map(|i| {
                (
                    format!("piece {i} with some words\n"),
                    formats[i % formats.len()].clone(),
                )
            })
            .collect();
        let mut previous: Option<egui::text::ParagraphLayout> = None;
        for round in 0..60 {
            for _ in 0..rng.usize(1..4) {
                let index = rng.usize(..pieces.len());
                match rng.usize(..3) {
                    0 => {
                        let text = &mut pieces[index].0;
                        let offsets: Vec<_> = text.char_indices().map(|(i, _)| i).collect();
                        let at = offsets
                            .get(rng.usize(..offsets.len() + 1))
                            .copied()
                            .unwrap_or(text.len());
                        text.insert(at, alphabet[rng.usize(..alphabet.len())]);
                    }
                    1 => {
                        let text = &mut pieces[index].0;
                        let count = text.chars().count();
                        if let Some((at, c)) = text.char_indices().nth(rng.usize(..count.max(1))) {
                            text.replace_range(at..at + c.len_utf8(), "");
                        }
                    }
                    _ => pieces[index].1 = formats[rng.usize(..formats.len())].clone(),
                }
            }
            let width = if round % 2 == 0 { 120.0 } else { f32::INFINITY };
            let job = job_of(&pieces, width);
            let full = ctx.fonts_mut(|fonts| fonts.layout_job(job.clone()));
            let (incremental, layout) =
                ctx.fonts_mut(|fonts| fonts.layout_job_incremental(job, previous.as_ref()));
            assert_eq!(
                format!("{incremental:#?}"),
                format!("{full:#?}"),
                "round {round}"
            );
            previous = Some(layout);
        }
        // One edited single-line piece lays out one paragraph; the rest keep their galleys.
        let pieces: Vec<(String, TextFormat)> = (0..12)
            .map(|i| (format!("piece {i}\n"), formats[i % formats.len()].clone()))
            .collect();
        let (_, first) =
            ctx.fonts_mut(|fonts| fonts.layout_job_incremental(job_of(&pieces, 120.0), None));
        let mut edited = pieces.clone();
        edited[5].0.insert(7, 'x');
        let (_, second) = ctx
            .fonts_mut(|fonts| fonts.layout_job_incremental(job_of(&edited, 120.0), Some(&first)));
        for (index, (old, new)) in first.galleys().iter().zip(second.galleys()).enumerate() {
            assert_eq!(Arc::ptr_eq(old, new), index != 5, "paragraph {index}");
        }
        edited[8].1 = formats[0].clone();
        let (_, third) = ctx
            .fonts_mut(|fonts| fonts.layout_job_incremental(job_of(&edited, 120.0), Some(&second)));
        for (index, (old, new)) in second.galleys().iter().zip(third.galleys()).enumerate() {
            assert_eq!(Arc::ptr_eq(old, new), index != 8, "paragraph {index}");
        }
    }

    #[test]
    fn external_document_edit_replaces_a_real_widget_redo_branch() {
        use rustidian::vault::Document;
        let ctx = egui::Context::default();
        let root = std::path::Path::new("/disposable-agent-history");
        let id = egui::Id::unique("agent-history-widget");
        let mut document = Document::new("Note.md".into());
        document.text = "Original note".into();
        document_history(&ctx, root, &document.path).store(&ctx, id);
        let frame = |document: &mut Document, time, events: Vec<egui::Event>| {
            ctx.memory_mut(|memory| memory.request_focus(id));
            let events = std::iter::once(egui::Event::ModifiersChanged(
                egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
            ))
            .chain(events)
            .collect();
            ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.add(
                        TextEdit::multiline(&mut document.text)
                            .id(id)
                            .desired_width(400.0),
                    );
                },
            )
            .drop_without_applying_deltas();
        };
        let key = |key| egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
        };
        frame(&mut document, 0.0, vec![]);
        frame(
            &mut document,
            0.1,
            vec![egui::Event::Paste("Prior edit ".into())],
        );
        assert_ne!(document.text, "Original note");
        frame(&mut document, 0.2, vec![key(Key::Z)]);
        assert_eq!(document.text, "Original note");
        let before = document.clone();
        document.text = "Agent replacement".into();
        record_document_edit(&ctx, root, &before, &document);
        frame(&mut document, 0.3, vec![key(Key::Y)]);
        assert_eq!(
            document.text, "Agent replacement",
            "Applying an external edit must discard the old Redo branch"
        );
        frame(&mut document, 0.4, vec![key(Key::Z)]);
        assert_eq!(document.text, "Original note");
        frame(&mut document, 0.5, vec![key(Key::Y)]);
        assert_eq!(document.text, "Agent replacement");
        frame(&mut document, 0.6, vec![key(Key::Y)]);
        assert_eq!(
            document.text, "Agent replacement",
            "Extra Redo must never resurrect the earlier discarded edit"
        );
    }

    #[test]
    fn inactive_html_breaks_reserve_the_rendered_child_height_once() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        for breaks in ["<br>", "<br><br>"] {
            let source = format!("<table><tr><td>Before{breaks}After</td></tr></table>\n\nTail");
            let end = source.find('\n').unwrap();
            let parsed = Markdown::parse(&source);
            let image = LiveImage {
                range: 0..end,
                block: Some(0..end),
                uri: String::new(),
                size: egui::vec2(916.0, 100.0),
                html: Some(source[..end].into()),
                alt: String::new(),
                math: None,
                note: None,
            };
            ctx.run_ui(egui::RawInput::default(), |ui| {
                let job = layout(
                    ui,
                    &source,
                    &parsed,
                    920.0,
                    Decorations {
                        live: true,
                        active_line: None,
                        matched: None,
                        images: std::slice::from_ref(&image),
                    },
                );
                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                assert_eq!(galley.text(), source);
                let tail = galley.pos_from_cursor(CCursor::new(end + 2));
                assert!(
                    (116.0..160.0).contains(&tail.top()),
                    "HTML child height must be reserved once: {breaks}: {tail:?}"
                );
            })
            .drop_without_applying_deltas();
        }
    }

    #[test]
    fn inactive_display_math_hides_opening_delimiters_and_retains_source_positions() {
        let source = "Before\n\n$$\nx^2\n$$\n\nAfter";
        let parsed = Markdown::parse(source);
        let image = LiveImage {
            range: 8..10,
            block: Some(8..17),
            uri: "bytes://math-layout-test.svg".into(),
            size: egui::vec2(80.0, 40.0),
            html: None,
            alt: String::new(),
            math: Some(0),
            note: None,
        };
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let job = layout(
                ui,
                source,
                &parsed,
                920.0,
                Decorations {
                    live: true,
                    active_line: None,
                    matched: None,
                    images: std::slice::from_ref(&image),
                },
            );
            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
            assert_eq!(galley.text(), source);
            assert_eq!(galley.end().index.0, source.chars().count());
            let opening = galley.layout_from_cursor(CCursor::new(8));
            assert!(
                galley.rows[opening.row].visuals.mesh.is_empty(),
                "Inactive display math must not paint its opening dollars under the formula"
            );
            assert!(galley.rows[opening.row].height() >= 40.0);
            let after = galley.layout_from_cursor(CCursor::new(19));
            assert!(
                !galley.rows[after.row].visuals.mesh.is_empty(),
                "Hiding formula source must preserve the following prose"
            );
        })
        .drop_without_applying_deltas();
    }

    fn pressed(key: Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn pre_editor_actions_take_only_preceding_plain_text_and_defer_unsafe_sequences() {
        let mut events = vec![
            pressed(Key::A),
            egui::Event::Text("π یادداشت".into()),
            pressed(Key::Enter),
            egui::Event::Text("after".into()),
            pressed(Key::Enter),
        ];
        assert_eq!(
            text_before_action(&mut events).as_deref(),
            Some("π یادداشت")
        );
        assert_eq!(
            events,
            vec![
                pressed(Key::A),
                pressed(Key::Enter),
                egui::Event::Text("after".into()),
                pressed(Key::Enter)
            ]
        );
        for event in [
            pressed(Key::ArrowLeft),
            pressed(Key::Backspace),
            egui::Event::Paste("paste".into()),
        ] {
            let mut events = vec![egui::Event::Text("before".into()), event, pressed(Key::Tab)];
            let original = events.clone();
            assert!(text_before_action(&mut events).is_none());
            assert_eq!(events, original);
        }
        let mut ordinary = vec![egui::Event::Text("ordinary typing".into())];
        let original = ordinary.clone();
        assert_eq!(text_before_action(&mut ordinary), Some(String::new()));
        assert_eq!(ordinary, original);
    }

    #[test]
    fn modifier_transitions_alone_do_not_defer_link_following() {
        let mut action = pressed(Key::Enter);
        if let egui::Event::Key { modifiers, .. } = &mut action {
            *modifiers = egui::Modifiers::COMMAND;
        }
        let mut events = vec![
            pressed(Key::ControlLeft),
            egui::Event::ModifiersChanged(egui::Modifiers::COMMAND),
            action,
        ];
        let original = events.clone();
        assert_eq!(text_before_action(&mut events), Some(String::new()));
        assert_eq!(events, original);
    }

    #[test]
    fn shifted_completion_text_keeps_modifier_events_without_deferring_tab() {
        let shift = egui::Event::ModifiersChanged(egui::Modifiers::SHIFT);
        let release = egui::Event::ModifiersChanged(egui::Modifiers::NONE);
        let mut events = vec![
            shift.clone(),
            egui::Event::Text("[[Viewer".into()),
            release.clone(),
            pressed(Key::Tab),
        ];
        assert_eq!(text_before_action(&mut events).as_deref(), Some("[[Viewer"));
        assert_eq!(events, vec![shift, release, pressed(Key::Tab)]);
        for modifiers in [
            egui::Modifiers::CTRL,
            egui::Modifiers::ALT,
            egui::Modifiers::COMMAND,
        ] {
            let mut events = vec![
                egui::Event::ModifiersChanged(modifiers),
                egui::Event::Text("before".into()),
                pressed(Key::Tab),
            ];
            assert_eq!(text_before_action(&mut events).as_deref(), Some("before"));
            assert_eq!(
                events,
                vec![egui::Event::ModifiersChanged(modifiers), pressed(Key::Tab)]
            );
            let mut shortcut = pressed(Key::A);
            if let egui::Event::Key {
                modifiers: state, ..
            } = &mut shortcut
            {
                *state = modifiers;
            }
            let mut events = vec![
                shortcut,
                egui::Event::Text("before".into()),
                pressed(Key::Tab),
            ];
            let original = events.clone();
            assert_eq!(text_before_action(&mut events), None);
            assert_eq!(events, original);
        }
    }

    #[test]
    fn completion_consumes_only_the_first_action_in_event_order() {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(
            egui::RawInput {
                events: vec![pressed(Key::Enter), pressed(Key::Tab), pressed(Key::Enter)],
                ..Default::default()
            },
            |ui| {
                assert!(!consume_action(ui, egui::Modifiers::NONE, &[Key::Tab]));
                assert!(consume_action(
                    ui,
                    egui::Modifiers::NONE,
                    &[Key::Tab, Key::Enter]
                ));
                assert_eq!(
                    ui.input(|input| input
                        .events
                        .iter()
                        .filter_map(|event| {
                            if let egui::Event::Key {
                                key, pressed: true, ..
                            } = event
                            {
                                Some(*key)
                            } else {
                                None
                            }
                        })
                        .collect::<Vec<_>>()),
                    vec![Key::Tab, Key::Enter]
                );
                assert!(!consume_action(ui, egui::Modifiers::COMMAND, &[Key::Tab]));
                ui.input_mut(|input| {
                    let mut shifted = pressed(Key::Enter);
                    if let egui::Event::Key { modifiers, .. } = &mut shifted {
                        *modifiers = egui::Modifiers::SHIFT;
                    }
                    input.events = vec![shifted];
                });
                assert!(!consume_action(ui, egui::Modifiers::NONE, &[Key::Enter]));
            },
        );
        output.textures_delta.clear();
    }

    #[test]
    fn folded_rows_keep_logical_text_but_hit_testing_and_arrows_skip_the_hidden_body() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let source = "## Parent π\n\nHIDDEN\n\n## Sibling\nVISIBLE";
        let sections = rustidian::folding::Sections::new(source, &Markdown::parse(source));
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut galley = ui.fonts_mut(|fonts| {
                fonts.layout_no_wrap(source.into(), FontId::proportional(18.0), Color32::WHITE)
            });
            let plain = galley.clone();
            let start = sections.0[1].heading_chars.start;
            let end = sections.0[0].heading_chars.end - 1;
            collapse_rows(&mut galley, &[sections.0[0].body_chars.clone()]);
            assert_eq!(galley.text(), source);
            assert_eq!(galley.end().index.0, source.chars().count());
            assert!(galley.size().y < plain.size().y);
            let hidden: Vec<_> = galley
                .rows
                .iter()
                .filter(|row| row.height() == 0.0)
                .collect();
            assert!(!hidden.is_empty());
            assert!(hidden.iter().all(|row| row.visuals.mesh.is_empty()));
            for (folded, original) in galley.rows.iter().zip(&plain.rows) {
                assert_eq!(folded.glyphs, original.glyphs);
                if folded.height() > 0.0 {
                    assert_eq!(folded.visuals, original.visuals);
                }
            }
            assert!(plain.rows.iter().any(|row| !row.visuals.mesh.is_empty()));
            assert_eq!(
                galley
                    .cursor_right_one_character(&CCursor::new(end))
                    .index
                    .0,
                start
            );
            assert_eq!(
                galley
                    .cursor_left_one_character(&CCursor::new(start))
                    .index
                    .0,
                end
            );
            assert_eq!(
                galley.cursor_down_one_row(&CCursor::new(0), None).0.index.0,
                start
            );
            assert_eq!(
                galley
                    .cursor_up_one_row(&CCursor::new(start), None)
                    .0
                    .index
                    .0,
                0
            );
            let point = galley.pos_from_cursor(CCursor::new(start)).center();
            assert_eq!(galley.cursor_from_pos(point.to_vec2()).index.0, start);
            assert_eq!(
                plain.cursor_right_one_character(&CCursor::new(end)).index.0,
                end + 1
            );
        });
        output.textures_delta.clear();
    }

    #[test]
    fn live_table_space_retains_logical_text_and_only_removes_its_own_visuals() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let source = "Before π\n\n| A | B |\n| --- | --- |\n| α | β |\n\nAfter سلام\n";
        let parsed = Markdown::parse(source);
        let table = &parsed.tables[0];
        let start = source[..table.range.start].chars().count();
        let end = source[..table.range.end].chars().count();
        let placement = crate::table_ui::Placement {
            ordinal: 0,
            bytes: table.range.clone(),
            characters: start..end,
            widths: vec![80.0, 80.0],
            heights: vec![32.4, 32.4],
            title_height: 0.0,
            available: 920.0,
        };
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let mut galley = ui.fonts_mut(|fonts| {
                fonts.layout_no_wrap(source.into(), FontId::proportional(18.0), Color32::WHITE)
            });
            let original = galley.clone();
            reserve_table_rows(&mut galley, std::slice::from_ref(&placement));
            assert_eq!(galley.text(), source);
            assert_eq!(galley.end().index.0, source.chars().count());
            let mut character = 0;
            let mut reserved = 0.0;
            let mut table_rows = 0;
            for (row, plain) in galley.rows.iter().zip(&original.rows) {
                assert_eq!(row.glyphs, plain.glyphs);
                if placement.characters.contains(&character) {
                    assert!(row.visuals.mesh.is_empty());
                    assert!(!plain.visuals.mesh.is_empty());
                    reserved += row.height();
                    table_rows += 1;
                } else {
                    assert_eq!(row.visuals, plain.visuals);
                }
                character += row.char_count_including_newline().0;
            }
            assert_eq!(table_rows, 3);
            assert!((reserved - placement.height() - 2.0).abs() < 0.01);
            let after = galley.pos_from_cursor(CCursor::new(end));
            let before = galley.pos_from_cursor(CCursor::new(start));
            assert!((after.top() - before.top() - reserved).abs() < 0.01);
            assert!(original.rows.iter().all(|row| row.height() > 0.0));
        });
        output.textures_delta.clear();
    }

    use super::*;

    #[test]
    fn syntax_layout_preserves_original_bytes_and_indents_each_code_line_once() {
        let source = include_str!("../tests/fixtures/syntax.md");
        let parsed = Markdown::parse(source);
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::apply(&ctx, true);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            crate::theme::document_style(ui, crate::theme::DEFAULT_DOCUMENT_FONT_SIZE);
            for live in [false, true] {
                let job = layout(
                    ui,
                    source,
                    &parsed,
                    920.0,
                    Decorations {
                        live,
                        active_line: None,
                        matched: None,
                        images: &[],
                    },
                );
                assert_eq!(job.text, source);
                for (needle, expected) in [
                    ("fn main", Color32::from_rgb(250, 153, 205)),
                    ("**literal**", Color32::from_rgb(68, 207, 110)),
                    ("42", Color32::from_rgb(168, 130, 255)),
                    ("// A comment", crate::theme::DARK_FAINT),
                ] {
                    let byte = source.find(needle).unwrap();
                    let section = job
                        .sections
                        .iter()
                        .find(|section| section.byte_range.contains(&byte.into()))
                        .unwrap();
                    assert_eq!(section.format.color, expected, "{needle}");
                    assert_eq!(section.format.font_id.size, 15.75);
                }
                let first = source.find("fn main").unwrap();
                let end = first + source[first..].find('\n').unwrap();
                let leading: f32 = job
                    .sections
                    .iter()
                    .filter(|section| {
                        section.byte_range.start.0 >= first && section.byte_range.start.0 <= end
                    })
                    .map(|section| section.leading_space)
                    .sum();
                assert_eq!(leading, 16.0);
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn hidden_heading_markers_do_not_blank_the_first_wrapped_row() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let source = "# aaaaaa\n# aaaaaa\n# aaaaaa\n# aaaaaaaaaaaaaaaaaaaaaa\n\n";
        let parsed = Markdown::parse(source);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            crate::theme::document_style(ui, crate::theme::DEFAULT_DOCUMENT_FONT_SIZE);
            let job = layout(
                ui,
                source,
                &parsed,
                222.0,
                Decorations {
                    live: true,
                    active_line: None,
                    matched: None,
                    images: &[],
                },
            );
            let indents = paragraph_indents(source, &parsed, &job, true);
            let (mut galley, _) =
                ui.fonts_mut(|fonts| fonts.layout_job_incremental_indented(job, None, &indents));
            space_rows(&mut galley, source, &parsed, true, &[], None);
            let marker_only: Vec<_> = galley
                .rows
                .iter()
                .filter(|row| {
                    row.char_count_excluding_newline().0 > 0
                        && !row.glyphs.iter().any(|glyph| glyph.chr.is_alphabetic())
                })
                .map(|row| row.text())
                .collect();
            assert!(marker_only.is_empty(), "{marker_only:?}");
            let tops: Vec<_> = galley
                .rows
                .iter()
                .filter(|row| row.glyphs.iter().any(|glyph| glyph.chr.is_alphabetic()))
                .map(|row| row.pos.y)
                .collect();
            assert!(tops.len() >= 4, "{tops:?}");
            let ordinary_gap = tops[1] - tops[0];
            let wrapped_heading_gap = tops[3] - tops[2];
            assert!(
                (wrapped_heading_gap - ordinary_gap).abs() < 2.0,
                "the long heading gained a blank row: {tops:?}"
            );
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn nested_unordered_bullets_use_structural_depth_without_source_indentation() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let source = "- test\n\t- test\n\t- test";
        let parsed = Markdown::parse(source);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            crate::theme::document_style(ui, crate::theme::DEFAULT_DOCUMENT_FONT_SIZE);
            let job = layout(
                ui,
                source,
                &parsed,
                500.0,
                Decorations {
                    live: true,
                    active_line: None,
                    matched: None,
                    images: &[],
                },
            );
            assert_eq!(job.text.chars().count(), source.chars().count());
            let indents = paragraph_indents(source, &parsed, &job, true);
            let (galley, _) =
                ui.fonts_mut(|fonts| fonts.layout_job_incremental_indented(job, None, &indents));
            let bullets: Vec<f32> = galley
                .rows
                .iter()
                .filter_map(|row| {
                    row.glyphs
                        .iter()
                        .find(|glyph| glyph.chr == '•')
                        .map(|glyph| row.pos.x + glyph.pos.x)
                })
                .collect();
            assert_eq!(bullets.len(), 3, "rows: {:?}", galley.rows);
            assert!(bullets[0] < 20.0, "{bullets:?}");
            assert!(
                bullets[1] - bullets[0] > 30.0 && bullets[1] - bullets[0] < 50.0,
                "{bullets:?}"
            );
            assert!((bullets[2] - bullets[1]).abs() <= 1.0, "{bullets:?}");

            let nested_start = source.find("\t-").unwrap();
            let active = nested_start..source.len();
            let active_job = layout(
                ui,
                source,
                &parsed,
                500.0,
                Decorations {
                    live: true,
                    active_line: Some(&active),
                    matched: None,
                    images: &[],
                },
            );
            assert!(active_job.text.contains("\t- test"), "{}", active_job.text);
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn markdown_layout_keeps_wrapped_quote_rows_inside_their_inset() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let source = "> Alpha Bravo Charlie Delta Echo Foxtrot Golf Hotel India Juliet Kilo Lima Mike November\n\nOutside.\n";
        let parsed = Markdown::parse(source);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            for width in [180.0, 320.0, 900.0] {
                let job = layout(
                    ui,
                    source,
                    &parsed,
                    width,
                    Decorations {
                        live: true,
                        active_line: None,
                        matched: None,
                        images: &[],
                    },
                );
                let indents = quote_indents(source, &parsed, &job);
                let (galley, previous) = ui.fonts_mut(|fonts| {
                    fonts.layout_job_incremental_indented(job.clone(), None, &indents)
                });
                let (reused, _) = ui.fonts_mut(|fonts| {
                    fonts.layout_job_incremental_indented(job, Some(&previous), &indents)
                });
                let mut character = 0;
                let quote_end = source.find('\n').unwrap();
                let mut visible_rows = 0;
                for (row, reused_row) in galley.rows.iter().zip(&reused.rows) {
                    assert!(
                        Arc::ptr_eq(&row.row, &reused_row.row),
                        "Unchanged paragraphs must still reuse layout"
                    );
                    if character < quote_end
                        && row.glyphs.iter().any(|glyph| glyph.chr.is_alphabetic())
                    {
                        visible_rows += 1;
                        assert!(
                            row.rect().left() >= 16.5,
                            "width={width}: wrapped row crossed the quote rule: {:?}",
                            row.rect()
                        );
                        assert!(
                            row.rect().right() <= width + 1.0,
                            "The inset must also reserve space at the right edge"
                        );
                    }
                    character += row.char_count_including_newline().0;
                }
                if width < 900.0 {
                    assert!(visible_rows > 1);
                }
                let mut deeper = indents.clone();
                deeper[0] += 17.0;
                let job = layout(
                    ui,
                    source,
                    &parsed,
                    width,
                    Decorations {
                        live: true,
                        active_line: None,
                        matched: None,
                        images: &[],
                    },
                );
                let (changed, _) = ui.fonts_mut(|fonts| {
                    fonts.layout_job_incremental_indented(job, Some(&previous), &deeper)
                });
                assert!(
                    !Arc::ptr_eq(&galley.rows[0].row, &changed.rows[0].row),
                    "A changed inset must invalidate that paragraph"
                );
                assert!(
                    Arc::ptr_eq(
                        &galley.rows.last().unwrap().row,
                        &changed.rows.last().unwrap().row
                    ),
                    "Unchanged outside text must still reuse layout"
                );
            }
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn markdown_layout_keeps_wrapped_code_rows_inside_their_inset() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let source = "```rust\nlet long_line_value = alpha_bravo_charlie_delta_echo_foxtrot_golf_hotel_india_juliet;\n```\n\nOutside.\n";
        let parsed = Markdown::parse(source);
        let code_start = source.find("let long_line_value").unwrap();
        let code_end = code_start + source[code_start..].find('\n').unwrap();
        let code_chars = source[..code_start].chars().count()..source[..code_end].chars().count();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            crate::theme::document_style(ui, crate::theme::DEFAULT_DOCUMENT_FONT_SIZE);
            for live in [false, true] {
                for width in [180.0, 320.0, 900.0] {
                    let job = layout(
                        ui,
                        source,
                        &parsed,
                        width,
                        Decorations {
                            live,
                            active_line: None,
                            matched: None,
                            images: &[],
                        },
                    );
                    let indents = paragraph_indents(source, &parsed, &job, live);
                    let (galley, previous) = ui.fonts_mut(|fonts| {
                        fonts.layout_job_incremental_indented(job.clone(), None, &indents)
                    });
                    let (reused, _) = ui.fonts_mut(|fonts| {
                        fonts.layout_job_incremental_indented(job, Some(&previous), &indents)
                    });
                    let mut character = 0;
                    let mut visible_rows = 0;
                    for (row, reused_row) in galley.rows.iter().zip(&reused.rows) {
                        assert!(
                            Arc::ptr_eq(&row.row, &reused_row.row),
                            "Unchanged paragraphs must still reuse layout"
                        );
                        let row_end = character + row.char_count_including_newline().0;
                        if character < code_chars.end
                            && row_end > code_chars.start
                            && row.glyphs.iter().any(|glyph| glyph.chr.is_alphabetic())
                        {
                            visible_rows += 1;
                            assert!(
                                row.rect().left() >= crate::code_ui::HORIZONTAL_INSET - 0.5,
                                "live={live} width={width}: wrapped code row crossed left inset: {:?}",
                                row.rect()
                            );
                            assert!(
                                row.rect().right() <= width + 1.0,
                                "live={live} width={width}: wrapped code row crossed right edge: {:?}",
                                row.rect()
                            );
                        }
                        character = row_end;
                    }
                    if width < 900.0 {
                        assert!(visible_rows >= 2, "live={live} width={width}: expected wrap");
                    }
                }
            }
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn markdown_layout_html_breaks_preserve_character_indices_and_source_mode() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            for tag in ["<br>", "<br/>", "<br />", "</br>", "<BR>"] {
                let source = format!("Before{tag}After");
                let parsed = Markdown::parse(&source);
                for live in [false, true] {
                    let job = layout(
                        ui,
                        &source,
                        &parsed,
                        500.0,
                        Decorations {
                            live,
                            active_line: None,
                            matched: None,
                            images: &[],
                        },
                    );
                    assert_eq!(job.text.chars().count(), source.chars().count());
                    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                    let before = galley.pos_from_cursor(CCursor::new(1));
                    let after = galley.pos_from_cursor(CCursor::new(6 + tag.len()));
                    if live {
                        assert!(
                            after.top() >= before.bottom() - 0.1,
                            "{tag} must create a line break"
                        );
                    } else {
                        assert_eq!(before.top(), after.top());
                        assert_eq!(galley.job.text, source);
                    }
                }
            }
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn an_inline_image_keeps_its_reserved_width_when_the_row_wraps_before_it() {
        // Live preview reserves an inline formula's width as the leading space
        // of its hidden source. A soft wrap just before it must keep that space.
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let format = egui::TextFormat::simple(FontId::proportional(18.0), Color32::WHITE);
            let mut wrapped = 0;
            for width in (120..400).map(|width| width as f32) {
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = width;
                job.append("and the weights sum to ", 0.0, format.clone());
                job.append("$1$", 24.0, format.clone());
                job.append(":", 0.0, format.clone());
                let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
                let mut start = 0;
                for row in &galley.rows {
                    let count = row.char_count_excluding_newline().0;
                    if start == 23 && count > 0 {
                        wrapped += 1;
                        assert!(
                            (row.pos.x + row.glyphs[0].pos.x - 24.0).abs() < 0.5,
                            "width={width}: the formula's space must open its row, row={:?}",
                            row.rect()
                        );
                    }
                    start += count;
                }
            }
            assert!(wrapped > 0, "Some width must wrap just before the formula");
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn indexed_decorations_match_egui_at_unicode_and_wrapped_row_boundaries() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        for source in [
            "",
            "é 👋 你好\n\nlast\n",
            "A long wrapped paragraph with many words and é 👋 characters.\nAnother long wrapped paragraph with many words.",
        ] {
            let mut text = source.to_owned();
            let mut frame = ctx.run_ui(egui::RawInput::default(), |ui| {
                let output = TextEdit::multiline(&mut text)
                    .desired_width(80.0)
                    .font(FontId::proportional(18.0))
                    .show(ui);
                let positioned = PositionedText::new(&output);
                for character in 0..=source.chars().count() {
                    assert_eq!(
                        positioned.at(character),
                        output.galley.pos_from_cursor(CCursor::new(character)),
                        "character {character} in {source:?}",
                    );
                }
                assert_eq!(
                    positioned.at(source.chars().count() + 10),
                    output.galley.pos_from_cursor(output.galley.end())
                );
                if source.len() > 70 {
                    assert!(output.galley.rows.len() > 3, "Exercise soft wrapping");
                }
            });
            frame.textures_delta.clear();
            assert_eq!(text, source);
        }
    }

    #[test]
    fn a_find_selection_stops_waiting_for_an_editor_without_focus() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut document = rustidian::vault::Document::new("Note.md".into());
        document.text = "alpha beta".into();
        let mut tab = Tab::new(document);
        // The bar closed on "beta" while focus went elsewhere.
        let mut find = Find {
            restore: Some(6..10),
            ..Default::default()
        };
        let mut editor = Editor::default();
        let mut files = FileMatcher::new(Vec::new());
        let id = egui::Id::unique("note-editor");
        let mut waiting = Vec::new();
        for frame in 0..8 {
            ctx.run_ui(
                egui::RawInput {
                    time: Some(f64::from(frame) * 0.1),
                    ..Default::default()
                },
                |ui| {
                    editor.show(ui, &mut tab, id, &mut find, &mut files, None, &[]);
                },
            )
            .drop_without_applying_deltas();
            waiting.push(find.restore.is_some());
        }
        assert!(
            waiting[0],
            "The selection waits a moment for the editor's focus"
        );
        assert!(!waiting[7], "The wait for the editor's focus must end");
    }

    #[test]
    fn speech_blocks_include_headings_sections_paragraphs_and_tight_lists() {
        let source =
            "# Focus\n\nFirst paragraph.\n\n1. Tight one\n2. Tight two\n\n## Next\n\nTail.\n";
        let blocks = super::collect_speech_blocks(source);
        assert_eq!(blocks.len(), 6);
        assert_eq!(blocks[0].heading, 1);
        assert_eq!(blocks[0].index, 0);
        assert_eq!(
            &source[blocks[0].range.start..blocks[0].section_end],
            source
        );
        assert_eq!(blocks[1].heading, 0);
        assert_eq!(blocks[1].index, 1);
        assert_eq!(&source[blocks[1].range.clone()], "First paragraph.");
        assert_eq!(&source[blocks[2].range.clone()], "1. Tight one");
        assert_eq!(&source[blocks[3].range.clone()], "2. Tight two");
        assert_eq!(blocks[4].heading, 2);
        assert_eq!(
            &source[blocks[4].range.start..blocks[4].section_end],
            "## Next\n\nTail.\n"
        );
        assert_eq!(&source[blocks[5].range.clone()], "Tail.");
    }

    #[test]
    fn find_bar_requests_match_scroll_without_stealing_input_focus() {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut document = rustidian::vault::Document::new("Note.md".into());
        document.text = "first needle\nsecond needle\n".into();
        let mut tab = Tab::new(document);
        let mut find = Find {
            open: true,
            focus: true,
            query: "needle".into(),
            ..Default::default()
        };
        let mut editor = Editor::default();
        let mut files = FileMatcher::new(Vec::new());
        let id = egui::Id::unique("note-editor");

        ctx.run_ui(egui::RawInput::default(), |ui| {
            find_bar(ui, &mut find, &mut tab, id);
            assert_eq!(find.scroll_to_match, Some(6));
            editor.show(ui, &mut tab, id, &mut find, &mut files, None, &[]);
            assert_eq!(find.scroll_to_match, None);
        })
        .drop_without_applying_deltas();
        assert!(!ctx.memory(|memory| memory.has_focus(id)));
    }
}
