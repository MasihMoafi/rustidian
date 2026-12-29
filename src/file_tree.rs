use crate::explorer_selection as selection;
use crate::theme;
use eframe::egui::{self, Color32, FontId, RichText, Stroke};
use rustidian::{explorer_order::Order, vault::Vault};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};

pub enum FileAction {
    NewNote(PathBuf),
    NewFolder(PathBuf),
    Open(PathBuf),
    OpenInNewTab(PathBuf),
    EditSource(PathBuf),
    Clipboard {
        paths: Vec<PathBuf>,
        cut: bool,
    },
    Paste(PathBuf),
    MoveMany(Vec<PathBuf>),
    TrashMany(Vec<PathBuf>),
    MoveManyInto {
        sources: Vec<PathBuf>,
        folder: PathBuf,
    },
    CopyPath(PathBuf),
    Reveal(PathBuf),
    Rename(PathBuf),
    Trash(PathBuf),
    Bookmark(PathBuf),
    /// A dragged note, attachment or folder let go over a folder ("" is the vault root).
    MoveInto {
        source: PathBuf,
        folder: PathBuf,
    },
    /// Rows dragged between their siblings: `group` is the folder's new folder or file order.
    Reorder {
        folder: PathBuf,
        group: Vec<String>,
    },
}

/// How the explorer orders a folder's rows: by name, or the user's own order.
#[derive(Clone, Copy)]
pub struct Sort<'a> {
    pub reverse: bool,
    pub order: Option<&'a Order>,
}

/// Where a drag would land this frame: a folder to move into, or a place between siblings.
#[derive(Default)]
pub struct DropTarget {
    pub folder: Option<PathBuf>,
    slot: Option<Slot>,
}

/// A place between sibling rows: the line to draw and the folder's order after the drop.
struct Slot {
    folder: PathBuf,
    group: Vec<String>,
    line: [egui::Pos2; 2],
}

pub(crate) fn reveal_menu(ui: &mut egui::Ui, path: &Path, action: &mut Option<FileAction>) {
    let reveal = theme::menu_item(ui, theme::Icon::Files, "Reveal in system file manager");
    crate::ui_probe::record(ui.ctx(), format!("reveal:{}", path.display()), reveal.rect);
    if reveal.clicked() {
        *action = Some(FileAction::Reveal(path.to_owned()));
        ui.close();
    }
}

pub(crate) fn creation_menu(ui: &mut egui::Ui, folder: &Path, action: &mut Option<FileAction>) {
    let note = ui.button("New note");
    crate::ui_probe::record(
        ui.ctx(),
        format!("folder-new-note:{}", folder.display()),
        note.rect,
    );
    if note.clicked() {
        *action = Some(FileAction::NewNote(folder.to_path_buf()));
        ui.close();
    }
    let child = ui.button("New folder");
    crate::ui_probe::record(
        ui.ctx(),
        format!("folder-new-folder:{}", folder.display()),
        child.rect,
    );
    if child.clicked() {
        *action = Some(FileAction::NewFolder(folder.to_path_buf()));
        ui.close();
    }
}

// One focus owner survives virtualization and note replacement in every sidebar list.
pub fn note_list_id() -> egui::Id {
    egui::Id::unique("sidebar-note-navigation")
}

/// A request to scroll the note lists to a note: the active note changed, or the
/// user moved through a list with the keyboard. It lapses after a second and the
/// user's own scrolling cancels it, so it never pulls the tree back later.
#[derive(Clone)]
struct Reveal {
    path: PathBuf,
    until: f64,
}

fn reveal_id() -> egui::Id {
    note_list_id().with("reveal")
}

pub fn reveal(ctx: &egui::Context, path: &Path) {
    let until = ctx.input(|input| input.time) + 1.0;
    ctx.data_mut(|data| {
        data.insert_temp(
            reveal_id(),
            Reveal {
                path: path.to_owned(),
                until,
            },
        )
    });
}

pub fn cancel_reveal(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<Reveal>(reveal_id()));
}

pub fn pending_reveal(ctx: &egui::Context) -> Option<PathBuf> {
    let reveal = ctx.data(|data| data.get_temp::<Reveal>(reveal_id()))?;
    if ctx.input(|input| input.time) > reveal.until {
        cancel_reveal(ctx);
        return None;
    }
    Some(reveal.path)
}

pub fn reveal_note_row(ui: &egui::Ui, path: &Path, rect: egui::Rect) {
    if pending_reveal(ui.ctx()).as_deref() != Some(path) {
        return;
    }
    if rect.top() >= ui.clip_rect().top() && rect.bottom() <= ui.clip_rect().bottom() {
        cancel_reveal(ui.ctx());
    } else {
        ui.scroll_to_rect(rect, Some(egui::Align::Center));
        ui.ctx().request_repaint();
    }
}

