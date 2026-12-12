//! Host controls and text decorations for the installed read-aloud service.
use crate::read_aloud_service::{FloatingConfig, Status};
use crate::read_aloud_wire::{Reply, Request, Speech};
use eframe::egui;
use rustidian::voice_account;
use std::sync::{
    LazyLock, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

#[derive(Default)]
struct State {
    rpc: crate::plugin_rpc::Rpc,
    status: Status,
    polled: Option<Instant>,
    started: bool,
    speed: Option<Option<f32>>,
}
impl State {
    fn request(&mut self, request: Request) -> Result<Reply, String> {
        let mut reply: Reply = self.rpc.request("read-aloud", request)?;
        reply.status.paused_at = reply.paused.then(Instant::now);
        if reply.status.error.is_none() {
            reply.status.error = self.status.error.take();
        }
        self.status = reply.status.clone();
        self.polled = Some(Instant::now());
        Ok(reply)
    }
    fn poll(&mut self) {
        if self.started
            && self
                .polled
                .is_none_or(|when| when.elapsed() >= Duration::from_millis(80))
        {
            self.polled = Some(Instant::now());
            if let Err(error) = self.request(Request::Poll) {
                self.status = Status {
                    error: Some(error),
                    ..Default::default()
                };
                self.started = false;
            }
        }
    }
}
#[derive(Default)]
struct Shared {
    service: Mutex<State>,
    jump: AtomicBool,
    floating: Mutex<FloatingConfig>,
    floating_dirty: AtomicBool,
    text_buttons_hidden: AtomicBool,
}
static SHARED: LazyLock<Shared> = LazyLock::new(Shared::default);

fn voice_settings() -> voice_account::Settings {
    voice_account::state_base()
        .map(|base| voice_account::Settings::load(&base))
        .unwrap_or_default()
}
fn send(ctx: &egui::Context, request: Request) {
    let mut state = SHARED
        .service
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    match state.request(request) {
        Ok(reply) => {
            if reply.setup {
                ctx.data_mut(|data| data.insert_temp(egui::Id::unique("voice-setup"), true));
            }
            if let Some(chunks) = reply.fallback {
                ctx.data_mut(|data| {
                    data.insert_temp(egui::Id::unique("voice-fallback-speech"), chunks)
                });
            }
        }
        Err(error) => {
            state.status = Status {
                error: Some(error),
                ..Default::default()
            }
        }
    }
    ctx.request_repaint();
}
pub fn speak(ctx: &egui::Context, chunks: Vec<String>) {
    let mut settings = voice_settings();
    {
        let mut state = SHARED
            .service
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        state.started = true;
        if let Some(speed) = state.speed {
            settings.speed = speed;
        }
    }
    let route = settings.route(voice_account::Stores::app()).ok();
    send(
        ctx,
        Request::Speak(Box::new(Speech {
            chunks,
            settings,
            route,
        })),
    );
}
pub fn set_speed(speed: Option<f32>) {
    let mut state = SHARED
        .service
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    state.speed = Some(speed);
    if state.started {
        let _ = state.request(Request::Speed(speed));
    }
}
fn restart_at_heard(ctx: &egui::Context) {
    send(ctx, Request::Restart);
}
fn toggle_pause(ctx: &egui::Context) {
    send(ctx, Request::Pause);
}
pub fn warm_up() { /* Models are never started by hovering over a note. */
}
pub fn status() -> Status {
    let mut state = SHARED
        .service
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    state.poll();
    state.status.clone()
}
pub fn stop(ctx: &egui::Context) {
    send(ctx, Request::Stop);
}
pub fn shutdown() {
    let mut state = SHARED
        .service
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if state.started {
        let _ = state.request(Request::Stop);
    }
    *state = State::default();
    SELECTION
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clear();
    SHARED.jump.store(false, Ordering::SeqCst);
}
pub fn wait_for_closing() { /* Each process reaps its own audio jobs on stdin EOF. */
}

pub const SPEEDS: [(f32, &str, &str); 9] = [
    (1.0, "Normal", "1.0×"),
    (1.1, "1.1×", "1.1×"),
    (1.15, "1.15×", "1.15×"),
    (1.25, "1.25×", "1.25×"),
    (1.3, "1.3×", "1.3×"),
    (1.4, "1.4×", "1.4×"),
    (1.5, "1.5×", "1.5×"),
    (1.75, "1.75×", "1.75×"),
    (2.0, "2.0×", "2.0×"),
];

fn effective_speed(speed: Option<f32>) -> f32 {
    speed
        .or_else(|| std::env::var("RUSTIDIAN_KOKORO_SPEED").ok()?.parse().ok())
        .unwrap_or(1.0)
}

pub fn speed_menu(ui: &mut egui::Ui, speed: &mut Option<f32>, id: &str) {
    let current = effective_speed(*speed);
    let label = SPEEDS
        .iter()
        .find(|(value, _, _)| *value == current)
        .map_or_else(
            || format!("{current}×"),
            |(_, _, label)| (*label).to_owned(),
        );
    let choices = |ui: &mut egui::Ui| {
        crate::theme::menu_style(ui);
        for (value, name, _) in SPEEDS {
            let response = ui.selectable_label(
                current == value,
                format!("{} {name}", if current == value { "✓" } else { "　" }),
            );
            crate::ui_probe::record(ui.ctx(), format!("{id}:{name}"), response.rect);
            if response.clicked() {
                *speed = Some(value);
                ui.close();
            }
        }
    };
    let response = if id == "read-aloud-speed" {
        let response = ui
            .push_id(id, |ui| crate::theme::compact_text_button(ui, &label))
            .inner;
        egui::Popup::menu(&response).show(choices);
        response
    } else {
        egui::ComboBox::from_id_salt(id)
            .selected_text(label)
            .show_ui(ui, choices)
            .response
    };
    crate::ui_probe::record(ui.ctx(), id, response.rect);
}

/// Leave Space to text fields, open menus and the embedded terminal.
pub fn space_shortcut(ctx: &egui::Context) {
    if !status().active
        || egui::Popup::is_any_open(ctx)
        || ctx.memory(|m| m.focused()).is_some_and(|id| {
            id == crate::plugins::agent_focus_id()
                || egui::widgets::text_edit::TextEditState::load(ctx, id).is_some()
        })
    {
        return;
    }
    let pressed = ctx.input_mut(|input| {
        let mut pressed = false;
        let mut handled = false;
        input.events.retain(|event| {
            if let egui::Event::Key {
                key: egui::Key::Space,
                pressed: true,
                repeat,
                modifiers,
                ..
            } = event
                && modifiers.is_none()
            {
                pressed |= !repeat;
                handled = true;
                return false;
            }
            true
        });
        if handled {
            input
                .events
                .retain(|event| !matches!(event, egui::Event::Text(text) if text == " "));
        }
        pressed
    });
    if pressed {
        toggle_pause(ctx);
    }
}

/// The text a settled label selection reported last (egui sends it once a drag ends).
static SELECTION: Mutex<String> = Mutex::new(String::new());

/// Watches egui's output for a settled text selection, so read aloud can take it without
/// touching the clipboard.
pub struct SelectionWatch;

impl egui::plugin::Plugin for SelectionWatch {
    fn debug_name(&self) -> &'static str {
        "rustidian-read-aloud-selection"
    }

    fn on_exit(&mut self, _ctx: &egui::Context) {
        shutdown();
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        for command in &output.platform_output.commands {
            if let egui::OutputCommand::TextSelectionSettled(text) = command {
                let mut selection = SELECTION.lock().unwrap_or_else(|e| e.into_inner());
                if crate::read_aloud_service::service().is_some() {
                    text.clone_into(&mut selection);
                }
            }
        }
    }
}

