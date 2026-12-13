//! The Agent tab: a coding agent's own terminal interface, live, in the vault.
#[path = "chat_draft.rs"]
mod draft;
use crate::{theme, ui_probe};
use eframe::egui::{
    self, Align2, Color32, Event, FontId, Key, Modifiers, MouseWheelUnit, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, Vec2,
    emath::GuiRounding as _,
    text::{LayoutJob, TextFormat},
};
use portable_pty::ExitStatus;
use rustidian::terminal::{self, Backend, Session};
use serde::{Deserialize, Serialize};
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// The terminal's keyboard focus; while it has focus, keys go to the agent.
pub fn focus_id() -> egui::Id {
    egui::Id::unique("agent-terminal")
}

/// The vault's agent choice, in `$XDG_STATE_HOME/rustidian/agent/<vault>.json`.
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    backend: Option<Backend>,
}

/// Cells chosen with the mouse, as screen (row, column), from where the drag
/// began to where it is now.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Selection {
    anchor: (u16, u16),
    end: (u16, u16),
}

impl Selection {
    /// The first and last cell in reading order.
    fn ordered(self) -> ((u16, u16), (u16, u16)) {
        if self.anchor <= self.end {
            (self.anchor, self.end)
        } else {
            (self.end, self.anchor)
        }
    }

    #[cfg(test)]
    fn contains(self, row: u16, col: u16) -> bool {
        let (first, last) = self.ordered();
        first <= (row, col) && (row, col) <= last
    }

    /// The selected text, lines joined as the screen wrapped them.
    fn text(self, screen: &vt100::Screen) -> String {
        let (first, last) = self.ordered();
        screen.contents_between(first.0, first.1, last.0, last.1 + 1)
    }
}

/// Whether a chat starts a fresh conversation or the agent's own history picker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Launch {
    New,
    Resume,
}

/// One conversation: an agent on its own terminal. A chat keeps running while
/// another is shown, so switching back finds it where it was.
struct Chat {
    /// Its place in opening order, which names it until the agent gives a title.
    number: usize,
    name: Option<String>,
    /// The agent picked for this chat; `None` follows the vault's choice.
    backend: Option<Backend>,
    session: Option<Session>,
    launch: Launch,
    /// Start at its next show: a new chat, a history picker or another agent.
    start: bool,
    /// Input has reached this agent, so replacing it would discard a conversation.
    used: bool,
    /// A launch failure kept visible in the terminal area after its notice expires.
    start_error: Option<String>,
    wheel: f32,
    mouse_pressed: bool,
    selection: Option<Selection>,
    draft: String,
    draft_selection: Option<egui::text::CCursorRange>,
}

impl Chat {
    fn new(number: usize, backend: Option<Backend>) -> Self {
        Self::launch(number, backend, Launch::New)
    }

    fn launch(number: usize, backend: Option<Backend>, launch: Launch) -> Self {
        Self {
            number,
            name: None,
            backend,
            session: None,
            launch,
            start: true,
            used: false,
            start_error: None,
            wheel: 0.0,
            mouse_pressed: false,
            selection: None,
            draft: String::new(),
            draft_selection: None,
        }
    }

    /// The title the agent set, without its leading spinner or status mark.
    fn agent_title(&self) -> String {
        self.session
            .as_ref()
            .map(|session| clean_title(&session.lock().callbacks().title))
            .unwrap_or_default()
    }
}

/// A terminal title without the spinner or status mark agents put before it.
fn clean_title(title: &str) -> String {
    title
        .trim_start_matches(|letter: char| !letter.is_alphanumeric())
        .trim()
        .to_owned()
}

/// The chat keys, which stay with the panel while the terminal has focus.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ChatKey {
    /// Ctrl+Shift+T.
    New,
    /// Ctrl+Shift+W.
    Close,
    /// Ctrl+Tab.
    Next,
    /// Ctrl+Shift+Tab.
    Previous,
}

/// The chat key `event` presses. Ctrl+T and Ctrl+W stay the agent's (Elpis
/// expands output with Ctrl+T, and Ctrl+W deletes a word), so the new and close
/// keys add Shift, as a terminal's own tab keys do.
fn chat_key(event: &Event) -> Option<ChatKey> {
    let Event::Key {
        key,
        pressed: true,
        modifiers,
        ..
    } = event
    else {
        return None;
    };
    if !modifiers.command || modifiers.alt {
        return None;
    }
    match (key, modifiers.shift) {
        (Key::T, true) => Some(ChatKey::New),
        (Key::W, true) => Some(ChatKey::Close),
        (Key::Tab, false) => Some(ChatKey::Next),
        (Key::Tab, true) => Some(ChatKey::Previous),
        _ => None,
    }
}

/// The tab names: each chat's agent title, else its agent's name; a name that
/// several chats share gets each one's number.
fn chat_names(chats: &[(usize, String)]) -> Vec<String> {
    chats
        .iter()
        .map(|(number, name)| {
            if chats.iter().filter(|(_, other)| other == name).count() > 1 {
                format!("{name} {number}")
            } else {
                name.clone()
            }
        })
        .collect()
}

/// A tab name cut to fit beside the others, with an ellipsis.
fn short(name: &str) -> String {
    const MOST: usize = 22;
    if name.chars().count() <= MOST {
        name.to_owned()
    } else {
        let cut: String = name.chars().take(MOST - 1).collect();
        format!("{}…", cut.trim_end())
    }
}

#[derive(Default)]
pub struct Panel {
    root: Option<PathBuf>,
    /// The vault's agent choice: the one a new chat starts.
    chosen: Option<Backend>,
    installed: Vec<(Backend, PathBuf)>,
    chats: Vec<Chat>,
    /// The chat on screen.
    active: usize,
    pub fullscreen: bool,
    rename: Option<Rename>,
    rename_focus: bool,
    /// Chats opened in this vault, which numbers the next one.
    opened: usize,
    /// Chat keys pressed in the terminal, applied at the next show.
    pending: Vec<ChatKey>,
    focus: bool,
    keys: Keys,
    /// Ctrl+Shift+V: ask the window for the clipboard at the next show.
    paste: bool,
    /// Text to put on the clipboard at the next show.
    copy: Option<String>,
    /// Re-armed by every draw: output asks for one frame, none while the tab is hidden.
    awake: Arc<AtomicBool>,
}

struct Rename {
    index: usize,
    value: String,
    initial: String,
}

impl Panel {
    /// Whether an agent runs in any chat.
    pub fn running(&self) -> bool {
        self.chats.iter().any(|chat| chat.session.is_some())
    }

    /// Give the terminal keyboard focus at the next show.
    pub fn focus(&mut self) {
        self.focus = true;
    }

    fn open(&mut self, root: &Path) {
        if self.root.as_deref() == Some(root) {
            return;
        }
        // Replacing the panel ends the previous vault's agents.
        let focus = self.focus;
        *self = Self {
            root: Some(root.to_owned()),
            chosen: load(root),
            ..Default::default()
        };
        self.new_chat();
        // A tab restored at launch must not take the keys from the editor.
        self.focus = focus;
    }

    /// Open a chat with the vault's agent and show it.
    fn open_chat(&mut self, launch: Launch) {
        self.opened += 1;
        let chat = match launch {
            Launch::New => Chat::new(self.opened, self.chosen),
            Launch::Resume => Chat::launch(self.opened, self.chosen, launch),
        };
        self.chats.push(chat);
        self.active = self.chats.len() - 1;
        self.focus = true;
    }

    fn new_chat(&mut self) {
        self.open_chat(Launch::New);
    }

    /// Open the agent's own previous-conversation picker. An untouched fresh
    /// chat is reused; a conversation in progress is never replaced.
    fn history_chat(&mut self) {
        let index = self.active;
        let (launch, used) = self
            .chats
            .get(index)
            .map(|chat| (chat.launch, chat.used))
            .unwrap_or((Launch::New, false));
        if launch == Launch::Resume && !used {
            self.focus = true;
            return;
        }
        if self.chats.len() == 1 && !used {
            let active = &mut self.chats[index];
            active.session = None;
            active.mouse_pressed = false;
            active.selection = None;
            active.start_error = None;
            active.launch = Launch::Resume;
            active.start = true;
            self.focus = true;
        } else {
            self.open_chat(Launch::Resume);
        }
    }

    /// Close a chat, ending its agent; closing the last one opens a fresh chat.
    fn close_chat(&mut self, index: usize) {
        if index >= self.chats.len() {
            return;
        }
        // The agent ends off this thread when its session drops.
        self.chats.remove(index);
        if self.chats.is_empty() {
            self.new_chat();
            return;
        }
        if index < self.active || self.active >= self.chats.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.focus = true;
    }

