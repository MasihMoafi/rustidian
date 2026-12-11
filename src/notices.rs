//! One short-lived status-strip notice. Render-time failures are reported once;
//! explicit actions can report the same failure again without a growing queue.
use crate::{theme, ui_probe};
use eframe::egui::{self, RichText};
use std::{
    collections::HashSet,
    hash::Hash,
    time::{Duration, Instant},
};

const ERROR_LIFETIME: Duration = Duration::from_secs(6);
const ACTION_LIFETIME: Duration = Duration::from_secs(8);

#[derive(Clone)]
struct Notice {
    message: String,
    remaining: Duration,
    running_since: Option<Instant>,
}

impl Notice {
    fn new(message: String) -> Self {
        Self {
            message,
            remaining: ERROR_LIFETIME,
            running_since: Some(Instant::now()),
        }
    }

    fn elapsed(&self) -> Duration {
        self.running_since
            .map(|since| since.elapsed())
            .unwrap_or_default()
    }

    fn expired(&self) -> bool {
        self.elapsed() >= self.remaining
    }

    fn pause(&mut self) {
        if let Some(since) = self.running_since.take() {
            self.remaining = self.remaining.saturating_sub(since.elapsed());
        }
    }

    fn resume(&mut self) {
        if self.running_since.is_none() && self.remaining > Duration::ZERO {
            self.running_since = Some(Instant::now());
        }
    }

    fn time_left(&self) -> Duration {
        self.remaining.saturating_sub(self.elapsed())
    }
}

#[derive(Clone, Default)]
struct State {
    current: Option<Notice>,
    seen: HashSet<egui::Id>,
}

fn state_id() -> egui::Id {
    egui::Id::unique("status-notices")
}

fn message_id(message: &str) -> egui::Id {
    egui::Id::unique(("status-warning-message", message))
}

/// An action failed. Calling this again is a new attempt, with a fresh lifetime.
pub fn report(ctx: &egui::Context, message: impl Into<String>) {
    let message = message.into();
    if message.is_empty() {
        return;
    }
    eprintln!("warning: {message}");
    ctx.data_mut(|data| {
        let state = data.get_temp_mut_or_default::<State>(state_id());
        state.seen.insert(message_id(&message));
        state.current = Some(Notice::new(message));
    });
    ctx.request_repaint();
}

/// A background/render failure is consumed even when another notice occupies the
/// strip. It must never turn into a delayed warning after that notice expires.
pub fn once(ctx: &egui::Context, key: impl Hash + std::fmt::Debug, message: impl Into<String>) {
    let message = message.into();
    let show = ctx.data_mut(|data| {
        let state = data.get_temp_mut_or_default::<State>(state_id());
        let first_key = state.seen.insert(egui::Id::unique(key));
        let first_message = state.seen.insert(message_id(&message));
        first_key && first_message && state.current.is_none()
    });
    if show {
        report(ctx, message);
    }
}

#[derive(Default)]
pub struct Action {
    pub hosted: bool,
    pub setup: bool,
    pub voice: bool,
}

/// Draw after dialogs so their backdrop cannot hide the status warning. The
/// entire area is clipped to the strip, including at narrow window widths.
pub fn show(ctx: &egui::Context, rect: egui::Rect, fallback: Option<(&str, &str)>) -> Action {
    let rect = rect.intersect(ctx.content_rect());
    // Hovering pauses the countdown; action notices live longer than plain errors.
    let current = ctx.data_mut(|data| {
        let state = data.get_temp_mut_or_default::<State>(state_id());
        if state.current.as_ref().is_some_and(Notice::expired) {
            state.current = None;
        }
        state.current.clone()
    });
    let mut action = Action::default();
    let Some(notice) = current else { return action };
    let fallback = fallback.filter(|(message, _)| *message == notice.message);
    action.voice = fallback.is_some();
    if fallback.is_some() {
        ctx.data_mut(|data| {
            let state = data.get_temp_mut_or_default::<State>(state_id());
            if let Some(current) = &mut state.current
                && current.remaining == ERROR_LIFETIME
            {
                current.remaining = ACTION_LIFETIME;
            }
        });
    }
    if rect.width() < 36.0 {
        return action;
    }
    let mut dismiss = false;
    let shown = egui::Area::new(egui::Id::unique("status-warning"))
        .order(egui::Order::Tooltip)
        .constrain(false)
        .pivot(egui::Align2::LEFT_CENTER)
        .fixed_pos(rect.left_center())
        .show(ctx, |ui| {
            ui.set_clip_rect(rect);
            ui.set_max_size(rect.size());
            ui.spacing_mut().button_padding = egui::vec2(theme::space::XS, 0.0);
            ui.spacing_mut().interact_size.y = 18.0;
            ui.horizontal(|ui| {
                ui.add(
                    theme::icon_image(theme::Icon::CalloutWarning, ui.visuals().warn_fg_color)
                        .fit_to_exact_size(egui::vec2(12.0, 12.0)),
                );
                // Leave space for the close button and optional voice actions.
                let actions_width = if fallback.is_some() { 150.0 } else { 24.0 };
                let width = (rect.width() - actions_width - 24.0).clamp(12.0, 460.0);
                let line = notice.message.lines().next().unwrap_or_default();
                let label = ui
                    .add_sized(
                        egui::vec2(width, 18.0),
                        egui::Label::new(RichText::new(line).size(11.0))
                            .halign(egui::Align::Min)
                            .truncate(),
                    )
                    .on_hover_text(&notice.message);
                ui_probe::record(ctx, "error-notice", label.rect.intersect(rect));
                ui_probe::record(
                    ctx,
                    format!("error-message:{}", notice.message),
                    label.rect.intersect(rect),
                );
                if let Some((_, setup)) = fallback {
                    let hosted = ui
                        .small_button("OpenRouter")
                        .on_hover_text("Use OpenRouter (paid)");
                    ui_probe::record(
                        ctx,
                        "voice-fallback-use-openrouter",
                        hosted.rect.intersect(rect),
                    );
                    action.hosted = hosted.clicked();
                    let setup = ui.small_button("Set up").on_hover_text(setup);
                    ui_probe::record(ctx, "voice-fallback-setup", setup.rect.intersect(rect));
                    action.setup = setup.clicked();
                }
                let close =
                    crate::theme::icon_button(ui, crate::theme::Icon::Close, "Dismiss notice");
                ui_probe::record(ctx, "error-dismiss", close.rect.intersect(rect));
                dismiss = close.clicked();
            });
        });
    ui_probe::record(ctx, "error-strip", shown.response.rect);
    let repaint = ctx.data_mut(|data| {
        let state = data.get_temp_mut_or_default::<State>(state_id());
        if dismiss || action.hosted || action.setup {
            state.current = None;
            Some(Duration::ZERO)
        } else if let Some(current) = &mut state.current {
            if shown.response.hovered() {
                current.pause();
            } else {
                current.resume();
            }
            Some(current.time_left())
        } else {
            None
        }
    });
    if let Some(after) = repaint {
        ctx.request_repaint_after(after);
    }
    action
}
