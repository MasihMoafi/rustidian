//! Draw a native Rustidian sidebar from an independent Rust executable.
//!
//! The host supplies the pane, style and input. Capture your own state in
//! the closure. The panel receives no note, selection or vault context.
//!
//! ```no_run
//! use rustidian::sidebar::run;
//!
//! fn main() -> Result<(), String> {
//!     let mut clicks = 0;
//!     run(move |ui| {
//!         if ui.button("Increment").clicked() {
//!             clicks += 1;
//!         }
//!         ui.label(format!("Clicks: {clicks}"));
//!     })
//! }
//! ```

pub use eframe::egui;
use std::io::{self, BufRead};

use crate::{theme, ui_probe};
#[allow(dead_code)]
#[path = "plugin_protocol.rs"]
mod protocol;
#[allow(dead_code)]
#[path = "plugin_repaint.rs"]
mod repaint;
use protocol::{Frame, Mesh, Painted, VERSION};

/// Run from `main`. Standard input and output belong to Rustidian.
/// Write diagnostics to standard error. Keep drawing fast and call
/// `ui.ctx().request_repaint()` when background work completes.
///
/// Returns after a compatibility check or when the host closes the pipe.
pub fn run(mut draw: impl FnMut(&mut egui::Ui)) -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--plugin-check") {
        return if args.next().and_then(|v| v.parse().ok()) == Some(VERSION) {
            Ok(())
        } else {
            Err("Unsupported plugin protocol".into())
        };
    }

    let ctx = egui::Context::default();
    repaint::install(&ctx)?;
    theme::configure_input(&ctx);
    theme::install_fonts(&ctx);
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    // Only EOF between frames is a clean shutdown. Reject truncated packets.
    while !input.fill_buf().map_err(|e| e.to_string())?.is_empty() {
        let frame: Frame = protocol::read(&mut input)?;
        if frame.protocol != VERSION {
            return Err("Unsupported plugin protocol".into());
        }
        let mut reply = Painted {
            protocol: VERSION,
            sequence: frame.sequence,
            ..Default::default()
        };
        if !frame.context_only {
            paint(&ctx, frame, &mut draw, &mut reply);
        }
        protocol::write(&mut output, &reply)?;
    }
    Ok(())
}

/// Mark a widget for native interaction tests. Use only public control names
/// and synthetic test results. Never include the contents of a text field.
pub fn probe(response: &egui::Response, name: impl Into<String>) {
    if ui_probe::enabled() {
        ui_probe::record(&response.ctx, name, response.rect);
    }
}

fn paint(
    ctx: &egui::Context,
    mut frame: Frame,
    draw: &mut impl FnMut(&mut egui::Ui),
    reply: &mut Painted,
) {
    let mode = egui::Theme::from_dark_mode(frame.style.visuals.dark_mode);
    ctx.set_theme(mode);
    ctx.set_style_of(mode, frame.style);
    theme::apply_button_outlines(ctx, frame.button_outlines.unwrap_or(true));
    if frame.disabled {
        // Release held keys and pointer buttons even while a modal is open.
        frame.input.events.retain(|event| {
            matches!(
                event,
                egui::Event::Key { pressed: false, .. }
                    | egui::Event::PointerButton { pressed: false, .. }
                    | egui::Event::PointerGone
            )
        });
    }
    let mut rendered = ctx.run_ui(frame.input, |ui| {
        if frame.disabled {
            ui.disable();
            ui.memory_mut(|memory| memory.stop_text_input());
        } else if frame.focus {
            ui.memory_mut(|memory| {
                if memory.focused().is_none() {
                    memory.move_focus(egui::FocusDirection::Next);
                }
            });
        }
        ui.spacing_mut().interact_size.y = theme::space::CONTROL;
        egui::Frame::NONE
            .inner_margin(theme::space::margin(theme::space::INSET, theme::space::S))
            .show(ui, |ui| draw(ui));
    });
    reply.meshes = ctx
        .tessellate(rendered.shapes, rendered.pixels_per_point)
        .into_iter()
        .filter_map(|shape| match shape.primitive {
            egui::epaint::Primitive::Mesh(mesh) => Some(Mesh {
                clip: shape.clip_rect,
                mesh,
            }),
            egui::epaint::Primitive::Callback(_) => None,
        })
        .collect();
    reply.textures = rendered
        .textures_delta
        .set
        .drain()
        .map(|(id, updates)| (id, updates.into_vec()))
        .collect();
    reply.free = rendered.textures_delta.free.drain().collect();
    reply.platform = rendered.platform_output;
    reply.text_focus = !frame.disabled && ctx.text_edit_focused();
    reply.keyboard_focus = !frame.disabled && ctx.egui_wants_keyboard_input();
    reply.repaint_ms = rendered
        .viewport_output
        .values()
        .map(|output| output.repaint_delay.as_millis().min(u64::MAX as u128) as u64)
        .min()
        .unwrap_or(u64::MAX);
    if ui_probe::enabled() {
        reply.controls = ui_probe::take(ctx);
    }
}