    /// Show the chat `step` places on, wrapping around.
    fn cycle(&mut self, step: isize) {
        let count = self.chats.len() as isize;
        if count > 0 {
            self.active = (self.active as isize + step).rem_euclid(count) as usize;
            self.focus = true;
        }
    }

    fn apply(&mut self, key: ChatKey) {
        match key {
            ChatKey::New => self.new_chat(),
            ChatKey::Close => self.close_chat(self.active),
            ChatKey::Next => self.cycle(1),
            ChatKey::Previous => self.cycle(-1),
        }
    }

    /// The agent `wanted` when installed, else the vault's choice, else the first installed.
    fn backend(&self, wanted: Option<Backend>) -> Option<&(Backend, PathBuf)> {
        let find = |wanted: Option<Backend>| {
            self.installed
                .iter()
                .find(|(backend, _)| Some(*backend) == wanted)
        };
        find(wanted)
            .or_else(|| find(self.chosen))
            .or_else(|| self.installed.first())
    }

    /// Send the window's keyboard input to the shown agent while the terminal
    /// has focus; Ctrl+Shift+A and the chat keys stay with the app. This runs
    /// before egui reads the input, so Tab, arrows and Escape do not move focus.
    pub fn raw_input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let editing = self
            .chats
            .get(self.active)
            .is_some_and(|chat| ctx.memory(|m| m.has_focus(draft::id(chat.number))));
        if !editing && !ctx.memory(|memory| memory.has_focus(focus_id())) {
            return;
        }
        let Self {
            chats,
            active,
            pending,
            keys,
            paste,
            copy,
            ..
        } = self;
        let before = pending.len();
        raw.events.retain(|event| match chat_key(event) {
            Some(key) => {
                pending.push(key);
                false
            }
            None => true,
        });
        if pending.len() > before {
            ctx.request_repaint();
        }
        if editing {
            return;
        }
        let Some(Chat {
            session: Some(session),
            selection,
            used,
            ..
        }) = chats.get_mut(*active)
        else {
            return;
        };
        if session.exit().is_some() {
            return;
        }
        let (application_cursor, bracketed) = {
            let parser = session.lock();
            let screen = parser.screen();
            (screen.application_cursor(), screen.bracketed_paste())
        };
        let mut bytes = Vec::new();
        raw.events.retain(|event| {
            match route(
                event,
                keys,
                application_cursor,
                bracketed,
                selection.is_some(),
            ) {
                Routed::Keep => return true,
                Routed::Send(sent) => bytes.extend(sent),
                Routed::RequestPaste => *paste = true,
                Routed::CopySelection => {
                    *copy = selection
                        .take()
                        .map(|chosen| chosen.text(session.lock().screen()));
                }
            }
            false
        });
        if !bytes.is_empty() {
            // Typing brings the view back to the bottom and ends a selection.
            session.lock().screen_mut().set_scrollback(0);
            *selection = None;
            *used = true;
            session.write(bytes);
        }
    }

    fn displayed_chat_names(&self) -> Vec<String> {
        chat_names(
            &self
                .chats
                .iter()
                .map(|chat| {
                    let title = chat.agent_title();
                    let name = if let Some(name) = &chat.name {
                        name.clone()
                    } else if title.is_empty() {
                        self.backend(chat.backend)
                            .map_or("Chat", |(backend, _)| backend.label())
                            .to_owned()
                    } else {
                        title
                    };
                    (chat.number, name)
                })
                .collect::<Vec<_>>(),
        )
    }

    fn begin_rename(&mut self, index: usize, value: String) {
        self.rename = Some(Rename {
            index,
            initial: value.clone(),
            value,
        });
        self.rename_focus = true;
    }

    fn accept_rename(&mut self, rename: Rename) {
        let name = rename.value.trim();
        if name != rename.initial
            && let Some(chat) = self.chats.get_mut(rename.index)
        {
            chat.name = (!name.is_empty()).then(|| name.to_owned());
        }
    }

    /// The chat tabs, each with its close button, and the button for a new chat.
    fn chat_tabs(&mut self, ui: &mut egui::Ui) {
        let names = self.displayed_chat_names();
        let several = self.chats.len() > 1;
        let (mut show, mut close, mut new) = (None, None, false);
        let mut begin_rename = None;
        let strip = ui.horizontal_wrapped(|ui| {
            theme::tab_style(ui);
            ui.spacing_mut().item_spacing.x = crate::theme::space::XS;
            for (index, name) in names.iter().enumerate() {
                let tab = ui
                    .selectable_label(index == self.active, RichText::new(short(name)).size(12.0))
                    .on_hover_text(name);
                if index == self.active {
                    ui.painter().line_segment(
                        [tab.rect.left_bottom(), tab.rect.right_bottom()],
                        egui::Stroke::new(theme::space::HAIRLINE, theme::accent(ui)),
                    );
                }
                ui_probe::record(ui.ctx(), format!("agent-chat:{index}:{name}"), tab.rect);
                if tab.clicked() {
                    show = Some(index);
                }
                if tab.double_clicked() {
                    begin_rename = Some(index);
                }
                tab.context_menu(|ui| {
                    theme::menu_style(ui);
                    if ui.button("Rename").clicked() {
                        begin_rename = Some(index);
                        ui.close();
                    }
                });
                if tab.middle_clicked() {
                    close = Some(index);
                }
                if several {
                    let cross = theme::compact_icon_button(
                        ui,
                        theme::Icon::Close,
                        "Close chat (Ctrl+Shift+W)",
                    );
                    ui_probe::record(ui.ctx(), format!("agent-chat-close:{index}"), cross.rect);
                    if cross.clicked() {
                        close = Some(index);
                    }
                }
            }
            let plus = theme::icon_button(ui, theme::Icon::NewTab, "New chat (Ctrl+Shift+T)");
            ui_probe::record(ui.ctx(), "agent-new-chat", plus.rect);
            new = plus.clicked();
        });
        ui_probe::record(ui.ctx(), "agent-chats", strip.response.rect);
        if let Some(index) = begin_rename {
            self.begin_rename(index, names[index].clone());
        }
        if let Some(mut rename) = self.rename.take() {
            let mut accept = false;
            let mut cancel = false;
            let ctx = ui.ctx().clone();
            let response = egui::Modal::new(egui::Id::unique("agent-rename-dialog"))
                .frame(theme::dialog_frame(&ctx))
                .show(&ctx, |ui| {
                    ui.set_width(360.0f32.min((ctx.content_rect().width() - 48.0).max(220.0)));
                    theme::dialog_style(ui);
                    cancel = theme::dialog_header(ui, "Rename chat", "Cancel").clicked();
                    ui.add_space(theme::space::S);
                    ui.label("Chat name");
                    let input = ui.add(theme::text_field(
                        egui::TextEdit::singleline(&mut rename.value)
                            .id_salt("agent-rename-input")
                            .desired_width(f32::INFINITY),
                    ));
                    ui_probe::record(ui.ctx(), "agent-rename-input", input.rect);
                    if std::mem::take(&mut self.rename_focus) {
                        input.request_focus();
                    }
                    let (submit, cancel_button) = theme::dialog_actions(ui, "Rename", false);
                    accept = submit.clicked()
                        || (input.has_focus() || input.lost_focus())
                            && ui.input(|i| i.key_pressed(Key::Enter));
                    cancel |= cancel_button.clicked();
                });
            cancel |= response.should_close();
            if accept {
                self.accept_rename(rename);
                self.focus = true;
            } else if cancel {
                self.focus = true;
            } else {
                self.rename = Some(rename);
            }
        }
        if let Some(index) = show {
            self.active = index;
            if self.rename.is_none() {
                self.focus = true;
            }
        }
        if let Some(index) = close {
            self.close_chat(index);
        }
        if new {
            self.new_chat();
        }
        ui_probe::metric(ui.ctx(), "agent-chat-count", self.chats.len() as f32);
        ui_probe::metric(ui.ctx(), "agent-chat-active", self.active as f32);
    }

    /// The tab's content. `font` is the editor's code font.
    pub fn show(&mut self, ui: &mut egui::Ui, root: &Path, font: &FontId) {
        self.open(root);
        // Output asks for at most one frame per draw, and none while the tab is hidden.
        self.awake.store(true, Ordering::Release);
        theme::interface_style(ui);
        for key in std::mem::take(&mut self.pending) {
            self.apply(key);
        }
        self.chat_tabs(ui);
        ui.add_space(crate::theme::space::XS);
        let active = self.active;
        let starting = std::mem::take(&mut self.chats[active].start);
        if starting {
            self.installed = terminal::discover(&std::env::var_os("PATH").unwrap_or_default());
        }
        let current = self
            .backend(self.chats[active].backend)
            .map(|(backend, _)| *backend);
        let status = if self.installed.is_empty() {
            "No agent".to_owned()
        } else if let Some(exit) = self.chats[active].session.as_mut().and_then(Session::exit) {
            describe(exit)
        } else if self.chats[active].session.is_some() {
            "Running".to_owned()
        } else if starting {
            "Starting".to_owned()
        } else {
            "Stopped".to_owned()
        };
        let mut picked = current;
        let mut replace = false;
        let header = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = theme::space::XS;
            ui.set_min_height(28.0);
            ui.add_enabled_ui(!self.installed.is_empty(), |ui| {
                let combo = egui::ComboBox::from_id_salt("agent-backend")
                    .width(0.0)
                    .icon(theme::combo_chevron)
                    .selected_text(current.map_or("No agent", Backend::label))
                    .show_ui(ui, |ui| {
                        theme::menu_style(ui);
                        for (backend, _) in &self.installed {
                            let item =
                                ui.selectable_value(&mut picked, Some(*backend), backend.label());
                            ui_probe::record(
                                ui.ctx(),
                                format!("agent-backend:{}", backend.label()),
                                item.rect,
                            );
                        }
                    });
                ui_probe::record(ui.ctx(), "agent-backend", combo.response.rect);
            });
            let rename = theme::icon_button(ui, theme::Icon::Edit, "Rename chat");
            ui_probe::record(ui.ctx(), "agent-rename", rename.rect);
            if rename.clicked()
                && let Some(value) = self.displayed_chat_names().get(active).cloned()
            {
                self.begin_rename(active, value);
            }
            let (icon, tip) = if self.fullscreen {
                (theme::Icon::FullscreenExit, "Exit full screen")
            } else {
                (theme::Icon::Fullscreen, "Full screen")
            };
            let expand = theme::icon_button(ui, icon, tip);
            ui_probe::record(ui.ctx(), "agent-fullscreen", expand.rect);
            if expand.clicked() {
                self.fullscreen = !self.fullscreen;
                self.focus = true;
            }
            let history = theme::icon_button(ui, theme::Icon::Recovery, "Chat history");
            ui_probe::record(ui.ctx(), "agent-history", history.rect);
            if history.clicked() {
                self.history_chat();
                ui.ctx().request_repaint();
            }
            ui_probe::record(ui.ctx(), format!("agent-status:{status}"), history.rect);
        });
        ui_probe::record(ui.ctx(), "agent-header", header.response.rect);
        if picked != current
            && let Some(backend) = picked
        {
            // This chat changes agent; the next new chat starts the same one.
            self.chats[active].backend = Some(backend);
            self.chosen = Some(backend);
            if let Err(error) = save(root, backend) {
                eprintln!("Cannot save the agent choice: {error}");
            }
            replace = true;
        }
        if replace {
            // The old agent ends off this thread; the new one starts with the next frame.
            let chat = &mut self.chats[active];
            chat.session = None;
            chat.mouse_pressed = false;
            chat.selection = None;
            chat.used = false;
            chat.start_error = None;
            chat.start = true;
            self.focus = true;
            ui.ctx().request_repaint();
        }
        ui.add_space(crate::theme::space::XS);
        let cell =
            ui.fonts_mut(|fonts| egui::vec2(fonts.glyph_width(font, 'M'), fonts.row_height(font)));
        // Column 0 lines up with the header's text (the backend picker and the tabs above
        // are buttons padded by `M`), and the right edge keeps the same inset.
        let mut area = ui
            .available_rect_before_wrap()
            .shrink2(egui::vec2(crate::theme::space::M, 0.0));
        let compose = area.height() > 90.0 && matches!(status.as_str(), "Running" | "Starting");
        let send_size = compose.then(|| draft::send_size(ui));
        if let Some(send) = send_size {
            let row = send.y.max(theme::space::CONTROL);
            area.max.y -= ui.spacing().item_spacing.y + row + theme::space::S;
        }
        let size = (
            (area.height() / cell.y).floor().clamp(1.0, 500.0) as u16,
            (area.width() / cell.x).floor().clamp(2.0, 1000.0) as u16,
        );
        if starting {
            self.chats[active].start_error = None;
        }
        if starting && current.is_none() {
            crate::notices::report(
                ui.ctx(),
                "No agent CLI found. Notes and editing still work; install Elpis, Codex or Claude, then open a new chat.",
            );
        }
        if starting && let Some((backend, program)) = self.backend(current).cloned() {
            let (ctx, awake) = (ui.ctx().clone(), self.awake.clone());
            let repaint = move || {
                if awake.swap(false, Ordering::AcqRel) {
                    ctx.request_repaint();
                }
            };
            let args = match self.chats[active].launch {
                Launch::New => backend.context_args(root),
                Launch::Resume => backend.resume_args(root),
            };
            match Session::start(&program, &args, root, size, repaint) {
                Ok(session) => self.chats[active].session = Some(session),
                Err(error) => {
                    let message = format!("Couldn’t start {}: {error}", backend.label());
                    self.chats[active].start_error = Some(message.clone());
                    crate::notices::report(ui.ctx(), message);
                }
            }
        }
        let Self {
            chats,
            focus,
            paste,
            copy,
            ..
        } = self;
        let Chat {
            session,
            wheel,
            mouse_pressed,
            selection,
            used,
            ..
        } = &mut chats[active];
        if let Some(session) = session
            && session.exit().is_none()
        {
            session.resize(size);
        }
        ui.allocate_rect(area, Sense::hover());
        let response = ui.interact(area, focus_id(), Sense::click_and_drag());
        if response.clicked() || response.drag_started() || std::mem::take(focus) {
            response.request_focus();
        }
        ui_probe::record(ui.ctx(), "agent-terminal", area);
        if std::mem::take(paste) {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            ui.ctx().request_repaint();
        }
        if let Some(text) = copy.take() {
            ui.ctx().copy_text(text);
        }
        let painter = ui.painter_at(area);
        let colors = Colors::new(ui.visuals());
        match session {
            Some(session) => {
                let mut parser = session.lock();
                parser.callbacks_mut().colors = [colors.foreground, colors.background].map(rgb);
                let screen_size = parser.screen().size();
                // A fullscreen TUI owns its mouse gestures. Shift-drag still selects
                // terminal cells, as does a plain drag in a line-oriented chat.
                let screen = parser.screen();
                let interactive_mouse = screen.alternate_screen()
                    && screen.mouse_protocol_mode() == vt100::MouseProtocolMode::AnyMotion
                    && screen.mouse_protocol_encoding() == vt100::MouseProtocolEncoding::Sgr;
                let local_selection = if interactive_mouse {
                    let routed = forward_pointer(
                        ui,
                        &response,
                        area,
                        cell,
                        screen_size,
                        mouse_pressed,
                        session,
                    );
                    if routed {
                        *selection = None;
                        *used = true;
                    }
                    !routed && !*mouse_pressed
                } else {
                    *mouse_pressed = false;
                    true
                };
                if local_selection && let Some(pointer) = response.interact_pointer_pos() {
                    let at = |point| cell_at(point, area, cell, screen_size);
                    if response.drag_started() {
                        // egui starts a drag once the pointer has moved: anchor where it was pressed.
                        let origin = ui.input(|input| input.pointer.press_origin());
                        *selection = Some(Selection {
                            anchor: at(origin.unwrap_or(pointer)),
                            end: at(pointer),
                        });
                    } else if (response.dragged() || response.drag_stopped())
                        && let Some(selection) = selection
                    {
                        selection.end = at(pointer);
                    }
                }
                if response.clicked() {
                    *selection = None;
                }
                if response.hovered() && scroll(ui, wheel, &mut parser, area, cell, session) {
                    *selection = None;
                    *used = true;
                }
                let screen = parser.screen();
                response.context_menu(|ui| {
                    theme::menu_style(ui);
                    ui.weak("Chat output");
                    if draft::item(ui, "Copy", "Ctrl+C", selection.is_some())
                        && let Some(chosen) = selection.take()
                    {
                        ui.ctx().copy_text(chosen.text(screen));
                        response.request_focus();
                    }
                    draft::item(ui, "Cut", "Draft only", false);
                    if draft::item(ui, "Paste", "Ctrl+V", true) {
                        response.request_focus();
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                    }
                    if draft::item(ui, "Select visible text", "", true) {
                        *selection = Some(Selection {
                            anchor: (0, 0),
                            end: (
                                screen_size.0.saturating_sub(1),
                                screen_size.1.saturating_sub(1),
                            ),
                        });
                        response.request_focus();
                    }
                });
                paint(
                    &painter,
                    area.min,
                    cell,
                    font,
                    screen,
                    &colors,
                    response.has_focus(),
                );
                if let Some(selection) = *selection {
                    let (first, last) = selection.ordered();
                    for row in first.0..=last.0 {
                        let start = if row == first.0 { first.1 } else { 0 };
                        let end = if row == last.0 {
                            last.1
                        } else {
                            screen_size.1.saturating_sub(1)
                        };
                        let rect = Rect::from_min_size(
                            area.min
                                + egui::vec2(f32::from(start) * cell.x, f32::from(row) * cell.y),
                            egui::vec2(f32::from(end.saturating_sub(start) + 1) * cell.x, cell.y),
                        );
                        painter.rect_filled(rect, 0, ui.visuals().selection.bg_fill);
                    }
                }
                if ui_probe::enabled() {
                    for (row, text) in screen.rows(0, screen_size.1).enumerate() {
                        let text = text.trim_end();
                        if !text.is_empty() {
                            let top = area.top() + row as f32 * cell.y;
                            ui_probe::record(
                                ui.ctx(),
                                format!("terminal-row:{row:02}:{text}"),
                                Rect::from_min_max(
                                    egui::pos2(area.left(), top),
                                    egui::pos2(area.right(), top + cell.y),
                                ),
                            );
                        }
                    }
                    ui_probe::metric(ui.ctx(), "terminal-scrollback", screen.scrollback() as f32);
                    ui_probe::metric(ui.ctx(), "terminal-pid", session.pid() as f32);
                    ui_probe::metric(
                        ui.ctx(),
                        "terminal-selected",
                        f32::from(u8::from(selection.is_some())),
                    );
                }
            }
            None => {
                let message = if let Some(error) = &self.chats[active].start_error {
                    error.clone()
                } else if self.installed.is_empty() {
                    "No agent CLI found. Notes, editing, drawing, read aloud and dictation still work. Install Elpis, Codex or Claude, then open a new chat.".to_owned()
                } else if current.is_none() {
                    "Choose an installed agent to begin.".to_owned()
                } else {
                    String::new()
                };
                if !message.is_empty() {
                    ui_probe::record(ui.ctx(), "agent-empty-state", area);
                    ui_probe::record(ui.ctx(), format!("agent-empty:{message}"), area);
                }
                let color = ui.visuals().weak_text_color();
                let galley = painter.layout(
                    message,
                    egui::TextStyle::Body.resolve(ui.style()),
                    color,
                    area.width(),
                );
                painter.galley(area.left_top(), galley, color);
            }
        }
        if let Some(send) = send_size {
            let mut bounds = ui.available_rect_before_wrap();
            bounds.min.x = area.left();
            bounds.max.x = area.right();
            let mut row = ui.new_child(egui::UiBuilder::new().max_rect(bounds));
            draft::show(&mut row, &mut self.chats[active], send.x);
        }
        ui_probe::metric(ui.ctx(), "terminal-rows", f32::from(size.0));
        ui_probe::metric(ui.ctx(), "terminal-cols", f32::from(size.1));
        ui_probe::metric(
            ui.ctx(),
            "terminal-focused",
            f32::from(u8::from(response.has_focus())),
        );
    }
}