/// The selected text, if a label selection is still there.
pub fn selection(ctx: &egui::Context) -> Option<String> {
    let selected = ctx
        .plugin_opt::<egui::text_selection::LabelSelectionState>()
        .is_some_and(|plugin| plugin.lock().has_selection());
    let text = SELECTION.lock().unwrap_or_else(|e| e.into_inner()).clone();
    (selected && !text.trim().is_empty()).then_some(text)
}

/// A speaker: a small box, a cone and two sound waves.
pub fn paint_speaker(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let c = rect.center();
    let s = rect.height().min(rect.width()) / 16.0;
    let body = vec![
        c + egui::vec2(-6.0, -2.5) * s,
        c + egui::vec2(-3.0, -2.5) * s,
        c + egui::vec2(1.0, -6.0) * s,
        c + egui::vec2(1.0, 6.0) * s,
        c + egui::vec2(-3.0, 2.5) * s,
        c + egui::vec2(-6.0, 2.5) * s,
    ];
    painter.add(egui::Shape::convex_polygon(body, color, egui::Stroke::NONE));
    for radius in [4.0, 7.0] {
        let points: Vec<egui::Pos2> = (0..=8)
            .map(|step| {
                let angle = -0.8 + 1.6 * step as f32 / 8.0;
                c + egui::vec2(1.0 + radius * angle.cos(), radius * angle.sin()) * s
            })
            .collect();
        painter.add(egui::Shape::line(
            points,
            egui::Stroke::new(1.4 * s.max(0.8), color),
        ));
    }
}