pub fn note_list_key(ui: &egui::Ui) -> Option<egui::Key> {
    let id = note_list_id();
    if !ui.memory(|memory| memory.has_focus(id)) || egui::Popup::is_any_open(ui.ctx()) {
        return None;
    }
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            id,
            egui::EventFilter {
                vertical_arrows: true,
                ..Default::default()
            },
        )
    });
    crate::ui_probe::record(ui.ctx(), "sidebar-list-focused", ui.max_rect());
    [
        egui::Key::ArrowUp,
        egui::Key::ArrowDown,
        egui::Key::Home,
        egui::Key::End,
        egui::Key::Enter,
    ]
    .into_iter()
    .find(|key| ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, *key)))
}

/// The explorer row being dragged, carried by egui's drag-and-drop payload.
struct Dragged {
    paths: Vec<PathBuf>,
    path: PathBuf,
    title: String,
}

/// The folder a drag rests on and since when; a collapsed one opens after a pause.
#[derive(Clone)]
struct DropHover {
    folder: PathBuf,
    since: f64,
}

/// How long a drag rests on a collapsed folder before it opens (Obsidian: 750 ms).
const EXPAND_AFTER: f64 = 0.75;

fn drop_hover_id() -> egui::Id {
    note_list_id().with("drop-hover")
}

/// A row starts dragging once the pressed pointer moves a few pixels.
fn start_drag(response: &egui::Response, path: &Path, title: &str) {
    if response
        .interact(egui::Sense::drag())
        .drag_started_by(egui::PointerButton::Primary)
    {
        let paths = selection::prepare_drag(&response.ctx, path);
        let title = if paths.len() > 1 {
            format!("{} items", paths.len())
        } else {
            title.to_owned()
        };
        egui::DragAndDrop::set_payload(
            &response.ctx,
            Dragged {
                paths,
                path: path.to_owned(),
                title,
            },
        );
    }
}

/// The drop target's highlight: the row frame in the selection colour, behind its rows.
fn paint_drop_target(ui: &egui::Ui, slot: egui::layers::ShapeIdx, rect: egui::Rect, folder: &Path) {
    let mut frame = rect.shrink2(egui::vec2(0.0, 1.0));
    frame.max.x -= 6.0;
    ui.painter().set(
        slot,
        egui::Shape::rect_filled(frame, 7, theme::interactive(ui).gamma_multiply(0.16)),
    );
    let name = if folder.as_os_str().is_empty() {
        "/".to_owned()
    } else {
        folder.display().to_string()
    };
    crate::ui_probe::record(ui.ctx(), format!("drop-target:{name}"), frame);
}

/// The dragged row follows the pointer in its selected look, framed like a popup.
fn paint_ghost(ui: &egui::Ui, dragged: &Dragged, pointer: egui::Pos2) {
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        drop_hover_id().with("ghost"),
    ));
    let width = painter
        .layout_no_wrap(
            dragged.title.clone(),
            FontId::new(13.0, egui::FontFamily::Name("semibold".into())),
            ui.visuals().text_color(),
        )
        .size()
        .x;
    let rect = egui::Rect::from_min_size(
        pointer + egui::vec2(12.0, 12.0),
        egui::vec2((width + 20.0).min(300.0), 29.0),
    );
    let visuals = ui.visuals();
    painter.add(visuals.popup_shadow.as_shape(rect, 7));
    painter.rect_filled(rect, 7, visuals.window_fill());
    paint_row(ui, &painter, rect, &dragged.title, true, false, None);
    painter.rect_stroke(rect, 7, visuals.window_stroke(), egui::StrokeKind::Inside);
    crate::ui_probe::record(ui.ctx(), format!("drag:{}", dragged.path.display()), rect);
}

/// While a row is dragged, a pointer near the tree's top or bottom edge scrolls it.
pub fn drag_scroll(ui: &egui::Ui) {
    if !egui::DragAndDrop::has_payload_of_type::<Dragged>(ui.ctx()) {
        return;
    }
    let clip = ui.clip_rect();
    let Some(pointer) = ui
        .input(|input| input.pointer.latest_pos())
        .filter(|pointer| (clip.left()..=clip.right()).contains(&pointer.x))
    else {
        return;
    };
    let direction = if (clip.top()..clip.top() + 20.0).contains(&pointer.y) {
        1.0
    } else if (clip.bottom() - 20.0..=clip.bottom()).contains(&pointer.y) {
        -1.0
    } else {
        return;
    };
    ui.scroll_with_delta(egui::vec2(0.0, direction * 8.0));
    ui.ctx().request_repaint();
}