/// "Exited (code N)", or the signal that ended the agent.
fn describe(status: &ExitStatus) -> String {
    match status.signal() {
        Some(signal) => format!("Exited ({signal})"),
        None => format!("Exited (code {})", status.exit_code()),
    }
}

/// The screen cell under a point of the terminal, clamped to the screen.
fn cell_at(point: Pos2, area: Rect, cell: Vec2, (rows, cols): (u16, u16)) -> (u16, u16) {
    let offset = point - area.min;
    let clamp = |value: f32, count: u16| {
        value.floor().clamp(0.0, f32::from(count.saturating_sub(1))) as u16
    };
    (
        clamp(offset.y / cell.y, rows),
        clamp(offset.x / cell.x, cols),
    )
}

/// Forward the primary pointer to a fullscreen application using SGR mouse mode.
fn forward_pointer(
    ui: &egui::Ui,
    response: &egui::Response,
    area: Rect,
    cell: Vec2,
    size: (u16, u16),
    pressed: &mut bool,
    session: &Session,
) -> bool {
    let mut bytes = Vec::new();
    let mut gesture = *pressed;
    ui.input(|input| {
        for event in &input.events {
            let (pos, code, suffix, modifiers) = match event {
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: down,
                    modifiers,
                } => {
                    if *down {
                        if modifiers.shift || !response.contains_pointer() || !area.contains(*pos) {
                            continue;
                        }
                        *pressed = true;
                    } else if !std::mem::take(pressed) {
                        continue;
                    }
                    gesture = true;
                    (*pos, 0, if *down { 'M' } else { 'm' }, *modifiers)
                }
                Event::PointerMoved(pos) if *pressed => (*pos, 32, 'M', input.modifiers),
                Event::PointerMoved(pos)
                    if response.hovered()
                        && !input.pointer.primary_down()
                        && !input.modifiers.shift
                        && area.contains(*pos) =>
                {
                    (*pos, 35, 'M', input.modifiers)
                }
                _ => continue,
            };
            let (row, column) = cell_at(pos, area, cell, size);
            let code = code + u8::from(modifiers.alt) * 8 + u8::from(modifiers.ctrl) * 16;
            write!(bytes, "\x1b[<{code};{};{}{suffix}", column + 1, row + 1).expect("write to Vec");
        }
    });
    if !bytes.is_empty() {
        session.write(bytes);
    }
    gesture
}