/// A press belongs to the hit-tested speaker from the previous pass, not a newly shown one.
fn speaker_pressed(ui: &egui::Ui, response: &egui::Response, rect: egui::Rect) -> bool {
    ui.is_enabled()
        && ui.is_visible()
        && response.enabled()
        && response.visible()
        && (response.is_pointer_button_down_on() || response.clicked())
        && ui.input(|input| {
            input.pointer.primary_pressed()
                && input
                    .pointer
                    .interact_pos()
                    .is_some_and(|pos| rect.contains(pos) && ui.clip_rect().contains(pos))
        })
}

pub fn sync_floating_config(settings: &voice_account::Settings) {
    SHARED
        .text_buttons_hidden
        .store(settings.text_buttons_hidden, Ordering::SeqCst);
    if SHARED.floating_dirty.load(Ordering::SeqCst) {
        return;
    }
    let mut cfg = SHARED.floating.lock().unwrap_or_else(|e| e.into_inner());
    cfg.hidden = settings.floating_button_hidden;
    cfg.pinned = settings.floating_button_pinned;
    cfg.pos = settings.floating_button_pos;
}

pub fn text_speakers_hidden() -> bool {
    SHARED.text_buttons_hidden.load(Ordering::SeqCst)
}

pub fn take_floating_config_changed() -> Option<FloatingConfig> {
    if !SHARED.floating_dirty.swap(false, Ordering::SeqCst) {
        return None;
    }
    Some(
        SHARED
            .floating
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone(),
    )
}

pub fn floating_button_rect(
    clip: egui::Rect,
    default_anchor: Option<egui::Pos2>,
) -> Option<egui::Rect> {
    let cfg = SHARED
        .floating
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if cfg.hidden {
        return None;
    }
    let size = crate::theme::space::CONTROL_SM;
    let margin = crate::theme::space::XS;
    let min_x = clip.left() + margin;
    let min_y = clip.top() + margin;
    let max_x = (clip.right() - size - margin).max(min_x);
    let max_y = (clip.bottom() - size - margin).max(min_y);
    if cfg.pinned {
        let [fx, fy] = cfg.pos.unwrap_or([0.96, 0.08]);
        let x = min_x + fx.clamp(0.0, 1.0) * (max_x - min_x);
        let y = min_y + fy.clamp(0.0, 1.0) * (max_y - min_y);
        Some(egui::Rect::from_min_size(
            egui::pos2(x, y),
            egui::Vec2::splat(size),
        ))
    } else {
        let anchor = default_anchor?;
        Some(egui::Rect::from_min_size(
            egui::pos2(anchor.x.clamp(min_x, max_x), anchor.y.clamp(min_y, max_y)),
            egui::Vec2::splat(size),
        ))
    }
}

fn floating_close_rect(rect: egui::Rect) -> egui::Rect {
    egui::Rect::from_center_size(
        rect.right_top() + egui::vec2(-6.0, 6.0),
        egui::Vec2::splat(14.0),
    )
}

fn hide_floating_button() {
    let mut cfg = SHARED.floating.lock().unwrap_or_else(|e| e.into_inner());
    cfg.hidden = true;
    SHARED.floating_dirty.store(true, Ordering::SeqCst);
}

