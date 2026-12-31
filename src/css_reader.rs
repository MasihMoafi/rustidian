//! Optional stylesheet-backed Reading view. The editor remains native, and
//! no renderer starts before an explicit choice in Appearance.
mod document;
mod engine;

use crate::{theme, ui_probe};
use eframe::egui::{self, Key};
use rustidian::tab::Tab;
use serde::Deserialize;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    time::{Duration, Instant},
};

#[derive(Default, Clone, Copy, PartialEq, serde::Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Options {
    pub enabled: bool,
    pub reduce_motion: bool,
}

impl Options {
    pub fn read(ctx: &egui::Context) -> Self {
        theme::preferences::read(ctx, "css-reader", Self::default())
    }
    pub fn save(self, ctx: &egui::Context) -> std::io::Result<()> {
        theme::preferences::write(ctx, "css-reader", self)
    }
}

struct Page {
    title: String,
    source: String,
    css: String,
    colors: theme::custom::Colors,
    syntax: theme::custom::SyntaxColors,
    size: [u32; 2],
    scale: f32,
    scroll: f32,
    font_size: u8,
    inline_title: bool,
    dark: bool,
    reduce: bool,
    probe: bool,
}

enum Input {
    Move(f32, f32, bool),
    Press(f32, f32),
    Release(f32, f32),
    Scroll(f32, f32, f32, f32),
    Key(&'static str, bool),
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Task(usize),
    Link(String),
}

#[derive(Deserialize, Default)]
struct Meta {
    animated: bool,
    pointer: bool,
    scroll: f32,
    action: Option<Action>,
    copied: Option<String>,
    controls: std::collections::BTreeMap<String, [f32; 4]>,
}

struct Frame {
    pixels: egui::ColorImage,
    meta: Meta,
}

struct Request {
    key: u64,
    page: Option<Page>,
    events: Vec<Input>,
}

struct Worker {
    send: SyncSender<Request>,
    receive: Receiver<Result<(u64, Frame), String>>,
    thread: std::thread::JoinHandle<()>,
}

impl Worker {
    fn new(ctx: egui::Context) -> Self {
        let (send, input) = mpsc::sync_channel::<Request>(1);
        let (output, receive) = mpsc::sync_channel(1);
        let thread = std::thread::spawn(move || {
            let paint = || -> Result<(), String> {
                let mut engine = engine::Engine::start()?;
                while let Ok(request) = input.recv() {
                    if let Some(page) = request.page {
                        engine.load(page)?;
                    }
                    for event in request.events {
                        engine.input(event)?;
                    }
                    if output.send(Ok((request.key, engine.paint()?))).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
                Ok(())
            };
            if let Err(message) = paint() {
                let _ = output.send(Err(message));
                ctx.request_repaint();
            }
        });
        Self {
            send,
            receive,
            thread,
        }
    }
}

#[derive(Default)]
pub(crate) struct Reader {
    worker: Option<Worker>,
    closing: Vec<std::thread::JoinHandle<()>>,
    key: Option<u64>,
    texture: Option<egui::TextureHandle>,
    meta: Meta,
    error: Option<String>,
    pending: Vec<Input>,
    pressed: bool,
    busy: bool,
    refresh: Option<Instant>,
    followup: bool,
}

impl Reader {
    pub fn stop(&mut self) {
        if self.worker.is_some() || self.error.is_some() {
            let mut closing = std::mem::take(&mut self.closing);
            closing.retain(|worker| !worker.is_finished());
            if let Some(worker) = self.worker.take() {
                closing.push(worker.thread);
            }
            *self = Self {
                closing,
                ..Self::default()
            };
        }
    }

    pub fn shutdown(&mut self) {
        self.stop();
        for worker in self.closing.drain(..) {
            let _ = worker.join();
        }
    }

    fn input(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let origin = response.rect.min;
        if response.hovered() && self.meta.pointer {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let hovered = response.hovered();
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if let Some(pos) = pointer
            && (hovered || self.pressed)
        {
            let p = pos - origin;
            let (moved, press, release, scroll) = ui.input(|i| {
                (
                    i.pointer.delta() != egui::Vec2::ZERO,
                    i.pointer.primary_pressed(),
                    i.pointer.primary_released(),
                    i.smooth_scroll_delta(),
                )
            });
            if moved {
                self.pending.push(Input::Move(p.x, p.y, self.pressed));
            }
            if press && hovered {
                self.pressed = true;
                self.pending.push(Input::Press(p.x, p.y));
            }
            if release && self.pressed {
                self.pressed = false;
                self.pending.push(Input::Release(p.x, p.y));
            }
            if scroll != egui::Vec2::ZERO {
                self.pending
                    .push(Input::Scroll(p.x, p.y, -scroll.x, -scroll.y));
            }
        }
        if !ui.ctx().egui_wants_keyboard_input() && ui.is_enabled() {
            ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::COMMAND, Key::A) {
                    self.pending.push(Input::Key("SelectAll", false));
                }
                if i.events.iter().any(|e| matches!(e, egui::Event::Copy)) {
                    self.pending.push(Input::Key("Copy", false));
                }
                let shift = i.modifiers.shift;
                let modifiers = if shift {
                    egui::Modifiers::SHIFT
                } else {
                    egui::Modifiers::NONE
                };
                for (key, name) in [
                    (Key::Tab, "Tab"),
                    (Key::Enter, "Enter"),
                    (Key::Space, "Space"),
                    (Key::ArrowDown, "ArrowDown"),
                    (Key::ArrowUp, "ArrowUp"),
                    (Key::Home, "Home"),
                    (Key::End, "End"),
                    (Key::PageUp, "PageUp"),
                    (Key::PageDown, "PageDown"),
                ] {
                    if i.consume_key(modifiers, key) {
                        self.pending.push(Input::Key(name, shift));
                    }
                }
            });
        }
    }