/// The mouse wheel scrolls back through the output, or goes to an agent that
/// asked for mouse reports or, in its alternate screen, for arrow keys.
/// `wheel` keeps the part of a line not yet scrolled. True when it scrolled.
fn scroll(
    ui: &egui::Ui,
    wheel: &mut f32,
    parser: &mut terminal::Parser,
    area: Rect,
    cell: Vec2,
    session: &Session,
) -> bool {
    let size = parser.screen().size();
    *wheel += ui.input(|input| {
        input
            .events
            .iter()
            .map(|event| match event {
                Event::MouseWheel { unit, delta, .. } => match unit {
                    MouseWheelUnit::Point => delta.y / cell.y,
                    MouseWheelUnit::Line => delta.y * 3.0,
                    MouseWheelUnit::Page => delta.y * f32::from(size.0),
                },
                _ => 0.0,
            })
            .sum::<f32>()
    });
    let steps = wheel.trunc();
    *wheel -= steps;
    if steps == 0.0 {
        return false;
    }
    let alternate_scroll = parser.callbacks().alternate_scroll;
    let screen = parser.screen_mut();
    let count = steps.abs() as usize;
    if screen.mouse_protocol_mode() != vt100::MouseProtocolMode::None {
        let pointer = ui
            .input(|input| input.pointer.hover_pos())
            .unwrap_or(area.min);
        let (row, column) = cell_at(pointer, area, cell, size);
        let (row, column) = (row + 1, column + 1);
        let button = if steps > 0.0 { 64 } else { 65 };
        let report = if screen.mouse_protocol_encoding() == vt100::MouseProtocolEncoding::Sgr {
            format!("\x1b[<{button};{column};{row}M").into_bytes()
        } else {
            let [column, row] = [column, row].map(|value| (32 + value.min(223)) as u8);
            vec![0x1b, b'[', b'M', 32 + button, column, row]
        };
        session.write(report.repeat(count));
    } else if screen.alternate_screen() && alternate_scroll {
        let key = if steps > 0.0 {
            Key::ArrowUp
        } else {
            Key::ArrowDown
        };
        let arrow =
            key_bytes(key, Modifiers::NONE, screen.application_cursor()).unwrap_or_default();
        session.write(arrow.repeat(count));
    } else {
        let offset = screen.scrollback().saturating_add_signed(steps as isize);
        screen.set_scrollback(offset);
    }
    true
}

/// What a keyboard event does while the terminal has focus.
#[derive(Debug, PartialEq)]
enum Routed {
    /// The app keeps it.
    Keep,
    Send(Vec<u8>),
    RequestPaste,
    CopySelection,
}

fn route(
    event: &Event,
    keys: &mut Keys,
    application_cursor: bool,
    bracketed: bool,
    selecting: bool,
) -> Routed {
    let shortcut = |key: Key, modifiers: &Modifiers| {
        matches!(event, Event::Key { key: which, pressed: true, .. } if *which == key)
            && modifiers.command
            && modifiers.shift
    };
    match event {
        // Ctrl+Shift+A hides the tab. Releases stay too: egui tracks held keys.
        Event::Key {
            key: Key::A,
            modifiers,
            ..
        } if modifiers.command && modifiers.shift => Routed::Keep,
        Event::Key { pressed: false, .. } => Routed::Keep,
        Event::Key { modifiers, .. } if shortcut(Key::V, modifiers) => Routed::RequestPaste,
        Event::Key { modifiers, .. } if shortcut(Key::C, modifiers) => {
            if selecting {
                Routed::CopySelection
            } else {
                Routed::Send(Vec::new())
            }
        }
        // egui turns Ctrl+C into a copy: it copies a selection, else interrupts.
        Event::Copy | Event::Cut if selecting => Routed::CopySelection,
        // Ctrl+V with text pastes it; with an image the agent reads the clipboard itself.
        Event::Paste(text) => Routed::Send(pasted(text, bracketed)),
        Event::PasteImage(_) => Routed::Send(vec![0x16]),
        Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Ime(_) => {
            Routed::Send(keys.encode(event, application_cursor))
        }
        _ => Routed::Keep,
    }
}