/// Take a selection saved when its speaker was drawn, only if that speaker was clicked
/// (ignoring drags to reposition/pin the button and right-click context actions).
pub fn selection_speaker_pressed(
    ui: &egui::Ui,
    shown: egui::Id,
    speaker: egui::Id,
) -> Option<String> {
    let armed_id = speaker.with("armed");
    let drag_id = speaker.with("drag-dist");
    if !ui.is_enabled() || !ui.is_visible() {
        ui.ctx()
            .data_mut(|data| data.remove::<(egui::Rect, String)>(armed_id));
        return None;
    }
    let armed = ui
        .ctx()
        .data(|data| data.get_temp::<(egui::Rect, String)>(armed_id));
    let response = ui.ctx().read_response(speaker);
    if let Some((_, text)) = armed {
        let dragged_far = ui
            .ctx()
            .data(|data| data.get_temp::<f32>(drag_id).unwrap_or(0.0))
            > 3.0;
        if dragged_far {
            ui.ctx()
                .data_mut(|data| data.remove::<(egui::Rect, String)>(armed_id));
            return None;
        }
        let released = response.as_ref().is_some_and(egui::Response::clicked)
            || ui.input(|input| input.pointer.primary_released());
        if released {
            ui.ctx()
                .data_mut(|data| data.remove::<(egui::Rect, String)>(armed_id));
            ui.ctx()
                .data_mut(|data| data.remove::<(egui::Rect, String)>(shown));
            return Some(text);
        }
        return None;
    }
    let (rect, text) = ui
        .ctx()
        .data(|data| data.get_temp::<(egui::Rect, String)>(shown))?;
    let close = floating_close_rect(rect);
    let interactive = ui.memory(|memory| memory.allows_interaction(ui.layer_id()));
    let close_pressed = ui.input(|input| {
        interactive
            && input.pointer.primary_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|pos| close.contains(pos))
    });
    if close_pressed {
        hide_floating_button();
        ui.ctx()
            .data_mut(|data| data.remove::<(egui::Rect, String)>(shown));
        ui.ctx()
            .data_mut(|data| data.remove::<(egui::Rect, String)>(armed_id));
        return None;
    }
    let response = response?;
    if !speaker_pressed(ui, &response, rect) {
        return None;
    }
    // Same-frame press + release (no drag possible): fire immediately.
    if ui.input(|input| input.pointer.primary_released()) {
        ui.ctx()
            .data_mut(|data| data.remove::<(egui::Rect, String)>(shown));
        return Some(text);
    }
    ui.ctx().data_mut(|data| {
        data.insert_temp(armed_id, (rect, text));
        data.insert_temp(drag_id, 0.0f32);
    });
    None
}

/// A quiet margin speaker that stays unobtrusive until hovered.
/// It acts on press, since the press itself clears the text selection.
pub fn speaker_button(ui: &mut egui::Ui, rect: egui::Rect, id: egui::Id, hint: &str) -> bool {
    let response = ui.interact(rect, id, egui::Sense::click());
    let hovered = response.hovered();
    if hovered {
        warm_up();
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(
            rect,
            crate::theme::radius::ROW,
            crate::theme::hover_fill(ui),
        );
    }
    let ink = if hovered {
        crate::theme::accent(ui)
    } else {
        ui.visuals().weak_text_color().gamma_multiply(0.62)
    };
    let icon_rect = egui::Rect::from_center_size(
        rect.center(),
        egui::Vec2::splat(crate::theme::space::ICON_SM),
    );
    paint_speaker(painter, icon_rect, ink);
    let pressed = speaker_pressed(ui, &response, rect);
    response.on_hover_text(hint);
    pressed
}