    /// Return None to use native Reading view, or Some with an optional link.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        tab: &mut Tab,
        inline_title: bool,
        font_size: u8,
        blocked: bool,
    ) -> Option<Option<String>> {
        let options = Options::read(ui.ctx());
        if !options.enabled
            || !rustidian::vault::is_markdown(&tab.document.path)
            || tab.document.text.len() > 2 * 1024 * 1024
        {
            self.stop();
            return None;
        }
        if let Some(error) = self.error.clone() {
            ui.horizontal_wrapped(|ui| {
                ui.weak(error);
                if ui.button("Retry CSS reader").clicked() {
                    self.stop();
                }
            });
            return None;
        }
        let rect = ui.available_rect_before_wrap();
        if !rect.is_positive() {
            return None;
        }
        let size = [
            rect.width().round().clamp(1., 4096.) as u32,
            rect.height().round().clamp(1., 4096.) as u32,
        ];
        let scale = ui
            .ctx()
            .pixels_per_point()
            .min(2.)
            .min((5_000_000.0 / (size[0] * size[1]) as f32).sqrt());
        let dark = ui.visuals().dark_mode;
        let mut hash = DefaultHasher::new();
        (
            tab.id(),
            &tab.document.path,
            &tab.document.text,
            inline_title,
            font_size,
            options.reduce_motion,
            size,
            scale.to_bits(),
            dark,
            theme::custom::revision(ui.ctx()),
        )
            .hash(&mut hash);
        let key = hash.finish();
        let changed = self.key != Some(key);
        if changed {
            self.texture = None;
            self.pending.clear();
            self.pressed = false;
        }
        if self.worker.is_none() {
            self.worker = Some(Worker::new(ui.ctx().clone()));
        }
        let mut target = None;
        match self.worker.as_ref()?.receive.try_recv() {
            Ok(Ok((revision, mut frame))) => {
                self.busy = false;
                if key == revision {
                    if let Some(texture) = self.texture.as_mut() {
                        texture.set(frame.pixels, egui::TextureOptions::LINEAR);
                    } else {
                        self.texture = Some(ui.ctx().load_texture(
                            "css-note",
                            frame.pixels,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                    tab.scroll_y = frame.meta.scroll;
                    if !blocked {
                        if let Some(text) = frame.meta.copied.take()
                            && !text.is_empty()
                        {
                            ui.ctx().copy_text(text);
                        }
                        match frame.meta.action.take() {
                            Some(Action::Task(index))
                                if rustidian::editor::toggle_task(
                                    &mut tab.document.text,
                                    index,
                                ) =>
                            {
                                tab.edited();
                                ui.ctx().request_repaint();
                            }
                            Some(Action::Link(link)) => target = Some(link),
                            _ => {}
                        }
                    }
                    self.meta = frame.meta;
                    self.refresh = (self.meta.animated || self.followup)
                        .then(|| Instant::now() + Duration::from_millis(32));
                    self.followup = false;
                }
            }
            Err(TryRecvError::Empty) => {}
            failure => {
                self.error = Some(match failure {
                    Ok(Err(message)) => message,
                    _ => "CSS reader closed. Using the native view.".to_owned(),
                });
                if let Some(worker) = self.worker.take() {
                    self.closing.push(worker.thread);
                }
                ui.ctx().request_repaint();
                return None;
            }
        }
        let response = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        if let Some(texture) = &self.texture {
            ui.painter().image(
                texture.id(),
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                egui::Color32::WHITE,
            );
            ui_probe::record(ui.ctx(), "css-reader", rect);
            for (name, [l, t, r, b]) in &self.meta.controls {
                let bounds = egui::Rect::from_min_max(
                    rect.min + egui::vec2(*l, *t),
                    rect.min + egui::vec2(*r, *b),
                );
                ui_probe::record(
                    ui.ctx(),
                    format!("css-reader:{name}"),
                    bounds.intersect(rect),
                );
            }
            if !blocked && self.pending.len() < 128 {
                self.input(ui, &response);
            }
        } else {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Loading styled note…",
                egui::FontId::proportional(14.),
                ui.visuals().text_color(),
            );
        }
        let due = self.refresh.is_some_and(|time| time <= Instant::now());
        if !self.busy && (changed || due || !self.pending.is_empty()) {
            let page = changed.then(|| Page {
                title: tab.document.title(),
                source: tab.document.text.clone(),
                css: theme::custom::css_text(),
                colors: theme::custom::current(ui.ctx()).colors(dark),
                syntax: theme::custom::current(ui.ctx()).roles(dark).syntax,
                inline_title,
                dark,
                size,
                scale,
                scroll: tab.restore_scroll.take().unwrap_or(tab.scroll_y),
                font_size,
                reduce: options.reduce_motion,
                probe: ui_probe::enabled(),
            });
            self.followup = changed || !self.pending.is_empty();
            let request = Request {
                key,
                page,
                events: std::mem::take(&mut self.pending),
            };
            if self.worker.as_ref()?.send.try_send(request).is_ok() {
                self.busy = true;
                self.key = Some(key);
                self.refresh = None;
            } else {
                ui.ctx().request_repaint();
            }
        } else if let Some(time) = self.refresh
            && !self.busy
        {
            ui.ctx()
                .request_repaint_after(time.saturating_duration_since(Instant::now()));
        }
        Some(target)
    }
}