/// Pasted text as a terminal sends it: lines end in CR, escape bytes are
/// dropped so a paste cannot end bracketed mode, bracketed when the agent asks.
fn pasted(text: &str, bracketed: bool) -> Vec<u8> {
    let body = text
        .replace("\r\n", "\r")
        .replace('\n', "\r")
        .replace('\x1b', "");
    if bracketed {
        format!("\x1b[200~{body}\x1b[201~").into_bytes()
    } else {
        body.into_bytes()
    }
}

/// Turns egui's keyboard events into what xterm sends.
#[derive(Default)]
struct Keys {
    /// Alt was held with a key whose text follows as the next event.
    alt: bool,
}

impl Keys {
    fn encode(&mut self, event: &Event, application_cursor: bool) -> Vec<u8> {
        match event {
            Event::Text(text) | Event::Ime(egui::ImeEvent::Commit(text)) => {
                let mut bytes = if std::mem::take(&mut self.alt) {
                    vec![0x1b]
                } else {
                    Vec::new()
                };
                bytes.extend_from_slice(text.as_bytes());
                bytes
            }
            // egui turns Ctrl+C and Ctrl+X into these.
            Event::Copy => {
                self.alt = false;
                vec![0x03]
            }
            Event::Cut => {
                self.alt = false;
                vec![0x18]
            }
            Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                self.alt = false;
                if let Some(bytes) = key_bytes(*key, *modifiers, application_cursor) {
                    return bytes;
                }
                self.alt = modifiers.alt && !modifiers.ctrl;
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

/// xterm's sequence for a special key, or the control byte for Ctrl+key.
fn key_bytes(key: Key, modifiers: Modifiers, application_cursor: bool) -> Option<Vec<u8>> {
    let parameter =
        1 + u8::from(modifiers.shift) + 2 * u8::from(modifiers.alt) + 4 * u8::from(modifiers.ctrl);
    let cursor = |end: char| {
        if parameter > 1 {
            format!("\x1b[1;{parameter}{end}")
        } else if application_cursor {
            format!("\x1bO{end}")
        } else {
            format!("\x1b[{end}")
        }
    };
    let function = |end: char| {
        if parameter > 1 {
            format!("\x1b[1;{parameter}{end}")
        } else {
            format!("\x1bO{end}")
        }
    };
    let tilde = |number: u8| {
        if parameter > 1 {
            format!("\x1b[{number};{parameter}~")
        } else {
            format!("\x1b[{number}~")
        }
    };
    let alt = |text: &str| {
        if modifiers.alt {
            format!("\x1b{text}")
        } else {
            text.to_owned()
        }
    };
    let sequence = match key {
        Key::ArrowUp => cursor('A'),
        Key::ArrowDown => cursor('B'),
        Key::ArrowRight => cursor('C'),
        Key::ArrowLeft => cursor('D'),
        Key::Home => cursor('H'),
        Key::End => cursor('F'),
        Key::Insert => tilde(2),
        Key::Delete => tilde(3),
        Key::PageUp => tilde(5),
        Key::PageDown => tilde(6),
        Key::F1 => function('P'),
        Key::F2 => function('Q'),
        Key::F3 => function('R'),
        Key::F4 => function('S'),
        Key::F5 => tilde(15),
        Key::F6 => tilde(17),
        Key::F7 => tilde(18),
        Key::F8 => tilde(19),
        Key::F9 => tilde(20),
        Key::F10 => tilde(21),
        Key::F11 => tilde(23),
        Key::F12 => tilde(24),
        Key::Enter => alt("\r"),
        Key::Tab if modifiers.shift => "\x1b[Z".to_owned(),
        Key::Tab => alt("\t"),
        Key::Backspace if modifiers.ctrl => alt("\x08"),
        Key::Backspace => alt("\x7f"),
        Key::Escape => alt("\x1b"),
        // Ctrl+Shift+letter belongs to the terminal itself, as in GNOME Terminal.
        _ if modifiers.ctrl && !modifiers.shift => alt(&char::from(control(key)?).to_string()),
        _ => return None,
    };
    Some(sequence.into_bytes())
}

/// The control byte Ctrl+key types: Ctrl+A is 1, Ctrl+[ is Escape.
fn control(key: Key) -> Option<u8> {
    match key.name().as_bytes() {
        [letter @ b'A'..=b'Z'] => Some(letter - b'@'),
        _ => match key {
            Key::Space => Some(0),
            Key::OpenBracket => Some(0x1b),
            Key::Backslash => Some(0x1c),
            Key::CloseBracket => Some(0x1d),
            Key::Slash => Some(0x1f),
            _ => None,
        },
    }
}

fn load(root: &Path) -> Option<Backend> {
    let path = rustidian::paths::state_file(root, "agent", "json")?;
    serde_json::from_slice::<Saved>(&std::fs::read(path).ok()?)
        .ok()?
        .backend
}

fn save(root: &Path, backend: Backend) -> Result<(), String> {
    let path = rustidian::paths::state_file(root, "agent", "json")
        .ok_or("Cannot find the state folder.")?;
    let parent = path.parent().ok_or("Cannot find the state folder.")?;
    std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let bytes = serde_json::to_vec(&Saved {
        backend: Some(backend),
    })
    .map_err(|error| error.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    file.write_all(&bytes).map_err(|error| error.to_string())?;
    file.persist(path).map_err(|error| error.to_string())?;
    Ok(())
}

/// The terminal's colours: the theme's text on the panel, and one fixed set of
/// the 16 ANSI colours per theme that stays legible on it.
struct Colors {
    foreground: Color32,
    background: Color32,
    ansi: [Color32; 16],
}

const DARK: [u32; 16] = [
    0x767e83, 0xef6b73, 0x8cc265, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xc8ccd0, 0x8f989d,
    0xff8a92, 0xa9dc84, 0xffd98c, 0x8cc8ff, 0xdc9cf0, 0x7fd6e0, 0xf4f4f4,
];
const LIGHT: [u32; 16] = [
    0x222a2b, 0xb3262e, 0x2c6a12, 0x755800, 0x1f5ac0, 0x8e2a8e, 0x0b6871, 0x56605f, 0x46504f,
    0xc4343c, 0x357a18, 0x856600, 0x2b67d0, 0xa0369e, 0x0f7680, 0x2e3738,
];

impl Colors {
    fn new(visuals: &egui::Visuals) -> Self {
        let ansi = if visuals.dark_mode { DARK } else { LIGHT };
        Self {
            foreground: visuals.text_color(),
            background: visuals.panel_fill,
            ansi: ansi.map(|value| {
                let [_, red, green, blue] = value.to_be_bytes();
                Color32::from_rgb(red, green, blue)
            }),
        }
    }

    fn resolve(&self, color: vt100::Color, default: Color32) -> Color32 {
        match color {
            vt100::Color::Default => default,
            vt100::Color::Rgb(red, green, blue) => Color32::from_rgb(red, green, blue),
            vt100::Color::Idx(index @ 0..=15) => self.ansi[usize::from(index)],
            // The 6×6×6 colour cube, then 24 greys.
            vt100::Color::Idx(index @ 16..=231) => {
                let level = |value: u8| if value == 0 { 0 } else { 55 + value * 40 };
                let index = index - 16;
                Color32::from_rgb(level(index / 36), level(index / 6 % 6), level(index % 6))
            }
            vt100::Color::Idx(index) => Color32::from_gray(8 + (index - 232) * 10),
        }
    }
}

/// WCAG's contrast ratio, from 1 (none) to 21 (black on white).
fn contrast(first: Color32, second: Color32) -> f32 {
    let luminance = |color: Color32| {
        let channel = |value: u8| {
            let value = f32::from(value) / 255.0;
            if value <= 0.039_28 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    };
    let (first, second) = (luminance(first), luminance(second));
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

fn rgb(color: Color32) -> [u8; 3] {
    [color.r(), color.g(), color.b()]
}

#[derive(PartialEq)]
struct Style {
    foreground: Color32,
    background: Color32,
    bold: bool,
    italic: bool,
    underline: bool,
}

impl Style {
    fn of(cell: &vt100::Cell, colors: &Colors) -> Self {
        let mut foreground = colors.resolve(cell.fgcolor(), colors.foreground);
        let mut background = colors.resolve(cell.bgcolor(), colors.background);
        if cell.inverse() {
            std::mem::swap(&mut foreground, &mut background);
        }
        // One palette cannot suit every pair (black on white is dark grey on
        // grey in the light theme): on a coloured cell, text that would be
        // hard to read takes the theme's text or panel colour instead.
        if background != colors.background && contrast(foreground, background) < 3.0 {
            foreground = if contrast(colors.foreground, background)
                >= contrast(colors.background, background)
            {
                colors.foreground
            } else {
                colors.background
            };
        }
        if cell.dim() {
            foreground = foreground.gamma_multiply(0.6);
        }
        Self {
            foreground,
            background,
            bold: cell.bold(),
            italic: cell.italic(),
            underline: cell.underline(),
        }
    }
}

/// Strong right-to-left letters: Hebrew and Arabic, Persian included.
fn right_to_left(text: &str) -> bool {
    text.chars().next().is_some_and(|letter| {
        matches!(letter, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
    })
}

/// The cells from `col` drawn as one text, in `style`: right-to-left words
/// (shaped and ordered together), a stretch of plain ASCII cells, or one other
/// character on its own cell so the grid stays aligned. Returns the column
/// after the run, its text and whether it runs right to left.
fn run(
    screen: &vt100::Screen,
    row: u16,
    col: u16,
    style: &Style,
    colors: &Colors,
) -> (u16, String, bool) {
    let contents = |cell: &vt100::Cell| {
        if cell.has_contents() {
            cell.contents().to_owned()
        } else {
            " ".to_owned()
        }
    };
    let alike = |cell: &vt100::Cell| !cell.is_wide() && Style::of(cell, colors) == *style;
    let Some(first) = screen.cell(row, col) else {
        return (col + 1, String::new(), false);
    };
    if right_to_left(first.contents()) {
        // Spaces between right-to-left words stay in the run; trailing ones do not.
        let (mut end, mut last) = (col + 1, col);
        while let Some(next) = screen.cell(row, end).filter(|next| alike(next)) {
            if right_to_left(next.contents()) {
                last = end;
            } else if next.has_contents() && next.contents() != " " {
                break;
            }
            end += 1;
        }
        let text = (col..=last)
            .filter_map(|at| screen.cell(row, at).map(contents))
            .collect();
        return (last + 1, text, true);
    }
    if first.is_wide() || !first.contents().is_ascii() {
        return (
            col + 1 + u16::from(first.is_wide()),
            substitute(&contents(first)),
            false,
        );
    }
    let mut end = col;
    let mut text = String::new();
    while let Some(next) = screen
        .cell(row, end)
        .filter(|next| alike(next) && next.contents().is_ascii())
    {
        text.push_str(&contents(next));
        end += 1;
    }
    (end.max(col + 1), text, false)
}

/// Claude's tool-output corner ⎿ is missing from the fonts and its bullet ⏺
/// would come from the colour emoji font, losing its status colour: draw the
/// box-drawing corner and the circle they look like.
fn substitute(text: &str) -> String {
    text.replace('\u{23BF}', "\u{2514}")
        .replace('\u{23FA}', "\u{25CF}")
}

/// The dots, as (column, row) of a 2×4 grid, of a braille pattern: most
/// agents' spinners, and no bundled font has them.
fn braille(text: &str) -> Option<Vec<(f32, f32)>> {
    let mut letters = text.chars();
    let (Some(letter), None) = (letters.next(), letters.next()) else {
        return None;
    };
    let bits = u32::from(letter)
        .checked_sub(0x2800)
        .filter(|bits| *bits < 0x100)?;
    // Dots 1-3 and 7 run down the left column, 4-6 and 8 down the right.
    const DOTS: [(f32, f32); 8] = [
        (0.0, 0.0),
        (0.0, 1.0),
        (0.0, 2.0),
        (1.0, 0.0),
        (1.0, 1.0),
        (1.0, 2.0),
        (0.0, 3.0),
        (1.0, 3.0),
    ];
    Some(
        DOTS.into_iter()
            .enumerate()
            .filter(|(bit, _)| bits & (1 << bit) != 0)
            .map(|(_, dot)| dot)
            .collect(),
    )
}

/// Draw the visible rows and the cursor.
fn paint(
    painter: &egui::Painter,
    origin: egui::Pos2,
    cell: Vec2,
    font: &FontId,
    screen: &vt100::Screen,
    colors: &Colors,
    focused: bool,
) {
    let pixels = painter.pixels_per_point();
    let (rows, cols) = screen.size();
    let at = |row: u16, col: u16, width: u16| {
        Rect::from_min_size(
            origin + egui::vec2(f32::from(col) * cell.x, f32::from(row) * cell.y),
            egui::vec2(f32::from(width) * cell.x, cell.y),
        )
    };
    for row in 0..rows {
        let mut col = 0;
        while col < cols {
            let Some(first) = screen.cell(row, col) else {
                break;
            };
            if first.is_wide_continuation() {
                col += 1;
                continue;
            }
            let style = Style::of(first, colors);
            let (end, text, right_to_left) = run(screen, row, col, &style, colors);
            let rect = at(row, col, end - col);
            if style.background != colors.background {
                painter.rect_filled(rect.round_to_pixels(pixels), 0, style.background);
            }
            if let Some(dots) = braille(&text) {
                for (column, row) in dots {
                    let center = rect.min
                        + egui::vec2(
                            rect.width() * (0.3 + 0.4 * column),
                            rect.height() * (0.2 + 0.2 * row),
                        );
                    painter.circle_filled(center, (rect.width() * 0.13).max(0.8), style.foreground);
                }
            } else if !text.trim().is_empty() || style.underline {
                let galley = painter.layout_job(LayoutJob::single_section(
                    text,
                    TextFormat {
                        font_id: font.clone(),
                        color: style.foreground,
                        italics: style.italic,
                        underline: if style.underline {
                            Stroke::new(1.0, style.foreground)
                        } else {
                            Stroke::NONE
                        },
                        ..Default::default()
                    },
                ));
                // Right-to-left words keep to their cells, from the right.
                let (target, position) = if right_to_left {
                    (
                        painter.with_clip_rect(rect),
                        egui::pos2(rect.right() - galley.size().x, rect.top()),
                    )
                } else {
                    (painter.clone(), rect.min)
                };
                if style.bold {
                    // No bold monospace face ships with the app: overstrike by a pixel.
                    target.galley(
                        position + egui::vec2(1.0 / pixels, 0.0),
                        galley.clone(),
                        style.foreground,
                    );
                }
                target.galley(position, galley, style.foreground);
            }
            col = end;
        }
    }
    if screen.scrollback() > 0 || screen.hide_cursor() {
        return;
    }
    let (row, col) = screen.cursor_position();
    if row >= rows || col >= cols {
        return;
    }
    let rect = at(row, col, 1).round_to_pixels(pixels);
    if focused {
        painter.rect_filled(rect, 0, colors.foreground);
        if let Some(under) = screen.cell(row, col).filter(|under| under.has_contents()) {
            painter.text(
                rect.min,
                Align2::LEFT_TOP,
                under.contents(),
                font.clone(),
                colors.background,
            );
        }
    } else {
        painter.rect_stroke(
            rect,
            0,
            Stroke::new(1.0, colors.foreground),
            StrokeKind::Inside,
        );
    }
}

/// Record the open note for the agent (called where the note is drawn, each frame).
pub fn note_context(
    ctx: &egui::Context,
    root: &Path,
    path: &Path,
    text: &str,
    cursor: Option<egui::text::CCursorRange>,
) {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let mut body = format!(
        "# Open in Rustidian\n\nnote: {}\npath: {}\n",
        relative.display(),
        path.display()
    );
    if let Some(range) = cursor {
        let (start, end) = {
            let (a, b) = (range.primary.index.0, range.secondary.index.0);
            (a.min(b), a.max(b))
        };
        let line = text.chars().take(start).filter(|c| *c == '\n').count() + 1;
        body.push_str(&format!("cursor line: {line}\n"));
        if end > start {
            let selected: String = text
                .chars()
                .skip(start)
                .take((end - start).min(4000))
                .collect();
            body.push_str(&format!("\n## Selected text\n\n{selected}\n"));
        }
    }
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique("agent-note-context"), body));
}

/// Write the recorded context when it changed, atomically, so the agent never reads half a file.
pub fn write_note_context(ctx: &egui::Context, root: &Path) {
    let id = egui::Id::unique("agent-note-context");
    let written = id.with("written");
    let (current, last): (Option<String>, Option<String>) =
        ctx.data(|data| (data.get_temp(id), data.get_temp(written)));
    let Some(current) = current else { return };
    if last.as_deref() == Some(current.as_str()) {
        return;
    }
    let file = rustidian::terminal::context_file(root);
    let saved = file
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| {
            let temporary = file.with_extension("md.tmp");
            std::fs::write(&temporary, &current)?;
            std::fs::rename(&temporary, &file)
        });
    if saved.is_ok() {
        ctx.data_mut(|data| data.insert_temp(written, current));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn typed(events: &[Event], application_cursor: bool) -> Vec<u8> {
        let mut keys = Keys::default();
        events
            .iter()
            .flat_map(|event| keys.encode(event, application_cursor))
            .collect()
    }

    #[test]
    fn keys_reach_the_agent_as_xterm_sends_them() {
        let none = Modifiers::NONE;
        let text = |value: &str| Event::Text(value.to_owned());
        // egui sends a key event, then the text it typed.
        assert_eq!(
            typed(
                &[key(Key::H, none), text("h"), key(Key::I, none), text("i")],
                false
            ),
            b"hi"
        );
        assert_eq!(typed(&[key(Key::Enter, none)], false), b"\r");
        assert_eq!(typed(&[key(Key::Escape, none)], false), b"\x1b");
        assert_eq!(typed(&[key(Key::Backspace, none)], false), b"\x7f");
        assert_eq!(typed(&[key(Key::Tab, Modifiers::SHIFT)], false), b"\x1b[Z");
        for (arrow, end) in [
            (Key::ArrowUp, 'A'),
            (Key::ArrowDown, 'B'),
            (Key::ArrowRight, 'C'),
            (Key::ArrowLeft, 'D'),
        ] {
            assert_eq!(
                typed(&[key(arrow, none)], false),
                format!("\x1b[{end}").as_bytes()
            );
            assert_eq!(
                typed(&[key(arrow, none)], true),
                format!("\x1bO{end}").as_bytes()
            );
        }
        assert_eq!(
            typed(&[key(Key::ArrowLeft, Modifiers::CTRL)], true),
            b"\x1b[1;5D"
        );
        assert_eq!(typed(&[key(Key::Delete, none)], false), b"\x1b[3~");
        assert_eq!(typed(&[key(Key::PageUp, none)], false), b"\x1b[5~");
        // egui turns Ctrl+C into a copy event.
        assert_eq!(typed(&[Event::Copy], false), b"\x03");
        assert_eq!(typed(&[key(Key::A, Modifiers::CTRL)], false), b"\x01");
        assert_eq!(typed(&[key(Key::D, Modifiers::CTRL)], false), b"\x04");
        assert_eq!(
            typed(&[key(Key::X, Modifiers::ALT), text("x")], false),
            b"\x1bx"
        );
        assert_eq!(
            typed(&[key(Key::B, Modifiers::ALT | Modifiers::CTRL)], false),
            b"\x1b\x02"
        );
        assert_eq!(typed(&[text("سلام")], false), "سلام".as_bytes());
        // Ctrl+Shift+letter is the terminal's own, as in GNOME Terminal.
        assert_eq!(
            typed(&[key(Key::C, Modifiers::CTRL | Modifiers::SHIFT)], false),
            b""
        );
    }

    #[test]
    fn the_terminal_takes_every_key_but_the_tab_toggle() {
        let mut keys = Keys::default();
        let mut routed = |event: Event, selecting| route(&event, &mut keys, false, true, selecting);
        // On Linux egui sets both for the Ctrl key.
        let command = Modifiers::CTRL | Modifiers::COMMAND;
        assert_eq!(
            routed(key(Key::A, command | Modifiers::SHIFT), false),
            Routed::Keep
        );
        // Ctrl+Q reaches the agent; it does not quit the app.
        assert_eq!(
            routed(key(Key::Q, command), false),
            Routed::Send(vec![0x11])
        );
        assert_eq!(
            routed(key(Key::W, command), false),
            Routed::Send(vec![0x17])
        );
        let release = Event::Key {
            key: Key::W,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: command,
        };
        assert_eq!(routed(release, false), Routed::Keep);
        assert_eq!(routed(Event::PointerMoved(Pos2::ZERO), false), Routed::Keep);
        assert_eq!(
            routed(key(Key::V, command | Modifiers::SHIFT), false),
            Routed::RequestPaste
        );
        // Text on the clipboard is pasted, bracketed when the agent asks; an image is Ctrl+V.
        assert_eq!(
            routed(Event::Paste("a\nb".into()), false),
            Routed::Send(b"\x1b[200~a\rb\x1b[201~".to_vec())
        );
        let image = Arc::new(egui::ColorImage::filled([1, 1], Color32::BLACK));
        assert_eq!(
            routed(Event::PasteImage(image), false),
            Routed::Send(vec![0x16])
        );
        // Ctrl+C copies a selection, else interrupts; Ctrl+Shift+C only copies.
        assert_eq!(routed(Event::Copy, false), Routed::Send(vec![0x03]));
        assert_eq!(routed(Event::Copy, true), Routed::CopySelection);
        assert_eq!(
            routed(key(Key::C, command | Modifiers::SHIFT), true),
            Routed::CopySelection
        );
        assert_eq!(
            routed(key(Key::C, command | Modifiers::SHIFT), false),
            Routed::Send(Vec::new())
        );
    }

    #[test]
    fn chat_keys_add_shift_so_the_agents_own_ctrl_t_and_ctrl_w_still_reach_it() {
        let command = Modifiers::CTRL | Modifiers::COMMAND;
        let shift = command | Modifiers::SHIFT;
        assert_eq!(chat_key(&key(Key::T, shift)), Some(ChatKey::New));
        assert_eq!(chat_key(&key(Key::W, shift)), Some(ChatKey::Close));
        assert_eq!(chat_key(&key(Key::Tab, command)), Some(ChatKey::Next));
        assert_eq!(chat_key(&key(Key::Tab, shift)), Some(ChatKey::Previous));
        assert_eq!(chat_key(&key(Key::T, command)), None);
        assert_eq!(chat_key(&key(Key::W, command)), None);
        assert_eq!(chat_key(&key(Key::Tab, Modifiers::NONE)), None);
    }

    #[test]
    fn a_tab_restored_at_launch_leaves_the_keys_with_the_editor() {
        let mut panel = Panel::default();
        panel.open(Path::new("/nonexistent/rustidian-test-vault"));
        assert_eq!(panel.chats.len(), 1);
        assert!(panel.chats[0].start && !panel.focus);
    }

    #[test]
    fn chats_open_close_and_cycle_in_order() {
        let mut panel = Panel::default();
        panel.new_chat();
        panel.new_chat();
        panel.new_chat();
        let numbers = |panel: &Panel| panel.chats.iter().map(|c| c.number).collect::<Vec<_>>();
        assert_eq!((numbers(&panel), panel.active), (vec![1, 2, 3], 2));
        panel.apply(ChatKey::Next);
        assert_eq!(panel.active, 0);
        panel.apply(ChatKey::Previous);
        assert_eq!(panel.active, 2);
        // Closing a chat before the shown one keeps the same chat on screen.
        panel.active = 1;
        panel.close_chat(0);
        assert_eq!((numbers(&panel), panel.active), (vec![2, 3], 0));
        // Closing the shown last chat shows the one before it.
        panel.active = 1;
        panel.apply(ChatKey::Close);
        assert_eq!((numbers(&panel), panel.active), (vec![2], 0));
        // Closing the only chat leaves a fresh one, numbered on.
        panel.apply(ChatKey::Close);
        assert_eq!((numbers(&panel), panel.active), (vec![4], 0));
        assert!(panel.chats[0].start);
    }

    #[test]
    fn history_reuses_only_an_untouched_chat_and_never_replaces_a_conversation() {
        let mut panel = Panel::default();
        panel.new_chat();
        panel.history_chat();
        assert_eq!(panel.chats.len(), 1);
        assert_eq!(panel.chats[0].number, 1);
        assert_eq!(panel.chats[0].launch, Launch::Resume);
        assert!(panel.chats[0].start);

        // Opening history again while the picker is still unused does not pile up chats.
        panel.chats[0].start = false;
        panel.history_chat();
        assert_eq!(panel.chats.len(), 1);
        assert!(!panel.chats[0].start);

        // Once input has reached a fresh agent, history opens beside it instead
        // of replacing its conversation.
        let mut panel = Panel::default();
        panel.new_chat();
        panel.chats[0].used = true;
        panel.history_chat();
        assert_eq!(panel.chats.len(), 2);
        assert_eq!(panel.active, 1);
        assert_eq!(panel.chats[0].launch, Launch::New);
        assert_eq!(panel.chats[1].launch, Launch::Resume);
        assert!(panel.chats[1].start);
    }

    #[test]
    fn chats_with_the_same_name_take_their_numbers() {
        let names = chat_names(&[
            (1, "Elpis".into()),
            (2, "Fix the build".into()),
            (3, "Elpis".into()),
        ]);
        assert_eq!(names, ["Elpis 1", "Fix the build", "Elpis 3"]);
        assert_eq!(
            short("A very long chat title for a tab"),
            "A very long chat titl…"
        );
    }

    #[test]
    fn rename_starts_with_the_displayed_name_and_keeps_unchanged_names_dynamic() {
        let mut panel = Panel {
            installed: vec![(Backend::Elpis, PathBuf::from("elpis"))],
            chats: vec![
                Chat::new(1, Some(Backend::Elpis)),
                Chat::new(2, Some(Backend::Elpis)),
            ],
            active: 1,
            ..Default::default()
        };
        let begin = |panel: &mut Panel| {
            let value = panel.displayed_chat_names()[1].clone();
            panel.begin_rename(1, value);
        };
        assert_eq!(panel.displayed_chat_names(), ["Elpis 1", "Elpis 2"]);
        begin(&mut panel);
        let rename = panel.rename.take().unwrap();
        assert_eq!(rename.value, "Elpis 2");
        panel.accept_rename(rename);
        assert!(panel.chats[1].name.is_none());
        assert_eq!(panel.displayed_chat_names(), ["Elpis 1", "Elpis 2"]);

        begin(&mut panel);
        let mut rename = panel.rename.take().unwrap();
        rename.value.push_str(" notes");
        panel.accept_rename(rename);
        assert_eq!(panel.chats[1].name.as_deref(), Some("Elpis 2 notes"));
        begin(&mut panel);
        let rename = panel.rename.take().unwrap();
        assert_eq!(rename.value, "Elpis 2 notes");
        // Cancel drops the pending edit without changing the saved name.
        assert_eq!(panel.chats[1].name.as_deref(), Some("Elpis 2 notes"));
        begin(&mut panel);
        let mut rename = panel.rename.take().unwrap();
        rename.value.clear();
        panel.accept_rename(rename);
        assert!(panel.chats[1].name.is_none());
        assert_eq!(panel.displayed_chat_names(), ["Elpis 1", "Elpis 2"]);
    }

    #[test]
    fn an_agents_title_names_its_chat_without_its_spinner() {
        let mut parser = terminal::Parser::new_with_callbacks(2, 20, 0, Default::default());
        parser.process("\x1b]0;✳ Summarise the note\x07".as_bytes());
        assert_eq!(parser.callbacks().title, "✳ Summarise the note");
        assert_eq!(clean_title(&parser.callbacks().title), "Summarise the note");
        assert_eq!(clean_title("⠋ Working"), "Working");
        assert_eq!(clean_title("  "), "");
    }

    #[test]
    fn pastes_end_lines_in_cr_and_cannot_close_bracketed_mode() {
        assert_eq!(pasted("one\ntwo\r\n", false), b"one\rtwo\r");
        assert_eq!(pasted("a\x1b[201~b", true), b"\x1b[200~a[201~b\x1b[201~");
    }

    #[test]
    fn a_selection_copies_its_cells_in_reading_order() {
        let mut parser = vt100::Parser::new(3, 10, 0);
        parser.process(b"first\r\nsecond\r\nthird");
        // Dragged backwards, from "ird" up into "cond".
        let selection = Selection {
            anchor: (2, 2),
            end: (1, 2),
        };
        assert_eq!(selection.text(parser.screen()), "cond\nthi");
        assert!(selection.contains(1, 5) && selection.contains(2, 2));
        assert!(!selection.contains(2, 3) && !selection.contains(1, 1));
    }

    #[test]
    fn right_to_left_words_are_drawn_as_one_text() {
        let mut parser = vt100::Parser::new(1, 20, 0);
        parser.process("ab سلام دنیا cd".as_bytes());
        let colors = Colors::new(&egui::Visuals::dark());
        let screen = parser.screen();
        let at = |col| {
            run(
                screen,
                0,
                col,
                &Style::of(screen.cell(0, col).unwrap(), &colors),
                &colors,
            )
        };
        assert_eq!(at(0), (3, "ab ".to_owned(), false));
        assert_eq!(at(3), (12, "سلام دنیا".to_owned(), true));
        let (end, text, right_to_left) = at(12);
        assert_eq!((end, text.trim_end(), right_to_left), (20, " cd", false));
    }

    #[test]
    fn glyphs_missing_from_the_fonts_take_their_look_alikes() {
        assert_eq!(substitute("  ⎿  Read 3 files"), "  └  Read 3 files");
        assert_eq!(substitute("⏺ Done"), "● Done");
    }

    #[test]
    fn braille_spinners_draw_as_dots() {
        // ⠋ is dots 1, 2 and 4.
        assert_eq!(braille("⠋"), Some(vec![(0.0, 0.0), (0.0, 1.0), (1.0, 0.0)]));
        assert_eq!(braille("⠀"), Some(Vec::new()));
        assert_eq!(braille("a"), None);
        assert_eq!(braille("⠋⠙"), None);
    }

    #[test]
    fn every_ansi_colour_stays_legible_on_the_panel_in_both_themes() {
        use crate::theme::palette::Palette;
        let ctx = egui::Context::default();
        crate::theme::apply_appearance(&ctx, crate::theme::Appearance::System);
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let visuals = ctx.style_of(theme).visuals.clone();
            let colors = Colors::new(&visuals);
            let dark = theme == egui::Theme::Dark;
            let panels = [
                visuals.panel_fill,
                Palette::LoveSpace.side(dark),
                Palette::ElpisGold.side(dark),
                Palette::Signature.side(dark),
                Palette::Kanagawa.side(dark),
                Palette::MidnightIce.side(dark),
                Palette::Forest.side(dark),
            ];
            for panel in panels {
                for (index, color) in colors.ansi.iter().enumerate() {
                    let ratio = contrast(*color, panel);
                    assert!(ratio >= 4.0, "colour {index} on {panel:?}: {ratio}");
                }
            }
            assert_eq!(colors.background, visuals.panel_fill);
            assert_eq!(colors.foreground, visuals.text_color());
        }
    }

    #[test]
    fn text_on_a_coloured_cell_stays_legible_in_both_themes() {
        let ctx = egui::Context::default();
        crate::theme::apply_appearance(&ctx, crate::theme::Appearance::System);
        let mut parser = vt100::Parser::new(1, 20, 0);
        parser.process(b"\x1b[30;47mB\x1b[0;47mW\x1b[0;31mR");
        let screen = parser.screen();
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let colors = Colors::new(&ctx.style_of(theme).visuals);
            for col in [0, 1] {
                let style = Style::of(screen.cell(0, col).unwrap(), &colors);
                let ratio = contrast(style.foreground, style.background);
                assert!(ratio >= 3.0, "{theme:?} column {col}: {ratio}");
            }
            // Legible text keeps its own colour.
            let red = Style::of(screen.cell(0, 2).unwrap(), &colors);
            assert_eq!(red.foreground, colors.ansi[1]);
        }
    }

    #[test]
    fn indexed_colours_follow_xterms_cube_and_greys() {
        let colors = Colors::new(&egui::Visuals::dark());
        assert_eq!(
            colors.resolve(vt100::Color::Idx(196), Color32::BLACK),
            Color32::from_rgb(255, 0, 0)
        );
        assert_eq!(
            colors.resolve(vt100::Color::Idx(244), Color32::BLACK),
            Color32::from_gray(128)
        );
        assert_eq!(
            colors.resolve(vt100::Color::Default, Color32::BLUE),
            Color32::BLUE
        );
    }

    #[test]
    fn an_exit_names_its_code_or_signal() {
        assert_eq!(describe(&ExitStatus::with_exit_code(0)), "Exited (code 0)");
        assert_eq!(
            describe(&ExitStatus::with_signal("Killed")),
            "Exited (Killed)"
        );
    }

    #[test]
    fn a_vaults_agent_choice_survives_old_conversation_files() {
        let old = br#"{"thread_id":"t","messages":[],"access":"full","model":"gpt"}"#;
        assert_eq!(serde_json::from_slice::<Saved>(old).unwrap().backend, None);
        let saved = serde_json::to_vec(&Saved {
            backend: Some(Backend::Codex),
        })
        .unwrap();
        assert_eq!(saved, br#"{"backend":"codex"}"#);
        assert!(serde_json::from_slice::<Saved>(br#"{"backend":"gemini"}"#).is_err());
    }
}