/// Ends each frame of an explorer drag. The deepest folder under the pointer takes the
/// drop, else the vault root anywhere over `list`; a folder never takes itself or its
/// own subfolders. The root's highlight goes into `root_slot`, the dragged row follows
/// the pointer, and a release returns the move. Escape (egui's drag and drop) or a
/// release anywhere else cancels, as does a release over the item's own folder.
pub fn finish_drag(
    ui: &egui::Ui,
    drop: DropTarget,
    list: egui::Rect,
    root_slot: egui::layers::ShapeIdx,
) -> Option<FileAction> {
    let ctx = ui.ctx();
    let Some(dragged) = egui::DragAndDrop::payload::<Dragged>(ctx) else {
        ctx.data_mut(|data| data.remove::<DropHover>(drop_hover_id()));
        return None;
    };
    if let Some(slot) = drop.slot {
        // A place between siblings: an insertion line, and a release saves the order.
        ctx.data_mut(|data| data.remove::<DropHover>(drop_hover_id()));
        let [start, end] = slot.line;
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            drop_hover_id().with("insertion"),
        ));
        painter.line_segment([start, end], Stroke::new(2.0, theme::interactive(ui)));
        painter.circle_stroke(start, 3.0, Stroke::new(1.5, theme::interactive(ui)));
        crate::ui_probe::record(
            ctx,
            format!("drop-slot:{}", slot.folder.display()),
            egui::Rect::from_two_pos(start, end).expand2(egui::vec2(0.0, 2.0)),
        );
        if let Some(pointer) = ctx.input(|input| input.pointer.latest_pos()) {
            paint_ghost(ui, &dragged, pointer);
        }
        if !ctx.input(|input| input.pointer.any_released()) {
            return None;
        }
        egui::DragAndDrop::clear_payload(ctx);
        return Some(FileAction::Reorder {
            folder: slot.folder,
            group: slot.group,
        });
    }
    let target = drop
        .folder
        .or_else(|| ui.rect_contains_pointer(list).then(PathBuf::new))
        .filter(|folder| !dragged.paths.iter().any(|path| folder.starts_with(path)));
    let now = ctx.input(|input| input.time);
    match &target {
        Some(folder) => {
            let since = ctx.data_mut(|data| {
                let hover = data.get_temp_mut_or_insert_with(drop_hover_id(), || DropHover {
                    folder: folder.clone(),
                    since: now,
                });
                if hover.folder != *folder {
                    *hover = DropHover {
                        folder: folder.clone(),
                        since: now,
                    };
                }
                hover.since
            });
            if folder.as_os_str().is_empty() {
                paint_drop_target(ui, root_slot, list, folder);
            } else if now - since < EXPAND_AFTER {
                ctx.request_repaint_after_secs((EXPAND_AFTER - (now - since)) as f32);
            }
        }
        None => ctx.data_mut(|data| data.remove::<DropHover>(drop_hover_id())),
    }
    if let Some(pointer) = ctx.input(|input| input.pointer.latest_pos()) {
        paint_ghost(ui, &dragged, pointer);
    }
    if !ctx.input(|input| input.pointer.any_released()) {
        return None;
    }
    egui::DragAndDrop::clear_payload(ctx);
    ctx.data_mut(|data| data.remove::<DropHover>(drop_hover_id()));
    let folder = target?;
    if dragged
        .paths
        .iter()
        .all(|path| path.parent() == Some(folder.as_path()))
    {
        return None;
    }
    if dragged.paths.len() > 1 {
        Some(FileAction::MoveManyInto {
            sources: dragged.paths.clone(),
            folder,
        })
    } else {
        Some(FileAction::MoveInto {
            source: dragged.path.clone(),
            folder,
        })
    }
}

#[derive(Default)]
pub struct Tree {
    folders: BTreeMap<String, Tree>,
    files: Vec<PathBuf>,
    duplicate_titles: Arc<BTreeSet<String>>,
    index: Option<PathBuf>,
}

pub fn file_row(ui: &mut egui::Ui, path: &Path, title: &str, selected: bool) -> egui::Response {
    file_row_detail(ui, path, title, selected, None)
}

fn file_row_detail(
    ui: &mut egui::Ui,
    path: &Path,
    title: &str,
    selected: bool,
    detail: Option<&str>,
) -> egui::Response {
    let (_, outer) = ui.allocate_space(egui::vec2(ui.available_width(), 31.0));
    let mut rect = outer.shrink2(egui::vec2(0.0, 1.0));
    rect.max.x -= 6.0;
    let response = ui.interact(rect, ui.make_persistent_id(path), egui::Sense::click());
    crate::ui_probe::scope(
        ui.ctx(),
        &format!("explorer-label:{}:", path.display()),
        || {
            paint_row(
                ui,
                ui.painter(),
                rect,
                title,
                selected,
                response.hovered(),
                detail,
            );
        },
    );
    if detail.is_some() {
        crate::ui_probe::record(ui.ctx(), format!("explorer-dup:{}", path.display()), rect);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), title));
    response
}