/// A compact draggable and pinnable speaker button for read aloud.
pub fn floating_speaker_button(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    clip: egui::Rect,
    id: egui::Id,
    hint: &str,
) -> bool {
    let response = ui.interact(rect, id, egui::Sense::click_and_drag());
    let drag_id = id.with("drag-dist");
    if response.drag_started() {
        ui.ctx().data_mut(|data| data.insert_temp(drag_id, 0.0f32));
    }
    if response.dragged() {
        let step = response.drag_delta().length();
        let total = ui.ctx().data_mut(|data| {
            let entry = data.get_temp_mut_or_default::<f32>(drag_id);
            *entry += step;
            *entry
        });
        if total > 3.0 {
            ui.ctx()
                .data_mut(|data| data.remove::<(egui::Rect, String)>(id.with("armed")));
            let size = crate::theme::space::CONTROL_SM;
            let margin = crate::theme::space::XS;
            let avail_w = (clip.width() - size - margin * 2.0).max(1.0);
            let avail_h = (clip.height() - size - margin * 2.0).max(1.0);
            let next = rect.min + response.drag_delta();
            let fx = ((next.x - (clip.left() + margin)) / avail_w).clamp(0.0, 1.0);
            let fy = ((next.y - (clip.top() + margin)) / avail_h).clamp(0.0, 1.0);
            let mut cfg = SHARED.floating.lock().unwrap_or_else(|e| e.into_inner());
            cfg.pinned = true;
            cfg.pos = Some([fx, fy]);
            SHARED.floating_dirty.store(true, Ordering::SeqCst);
        }
    }
    let hovered = response.hovered();
    if hovered {
        warm_up();
        ui.ctx().set_cursor_icon(if response.dragged() {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::PointingHand
        });
    }
    let pinned = SHARED
        .floating
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .pinned;
    let fill = if hovered || response.dragged() {
        crate::theme::hover_fill(ui)
    } else {
        ui.visuals().window_fill()
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        crate::theme::radius::CONTROL,
        fill,
        ui.visuals().window_stroke(),
        egui::StrokeKind::Inside,
    );
    let ink = if hovered || response.dragged() || pinned {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    let icon_rect =
        egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(crate::theme::space::ICON));
    paint_speaker(painter, icon_rect, ink);
    let close = response.container_contains_pointer().then(|| {
        let close_rect = floating_close_rect(rect);
        let close = ui.interact(close_rect, id.with("hide"), egui::Sense::click());
        crate::ui_probe::record(ui.ctx(), "read-aloud-hide-floating", close_rect);
        let fill = if close.hovered() {
            crate::theme::hover_fill(ui)
        } else {
            ui.visuals().window_fill()
        };
        painter.circle(
            close_rect.center(),
            close_rect.width() / 2.0,
            fill,
            ui.visuals().window_stroke(),
        );
        let ink = if close.hovered() {
            ui.visuals().text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        for (start, end) in [
            (egui::vec2(-3.0, -3.0), egui::vec2(3.0, 3.0)),
            (egui::vec2(-3.0, 3.0), egui::vec2(3.0, -3.0)),
        ] {
            painter.line_segment(
                [close_rect.center() + start, close_rect.center() + end],
                egui::Stroke::new(1.3, ink),
            );
        }
        close
    });
    if close.clone().is_some_and(|close| {
        close
            .on_hover_text("Hide floating button")
            .is_pointer_button_down_on()
    }) {
        hide_floating_button();
    }
    response.context_menu(|ui| {
        crate::theme::menu_style(ui);
        if ui
            .button(if pinned {
                "Unpin (follow selection)"
            } else {
                "Pin position"
            })
            .clicked()
        {
            let mut cfg = SHARED.floating.lock().unwrap_or_else(|e| e.into_inner());
            cfg.pinned = !cfg.pinned;
            if cfg.pinned && cfg.pos.is_none() {
                let size = crate::theme::space::CONTROL_SM;
                let margin = crate::theme::space::XS;
                let avail_w = (clip.width() - size - margin * 2.0).max(1.0);
                let avail_h = (clip.height() - size - margin * 2.0).max(1.0);
                let fx = ((rect.left() - (clip.left() + margin)) / avail_w).clamp(0.0, 1.0);
                let fy = ((rect.top() - (clip.top() + margin)) / avail_h).clamp(0.0, 1.0);
                cfg.pos = Some([fx, fy]);
            }
            SHARED.floating_dirty.store(true, Ordering::SeqCst);
            ui.close();
        }
        if ui.button("Hide floating button").clicked() {
            hide_floating_button();
            ui.close();
        }
    });
    let pressed = speaker_pressed(ui, &response, rect)
        && !close
            .as_ref()
            .is_some_and(|close| close.hovered() || close.is_pointer_button_down_on());
    let tooltip = if pinned {
        "Read aloud · Drag to move · Right-click to unpin or hide"
    } else {
        hint
    };
    response.on_hover_text(tooltip);
    pressed
}

/// Consume a completed speech failure even if its document is no longer visible.
pub fn take_error() -> Option<String> {
    let mut state = SHARED
        .service
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    state.poll();
    state.status.error.take()
}

/// Whether speech is playing this frame.
pub fn player_visible() -> bool {
    let status = status();
    status.active
}

/// The player: Stop, which sentence is playing, and its words, in the strip under `area`.
pub fn player_bar(ctx: &egui::Context, area: egui::Rect, speed: &mut Option<f32>) -> bool {
    if status().active {
        ctx.request_repaint_after(Duration::from_millis(80));
    }
    let before = *speed;
    let status = status();
    if !status.active {
        return false;
    }
    let width = area.width().clamp(
        crate::theme::space::PLAYER_MIN_WIDTH,
        crate::theme::space::PLAYER_MAX_WIDTH,
    );
    let position = egui::pos2(area.center().x - width / 2.0, area.bottom() + 6.0);
    egui::Area::new(egui::Id::unique("read-aloud-player"))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .show(ctx, |ui| {
            let frame = crate::theme::notice_frame(ctx).inner_margin(crate::theme::space::margin(
                crate::theme::space::M,
                crate::theme::space::XS,
            ));
            let content_width = width - frame.total_margin().sum().x;
            let response = frame.show(ui, |ui| {
                ui.set_width(content_width);
                ui.horizontal(|ui| {
                    if status.active {
                        let (rect, stop) = ui.allocate_exact_size(
                            egui::Vec2::splat(crate::theme::space::CONTROL_SM),
                            egui::Sense::click(),
                        );
                        crate::theme::control_feedback(ui, &stop);
                        ui.painter().rect_stroke(
                            rect,
                            crate::theme::radius::CONTROL,
                            ui.visuals().window_stroke(),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().rect_filled(
                            egui::Rect::from_center_size(rect.center(), egui::vec2(10.0, 10.0)),
                            2,
                            ui.style().interact(&stop).fg_stroke.color,
                        );
                        crate::ui_probe::record(ui.ctx(), "read-aloud-stop", rect);
                        if stop
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Stop reading")
                            .clicked()
                        {
                            self::stop(ui.ctx());
                        }
                        let paused = status.paused_at.is_some();
                        let (rect, response) = ui.allocate_exact_size(
                            egui::Vec2::splat(crate::theme::space::CONTROL_SM),
                            egui::Sense::click(),
                        );
                        crate::theme::control_feedback(ui, &response);
                        ui.painter().rect_stroke(
                            rect,
                            crate::theme::radius::CONTROL,
                            ui.visuals().window_stroke(),
                            egui::StrokeKind::Inside,
                        );
                        let center = rect.center();
                        let color = ui.style().interact(&response).fg_stroke.color;
                        if paused {
                            ui.painter().add(egui::Shape::convex_polygon(
                                vec![
                                    center + egui::vec2(-4.0, -6.0),
                                    center + egui::vec2(6.0, 0.0),
                                    center + egui::vec2(-4.0, 6.0),
                                ],
                                color,
                                egui::Stroke::NONE,
                            ));
                        } else {
                            for x in [-3.0, 3.0] {
                                ui.painter().rect_filled(
                                    egui::Rect::from_center_size(
                                        center + egui::vec2(x, 0.0),
                                        egui::vec2(3.0, 12.0),
                                    ),
                                    1.0,
                                    color,
                                );
                            }
                        }
                        let action = if paused {
                            "Resume reading (Space)"
                        } else {
                            "Pause reading (Space)"
                        };
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Button, true, action)
                        });
                        crate::ui_probe::record(
                            ui.ctx(),
                            if paused {
                                "read-aloud-resume"
                            } else {
                                "read-aloud-pause"
                            },
                            rect,
                        );
                        if response
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(action)
                            .clicked()
                        {
                            toggle_pause(ui.ctx());
                        }
                        speed_menu(ui, speed, "read-aloud-speed");
                        let label = if status.preparing {
                            format!("Preparing · {} sentences", status.total)
                        } else {
                            format!("{} of {}", status.index, status.total)
                        };
                        ui.label(egui::RichText::new(label).small().weak());
                        let sentence = ui
                            .add(
                                egui::Label::new(egui::RichText::new(&status.current).small())
                                    .truncate()
                                    .sense(egui::Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Show where this is in the note");
                        crate::ui_probe::record(ui.ctx(), "read-aloud-sentence", sentence.rect);
                        if sentence.clicked() {
                            SHARED.jump.store(true, Ordering::SeqCst);
                            ui.ctx().request_repaint();
                        }
                    }
                });
            });
            crate::ui_probe::record(ctx, "read-aloud-player", response.response.rect);
            crate::ui_probe::metric(ctx, "read-aloud-index", status.index as f32);
            response.response.contains_pointer()
        });
    if *speed != before {
        set_speed(*speed);
        if voice_settings().engine == voice_account::Engine::OpenRouter {
            restart_at_heard(ctx);
        }
    }
    *speed != before
}

/// True once after a click on the player's sentence: show it in the note.
pub fn take_jump() -> bool {
    SHARED.jump.swap(false, Ordering::SeqCst)
}

/// Whether a click on the player is still waiting for the note that holds the sentence.
pub fn jump_pending() -> bool {
    SHARED.jump.load(Ordering::SeqCst)
}

/// Where the sentence being heard was last found in a note, so the next one is looked for
/// after it and a long note is searched once per sentence, not once per frame.
#[derive(Clone, Default)]
struct Heard {
    session: u64,
    index: usize,
    length: usize,
    /// Character range in the note.
    found: Option<std::ops::Range<usize>>,
    /// Byte range in the note.
    bytes: Option<std::ops::Range<usize>>,
}

/// Underline the sentence being heard when `source` (laid out as `galley` at `origin`) holds
/// it, and scroll to it after a click on the player.
pub fn mark_heard(
    ui: &egui::Ui,
    id: egui::Id,
    source: &str,
    galley: &egui::Galley,
    origin: egui::Pos2,
) {
    let status = status();
    if !status.active {
        SHARED.jump.store(false, Ordering::SeqCst);
        return;
    }
    let memory = id.with("read-aloud-heard");
    let mut heard = ui
        .ctx()
        .data(|data| data.get_temp::<Heard>(memory))
        .unwrap_or_default();
    if (heard.session, heard.index, heard.length) != (status.session, status.index, source.len()) {
        let after = heard.bytes.as_ref().map_or(0, |range| range.start);
        let bytes = rustidian::speech_text::locate(source, &status.current, after);
        heard = Heard {
            session: status.session,
            index: status.index,
            length: source.len(),
            found: bytes.as_ref().map(|range| {
                let start = source[..range.start].chars().count();
                start..start + source[range.clone()].chars().count()
            }),
            bytes,
        };
        ui.ctx()
            .data_mut(|data| data.insert_temp(memory, heard.clone()));
    }
    if let Some(found) = heard.found {
        paint_heard(ui, galley, origin, found);
    }
}

/// The character range of the sentence being heard within `text`, if it is there.
fn heard_chars(text: &str, spoken: &str) -> Option<std::ops::Range<usize>> {
    let bytes = rustidian::speech_text::locate(text, spoken, 0)?;
    let start = text[..bytes.start].chars().count();
    Some(start..start + text[bytes].chars().count())
}

/// Which of the Reading view's blocks (`texts`, built only when the sentence changes) holds
/// the sentence being heard.
pub fn heard_block(
    ui: &egui::Ui,
    id: egui::Id,
    count: usize,
    texts: impl FnOnce() -> Vec<String>,
) -> Option<usize> {
    let status = status();
    if !status.active {
        SHARED.jump.store(false, Ordering::SeqCst);
        return None;
    }
    let memory = id.with("read-aloud-heard-block");
    let cached = ui
        .ctx()
        .data(|data| data.get_temp::<(u64, usize, usize, Option<usize>, usize)>(memory));
    if let Some((session, index, blocks, block, _)) = cached
        && (session, index, blocks) == (status.session, status.index, count)
    {
        return block;
    }
    let texts = texts();
    let joined = texts.join("\n");
    let after = cached.map_or(0, |(.., after)| after);
    let found = rustidian::speech_text::locate(&joined, &status.current, after);
    let block = found.as_ref().map(|range| {
        let mut end = 0;
        texts
            .iter()
            .position(|text| {
                end += text.len() + 1;
                range.start < end
            })
            .unwrap_or(texts.len().saturating_sub(1))
    });
    let after = found.map_or(after, |range| range.start);
    ui.ctx().data_mut(|data| {
        data.insert_temp(memory, (status.session, status.index, count, block, after))
    });
    block
}

/// Underline the sentence being heard inside one Reading view block (`galley` at `origin`).
pub fn mark_heard_in(ui: &egui::Ui, galley: &egui::Galley, origin: egui::Pos2) {
    let status = status();
    if status.active
        && let Some(found) = heard_chars(&galley.job.text, &status.current)
    {
        paint_heard(ui, galley, origin, found);
    }
}

/// Tint and underline characters `found` of `galley` at `origin`; scroll there once after a
/// click on the player.
fn paint_heard(
    ui: &egui::Ui,
    galley: &egui::Galley,
    origin: egui::Pos2,
    found: std::ops::Range<usize>,
) {
    let accent = crate::theme::interactive(ui);
    let mut rows = Vec::new();
    let mut offset = 0;
    for row in &galley.rows {
        let start = offset;
        let end = start + row.char_count_excluding_newline().0;
        offset += row.char_count_including_newline().0;
        if end <= found.start || start >= found.end || start == end {
            continue;
        }
        let from = row.x_offset(egui::epaint::text::CharIndex(
            found.start.max(start) - start,
        ));
        let to = row.x_offset(egui::epaint::text::CharIndex(found.end.min(end) - start));
        let rect = egui::Rect::from_min_max(
            origin + row.pos.to_vec2() + egui::vec2(from.min(to), 0.0),
            origin + row.pos.to_vec2() + egui::vec2(from.max(to), row.size.y),
        );
        let underline_y = if row.visuals.mesh_bounds.is_positive() {
            (origin.y + row.pos.y + row.visuals.mesh_bounds.max.y + 2.0)
                .clamp(rect.top() + 4.0, rect.bottom() - 2.0)
        } else {
            rect.bottom() - (rect.height() * 0.18).clamp(3.0, 5.0)
        };
        if rect.width() > 0.5 {
            rows.push((rect, underline_y));
        }
    }
    let painter = ui.painter();
    for (rect, underline_y) in &rows {
        let highlight = egui::Rect::from_min_max(rect.min, egui::pos2(rect.max.x, *underline_y));
        painter.rect_filled(highlight, 2.0, accent.gamma_multiply(0.08));
        painter.line_segment(
            [
                egui::pos2(rect.left(), *underline_y),
                egui::pos2(rect.right(), *underline_y),
            ],
            egui::Stroke::new(1.75, accent),
        );
    }
    if let Some((first, _)) = rows.first().copied() {
        let whole = rows.iter().fold(first, |all, (rect, _)| all.union(*rect));
        crate::ui_probe::record(ui.ctx(), "read-aloud-heard", whole);
        if take_jump() {
            ui.scroll_to_rect(whole, Some(egui::Align::Center));
        }
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;

    #[test]
    fn selection_is_cleared_on_unload_and_not_captured_while_disabled() {
        let _lifecycle = crate::plugins::lifecycle_test_lock();
        let mut plugin = crate::plugins::built_in_plugin("read-aloud").unwrap();
        plugin.load().unwrap();
        let mut watcher = SelectionWatch;
        let ctx = egui::Context::default();
        let mut output = egui::FullOutput::default();
        output
            .platform_output
            .commands
            .push(egui::OutputCommand::TextSelectionSettled("enabled".into()));
        egui::plugin::Plugin::output_hook(&mut watcher, &ctx, &mut output);
        assert_eq!(&*SELECTION.lock().unwrap(), "enabled");

        plugin.unload();
        assert!(SELECTION.lock().unwrap().is_empty());
        output.platform_output.commands.clear();
        output
            .platform_output
            .commands
            .push(egui::OutputCommand::TextSelectionSettled("disabled".into()));
        egui::plugin::Plugin::output_hook(&mut watcher, &ctx, &mut output);
        assert!(SELECTION.lock().unwrap().is_empty());
    }
}