/// A title shortened in the middle, so the ending that tells same-prefix
/// notes apart stays visible; Finder-style truncation for file names.
fn middle_ellipsized(
    ui: &egui::Ui,
    text: &str,
    font: &FontId,
    color: Color32,
    max_width: f32,
) -> String {
    let measure = |s: &str| {
        ui.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(s.to_owned(), font.clone(), color)
                .size()
                .x
        })
    };
    if measure(text) <= max_width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    if chars.len() < 3 {
        return text.to_owned();
    }
    let mut best = "…".to_owned();
    let mut lo = 0usize;
    let mut hi = chars.len() - 1;
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let head = mid / 2 + mid % 2;
        let tail = mid - head;
        let mut candidate: String = chars[..head].iter().collect();
        candidate.push('…');
        candidate.extend(chars[chars.len() - tail..].iter());
        if measure(&candidate) <= max_width {
            best = candidate;
            if mid == chars.len() - 1 {
                break;
            }
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    best
}

/// An explorer row's frame and title; the dragged row's ghost reuses it.
fn paint_row(
    ui: &egui::Ui,
    painter: &egui::Painter,
    rect: egui::Rect,
    title: &str,
    selected: bool,
    hovered: bool,
    detail: Option<&str>,
) {
    if selected || hovered {
        let fill = if hovered {
            theme::hover_fill(ui)
        } else if selected {
            theme::interactive(ui).gamma_multiply(0.16)
        } else {
            theme::hover_fill(ui)
        };
        painter.rect_filled(rect, 7, fill);
    }
    let color = if selected || hovered {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let font = if selected {
        FontId::new(13.0, egui::FontFamily::Name("semibold".into()))
    } else {
        FontId::proportional(13.0)
    };
    let detail_galley = detail.map(|detail| {
        egui::WidgetText::from(RichText::new(detail).size(11.0).weak()).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            (rect.width() * 0.42).max(32.0),
            FontId::proportional(11.0),
        )
    });
    let detail_width = detail_galley
        .as_ref()
        .map_or(0.0, |galley| galley.size().x + 14.0);
    let title_width = (rect.width() - 18.0 - detail_width).max(1.0);
    let title = middle_ellipsized(ui, title, &font, color, title_width);
    let galley = egui::WidgetText::from(RichText::new(title).size(13.0).color(color)).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        title_width,
        font,
    );
    let position = egui::pos2(rect.left() + 9.0, rect.center().y - galley.size().y * 0.5);
    crate::ui_probe::record(
        ui.ctx(),
        "title",
        egui::Rect::from_min_size(position, galley.size()),
    );
    painter.galley(position, galley, color);
    if let Some(galley) = detail_galley {
        let position = egui::pos2(
            rect.right() - 8.0 - galley.size().x,
            rect.center().y - galley.size().y * 0.5,
        );
        crate::ui_probe::record(
            ui.ctx(),
            "detail",
            egui::Rect::from_min_size(position, galley.size()),
        );
        painter.galley(position, galley, ui.visuals().weak_text_color());
    }
    if selected {
        painter.line_segment(
            [
                rect.left_top() + egui::vec2(1.5, 3.0),
                rect.left_bottom() + egui::vec2(1.5, -3.0),
            ],
            Stroke::new(3.0, theme::interactive(ui)),
        );
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct FolderToggle {
    revision: u64,
    open: bool,
}

impl FolderToggle {
    pub fn set_open(&mut self, open: bool) {
        self.revision = self.revision.wrapping_add(1);
        self.open = open;
    }
}

impl Tree {
    pub fn from_vault(vault: &Vault) -> Self {
        let notes: Vec<PathBuf> = vault
            .notes
            .iter()
            .map(|note| note.path.clone())
            .chain(vault.busy_notes().iter().cloned())
            .collect();
        Self::from_paths(&notes, &vault.attachments, &vault.folders)
    }

    /// Build the tree from note, attachment and folder paths alone, so it is
    /// available before the content index reads any note.
    pub fn from_paths(notes: &[PathBuf], attachments: &[PathBuf], folders: &[PathBuf]) -> Self {
        let mut tree = Self::default();
        for folder in folders {
            let mut branch = &mut tree;
            for part in folder.components() {
                branch = branch
                    .folders
                    .entry(part.as_os_str().to_string_lossy().into_owned())
                    .or_default();
            }
        }
        let mut title_counts = BTreeMap::<String, usize>::new();
        for path in notes.iter().chain(attachments.iter()) {
            *title_counts
                .entry(rustidian::vault::file_title(path))
                .or_default() += 1;
            let mut branch = &mut tree;
            if let Some(parent) = path.parent() {
                for part in parent.components() {
                    branch = branch
                        .folders
                        .entry(part.as_os_str().to_string_lossy().into_owned())
                        .or_default();
                }
            }
            branch.files.push(path.clone());
        }
        let duplicates = Arc::new(
            title_counts
                .into_iter()
                .filter(|(_, count)| *count > 1)
                .map(|(title, _)| title)
                .collect::<BTreeSet<_>>(),
        );
        tree.prepare_rows(&duplicates);
        tree
    }

    fn prepare_rows(&mut self, duplicates: &Arc<BTreeSet<String>>) {
        self.duplicate_titles = duplicates.clone();
        for (name, folder) in &mut self.folders {
            folder.index =
                rustidian::explorer_order::index_note(Path::new(name), &folder.files).cloned();
            folder.prepare_rows(duplicates);
        }
    }

    fn duplicate_detail(&self, path: &Path) -> Option<String> {
        let title = rustidian::vault::file_title(path);
        if !self.duplicate_titles.contains(&title) {
            return None;
        }
        Some(
            path.parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(|parent| parent.display().to_string())
                .unwrap_or_else(|| "Vault root".into()),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &self,
        ui: &mut egui::Ui,
        prefix: &str,
        active: Option<&Path>,
        sort: Sort<'_>,
        folder_toggle: FolderToggle,
        reveal_folder: Option<&Path>,
        visible_files: &mut Option<Vec<PathBuf>>,
        drop: &mut DropTarget,
    ) -> (Option<FileAction>, bool, bool) {
        let root = prefix.is_empty();
        if root {
            selection::begin(ui.ctx(), active);
        }
        let here = PathBuf::from(prefix.trim_start_matches('/'));
        let mut open = None;
        let mut revealed = false;
        let mut any_open = false;
        // During a drag the deepest folder under the pointer is the drop target, and the
        // one the drag rested on last frame keeps its name lit and opens after a pause.
        let dragging = egui::DragAndDrop::payload::<Dragged>(ui.ctx());
        let resting = dragging.as_ref().and_then(|_| {
            ui.ctx()
                .data(|data| data.get_temp::<DropHover>(drop_hover_id()))
        });
        let now = ui.input(|input| input.time);
        // The rows in display order: the user's own order, else by name (Z to A reversed).
        let mut folders: Vec<(&String, &Tree)> = self.folders.iter().collect();
        let index = self.index.as_ref();
        let mut files: Vec<&PathBuf> = self
            .files
            .iter()
            .filter(|path| Some(*path) != index)
            .collect();
        if let Some(order) = sort.order {
            order.arrange(&here, &mut folders, |(name, _)| (*name).clone());
            order.arrange(&here, &mut files, |path| name_of(path));
        } else if sort.reverse {
            folders.reverse();
            files.reverse();
        }
        let (folder_names, file_names): (Vec<_>, Vec<_>) = if dragging.is_some() {
            (
                folders.iter().map(|(name, _)| (*name).clone()).collect(),
                files.iter().map(|path| name_of(path)).collect(),
            )
        } else {
            Default::default()
        };
        // A folder's index note sits first, above its subfolders, and stays there.
        if let Some(index) = index {
            selection::record(ui.ctx(), [index.clone()]);
            if let Some(paths) = visible_files.as_mut() {
                paths.push(index.clone());
            }
            // The parent folder is already visible. Use the row's one reserved
            // detail slot for its index role instead of painting two labels there.
            let response = file_entry(ui, index, &mut open, Some("index"));
            crate::ui_probe::record(ui.ctx(), "badge:index", response.rect);
            if pending_reveal(ui.ctx()).as_deref() == Some(index.as_path()) {
                reveal_note_row(ui, index, response.rect);
            }
        }
        // Measure a real closed header at this zoom and spacing. Open branches
        // still recurse so their children contribute the correct scroll extent.
        let mut closed_stride = None;
        let clip = ui.clip_rect();
        for (name, folder) in folders {
            let id = format!("{prefix}/{name}");
            let entry = Path::new(id.trim_start_matches('/'));
            let folder_index = folder.index.as_ref();
            let persistent = ui.make_persistent_id(&id);
            let selection_len = selection::record(ui.ctx(), [entry.to_owned()]);
            let (selection_changed, toggle_folder) = ui.ctx().data_mut(|data| {
                let revision =
                    data.get_temp_mut_or_default::<u64>(persistent.with("folder-toggle"));
                let toggle = *revision != folder_toggle.revision;
                *revision = folder_toggle.revision;
                let previous =
                    data.get_temp_mut_or_default::<Option<PathBuf>>(persistent.with("active"));
                let changed = previous.as_deref() != active;
                *previous = active.map(Path::to_owned);
                (changed, toggle)
            });
            let resting_since = resting
                .as_ref()
                .filter(|resting| resting.folder.as_path() == entry)
                .map(|resting| resting.since);
            let reveal =
                if reveal_folder.is_some_and(|path| path.starts_with(id.trim_start_matches('/'))) {
                    Some(true)
                } else if toggle_folder {
                    Some(folder_toggle.open)
                } else if resting_since.is_some_and(|since| now - since >= EXPAND_AFTER) {
                    Some(true)
                } else {
                    (selection_changed
                        && active.is_some_and(|path| path.starts_with(id.trim_start_matches('/'))))
                    .then_some(true)
                };
            // Whether the folder was open before this pass, as the last pass left it.
            let open_key = persistent.with("open");
            let was_open = reveal.unwrap_or_else(|| {
                ui.ctx()
                    .data(|data| data.get_temp::<bool>(open_key))
                    .unwrap_or(false)
            });
            let start = ui.cursor().top();
            if !was_open
                && reveal.is_none()
                && let Some(stride) = closed_stride
                && (start + stride < clip.top() || start > clip.bottom())
            {
                ui.add_space(stride);
                continue;
            }
            let framed = ui.visuals().collapsing_header_frame;
            let idle_fill = ui.visuals().widgets.inactive.bg_fill;
            let idle_stroke = ui.visuals().widgets.inactive.bg_stroke;
            let pressed_stroke = ui.visuals().widgets.active.bg_stroke;
            ui.visuals_mut().collapsing_header_frame = true;
            ui.visuals_mut().widgets.inactive.bg_fill = if selection::contains(ui.ctx(), entry) {
                ui.visuals().selection.bg_fill
            } else {
                Color32::TRANSPARENT
            };
            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
            if dragging.is_some() {
                // The dragged folder looks pressed, without the keyboard-focus outline.
                ui.visuals_mut().widgets.active.bg_stroke = Stroke::NONE;
            }
            let hovered = ui.is_enabled()
                && (resting_since.is_some()
                    || ui.rect_contains_pointer(egui::Rect::from_min_size(
                        ui.cursor().min,
                        egui::vec2(ui.available_width(), 31.0),
                    )));
            let first_child = visible_files.as_ref().map_or(0, Vec::len);
            let highlight = dragging
                .is_some()
                .then(|| ui.painter().add(egui::Shape::Noop));
            let previous_wrap = ui.style().wrap_mode;
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            let header = egui::CollapsingHeader::new(
                RichText::new(name)
                    .size(13.0)
                    .line_height(Some(16.9))
                    .color(if hovered {
                        ui.visuals().text_color()
                    } else {
                        ui.visuals().weak_text_color()
                    }),
            )
            .id_salt(&id)
            .open(reveal)
            .icon(theme::disclosure)
            .default_open(false)
            .show(ui, |ui| {
                let (action, visible, _) = folder.show(
                    ui,
                    &id,
                    active,
                    sort,
                    folder_toggle,
                    reveal_folder,
                    visible_files,
                    drop,
                );
                if action.is_some() {
                    open = action;
                }
                revealed |= visible;
            });
            ui.style_mut().wrap_mode = previous_wrap;
            // The header keeps its open state under its own id.
            let state_id = header.header_response.id;
            let selection_click = selection::row(ui, &header.header_response, entry);
            // A click on the name of a folder with an index note opens the note and keeps
            // the folder open; the disclosure arrow alone still folds it.
            let arrow = ui.spacing().icon_width + ui.spacing().icon_spacing + 8.0;
            let name_click = header.header_response.clicked()
                && header
                    .header_response
                    .interact_pointer_pos()
                    .is_some_and(|pointer| pointer.x > header.header_response.rect.left() + arrow);
            let keep_open = if selection_click {
                Some(was_open)
            } else if name_click && let Some(index) = folder_index {
                open = Some(FileAction::Open(index.clone()));
                Some(true)
            } else {
                None
            };
            if let Some(keep_open) = keep_open
                && let Some(mut state) =
                    egui::collapsing_header::CollapsingState::load(ui.ctx(), state_id)
            {
                state.set_open(keep_open);
                state.store(ui.ctx());
                ui.ctx().request_repaint();
            }
            start_drag(&header.header_response, entry, name);
            let is_open = egui::collapsing_header::CollapsingState::load(ui.ctx(), state_id)
                .is_some_and(|state| state.is_open());
            if !is_open && header.body_response.is_none() {
                closed_stride = Some(ui.cursor().top() - start);
            }
            any_open |= is_open;
            ui.ctx()
                .data_mut(|data| data.insert_temp(open_key, is_open));
            find_slot(
                ui,
                drop,
                dragging.as_deref(),
                header.header_response.rect,
                &here,
                &folder_names,
                name,
                Some(is_open),
            );
            if let (Some(source), Some(slot)) = (&dragging, highlight) {
                let block = header
                    .body_response
                    .as_ref()
                    .map_or(header.header_response.rect, |body| {
                        header.header_response.rect.union(body.rect)
                    });
                if drop.folder.is_none() && ui.rect_contains_pointer(block) {
                    drop.folder = Some(entry.to_owned());
                    if !entry.starts_with(&source.path) && drop.slot.is_none() {
                        paint_drop_target(ui, slot, block, entry);
                    }
                }
            }
            if !is_open && let Some(paths) = visible_files.as_mut() {
                paths.truncate(first_child);
            }
            if !is_open {
                selection::truncate(ui.ctx(), selection_len);
            }
            ui.visuals_mut().collapsing_header_frame = framed;
            ui.visuals_mut().widgets.inactive.bg_fill = idle_fill;
            ui.visuals_mut().widgets.inactive.bg_stroke = idle_stroke;
            ui.visuals_mut().widgets.active.bg_stroke = pressed_stroke;
            header.header_response.context_menu(|ui| {
                theme::menu_style(ui);
                selection::clipboard_menu(ui, entry, &mut open);
                if selection::menu(ui, &mut open) {
                    return;
                }
                let path = PathBuf::from(id.trim_start_matches('/'));
                creation_menu(ui, &path, &mut open);
                reveal_menu(ui, &path, &mut open);
                ui.separator();
                let response = ui.button("Rename or move…");
                crate::ui_probe::record(
                    ui.ctx(),
                    format!("folder-rename:{}", path.display()),
                    response.rect,
                );
                if response.clicked() {
                    open = Some(FileAction::Rename(path.clone()));
                    ui.close();
                }
                let (delete, activated) = theme::delete_menu_item(ui, "Delete");
                crate::ui_probe::record(
                    ui.ctx(),
                    format!("folder-delete:{}", path.display()),
                    delete.rect,
                );
                if activated {
                    open = Some(FileAction::Trash(path));
                    ui.close();
                }
            });
            if reveal_folder == Some(Path::new(id.trim_start_matches('/'))) {
                let rect = header.header_response.rect;
                if rect.top() >= ui.clip_rect().top() && rect.bottom() <= ui.clip_rect().bottom() {
                    revealed = true;
                } else {
                    ui.scroll_to_rect(rect, Some(egui::Align::Center));
                    ui.ctx().request_repaint();
                }
            }
            crate::ui_probe::record(
                ui.ctx(),
                format!("folder:{}", id.trim_start_matches('/')),
                header.header_response.rect,
            );
        }
        selection::record(ui.ctx(), files.iter().map(|path| (*path).clone()));
        let row_height = 31.0 + ui.spacing().item_spacing.y;
        let top = ui.cursor().top();
        let first = (((ui.clip_rect().top() - top) / row_height).floor().max(0.0) as usize)
            .min(files.len())
            .saturating_sub(1);
        let last = ((((ui.clip_rect().bottom() - top) / row_height)
            .ceil()
            .max(0.0) as usize)
            .saturating_add(1))
        .clamp(first, files.len());
        if let Some(paths) = visible_files.as_mut() {
            paths.extend(files.iter().map(|path| (*path).clone()));
        }
        if let Some(target) = pending_reveal(ui.ctx())
            && let Some(slot) = files.iter().position(|path| **path == target)
        {
            reveal_note_row(
                ui,
                &target,
                egui::Rect::from_min_size(
                    egui::pos2(ui.cursor().left(), top + slot as f32 * row_height),
                    egui::vec2(ui.available_width(), 31.0),
                ),
            );
        }
        ui.add_space(first as f32 * row_height);
        for path in &files[first..last] {
            let response = file_entry(ui, path, &mut open, self.duplicate_detail(path).as_deref());
            find_slot(
                ui,
                drop,
                dragging.as_deref(),
                response.rect,
                &here,
                &file_names,
                &name_of(path),
                None,
            );
        }
        ui.add_space((files.len() - last) as f32 * row_height);
        if root && let Some(action) = selection::finish(ui) {
            open = Some(action);
        }
        (open, revealed, any_open)
    }
}

/// A row's own name, as the order stores it.
fn name_of(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// One file row: selection, opening, dragging and its context menu.
fn file_entry(
    ui: &mut egui::Ui,
    path: &Path,
    open: &mut Option<FileAction>,
    detail: Option<&str>,
) -> egui::Response {
    let title = rustidian::vault::file_title(path);
    let selected = selection::contains(ui.ctx(), path);
    let response = file_row_detail(ui, path, &title, selected, detail);
    let selection_click = selection::row(ui, &response, path);
    start_drag(&response, path, &title);
    crate::ui_probe::record(ui.ctx(), format!("file:{}", path.display()), response.rect);
    let response = response.on_hover_text(path.display().to_string());
    response.context_menu(|ui| {
        theme::menu_style(ui);
        selection::clipboard_menu(ui, path, open);
        if selection::menu(ui, open) {
            return;
        }
        if theme::menu_item(ui, theme::Icon::NewTab, "Open in new tab").clicked() {
            *open = Some(FileAction::OpenInNewTab(path.to_path_buf()));
            ui.close();
        }
        if rustidian::html_import::is_html(path)
            && theme::menu_item(ui, theme::Icon::Edit, "Edit source").clicked()
        {
            *open = Some(FileAction::EditSource(path.to_path_buf()));
            ui.close();
        }
        let bookmark = theme::menu_item(ui, theme::Icon::Bookmark, "Bookmark…");
        crate::ui_probe::record(
            ui.ctx(),
            format!("file-bookmark:{}", path.display()),
            bookmark.rect,
        );
        if bookmark.clicked() {
            *open = Some(FileAction::Bookmark(path.to_path_buf()));
            ui.close();
        }
        reveal_menu(ui, path, open);
        if theme::menu_item(ui, theme::Icon::Copy, "Copy path").clicked() {
            *open = Some(FileAction::CopyPath(path.to_path_buf()));
            ui.close();
        }
        ui.separator();
        if theme::menu_item(ui, theme::Icon::Edit, "Rename…").clicked() {
            *open = Some(FileAction::Rename(path.to_path_buf()));
            ui.close();
        }
        if theme::delete_menu_item(ui, "Delete").1 {
            *open = Some(FileAction::Trash(path.to_path_buf()));
            ui.close();
        }
    });
    if response.clicked() && !selection_click {
        *open = Some(FileAction::Open(path.to_path_buf()));
    }
    response
}

/// The place between siblings that a drag over `rect` (the row of `name` in `folder`)
/// points at: a file row's top or bottom half, or a folder row's top or bottom third
/// (bottom only while folded); the rest of a folder row moves the drag into it. Only rows
/// dragged from this same folder and group (folders or files) reorder.
#[allow(clippy::too_many_arguments)]
fn find_slot(
    ui: &egui::Ui,
    drop: &mut DropTarget,
    dragged: Option<&Dragged>,
    rect: egui::Rect,
    folder: &Path,
    group: &[String],
    name: &str,
    folder_row_open: Option<bool>,
) {
    let Some(dragged) = dragged else {
        return;
    };
    if drop.slot.is_some() || !ui.rect_contains_pointer(rect) {
        return;
    }
    let moving: Vec<String> = dragged
        .paths
        .iter()
        .filter(|path| path.parent() == Some(folder))
        .map(|path| name_of(path))
        .collect();
    if moving.len() != dragged.paths.len() || !moving.iter().all(|name| group.contains(name)) {
        return;
    }
    let Some(pointer) = ui.input(|input| input.pointer.latest_pos()) else {
        return;
    };
    let fraction = (pointer.y - rect.top()) / rect.height().max(1.0);
    let after = match folder_row_open {
        None => fraction >= 0.5,
        Some(_) if fraction < 0.3 => false,
        Some(false) if fraction > 0.7 => true,
        Some(_) => return,
    };
    let reordered = rustidian::explorer_order::placed(group, &moving, name, after);
    if reordered == group {
        return;
    }
    let y = if after { rect.bottom() } else { rect.top() };
    drop.slot = Some(Slot {
        folder: folder.to_owned(),
        group: reordered,
        line: [
            egui::pos2(rect.left() + 4.0, y),
            egui::pos2(rect.right() - 6.0, y),
        ],
    });
}

#[cfg(test)]
mod tests {
    use eframe::egui;
    use std::path::Path;

    #[test]
    fn a_reveal_lapses_after_a_second_and_cancelling_drops_it() {
        let ctx = egui::Context::default();
        let at = |time: f64| {
            ctx.run_ui(
                egui::RawInput {
                    time: Some(time),
                    ..Default::default()
                },
                |_| {},
            )
            .drop_without_applying_deltas();
        };
        let note = Path::new("Folder/Note.md");
        at(1.0);
        super::reveal(&ctx, note);
        at(1.9);
        assert_eq!(super::pending_reveal(&ctx).as_deref(), Some(note));
        at(2.1);
        assert_eq!(super::pending_reveal(&ctx), None);
        super::reveal(&ctx, note);
        super::cancel_reveal(&ctx);
        assert_eq!(super::pending_reveal(&ctx), None);
    }

    #[test]
    fn long_folder_names_truncate_without_widening_sidebar() {
        let ctx = egui::Context::default();
        let mut tree = super::Tree::default();
        let mut branch = tree.folders.entry("Learning".to_owned()).or_default();
        branch = branch
            .folders
            .entry("8. Notebook (Function Arguments and Mutability)".to_owned())
            .or_default();
        branch.files.push(
            Path::new(
                "Learning/8. Notebook (Function Arguments and Mutability)/My Python Notes.md",
            )
            .to_path_buf(),
        );

        let mut panel_width = 0.0;
        for _ in 0..2 {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                let pane = egui::Panel::left("explorer")
                    .default_size(180.0)
                    .min_size(180.0)
                    .max_size(450.0)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.set_max_width(ui.available_width());
                        crate::theme::sidebar_scroll().show(ui, |ui| {
                            let mut visible = None;
                            let mut drop_folder = super::DropTarget::default();
                            tree.show(
                                ui,
                                "",
                                None,
                                super::Sort {
                                    reverse: false,
                                    order: None,
                                },
                                Default::default(),
                                Some(Path::new(
                                    "Learning/8. Notebook (Function Arguments and Mutability)",
                                )),
                                &mut visible,
                                &mut drop_folder,
                            );
                        });
                    });
                panel_width = pane.response.rect.width();
            })
            .drop_without_applying_deltas();
        }
        assert!(
            panel_width <= 185.0,
            "sidebar expanded to {panel_width}px for a long folder name"
        );
    }
}
