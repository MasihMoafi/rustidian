//! Independently launched Agent package, using the same native canvas.
#![allow(dead_code)]
#[path = "../font_assets.rs"]
mod font_assets;
mod notices {
    use eframe::egui;
    fn id() -> egui::Id {
        egui::Id::unique("agent-status")
    }

    pub fn report(ctx: &egui::Context, message: impl Into<String>) {
        ctx.data_mut(|d| d.insert_temp(id(), message.into()));
    }

    pub fn take(ctx: &egui::Context) -> Option<String> {
        ctx.data_mut(|d| d.remove_temp(id()))
    }
}
#[path = "../plugin_protocol.rs"]
mod plugin_protocol;
#[path = "../plugin_repaint.rs"]
mod plugin_repaint;
#[path = "../svg_loader.rs"]
mod svg_loader;
#[path = "../terminal_ui.rs"]
mod terminal_ui;
#[allow(unused_imports)]
#[path = "../theme.rs"]
mod theme;
#[path = "../ui_probe.rs"]
mod ui_probe;

use eframe::egui;
use plugin_protocol::{Frame, Mesh, Painted, VERSION};
use std::io;

fn serve() -> Result<(), String> {
    let context = egui::Context::default();
    plugin_repaint::install(&context)?;
    theme::configure_input(&context);
    theme::install_fonts(&context);
    theme::install_icons(&context);
    let mut panel = terminal_ui::Panel::default();
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    loop {
        let mut frame: Frame = plugin_protocol::read(&mut input)?;
        if frame.protocol != VERSION {
            return Err("Unsupported plugin protocol".into());
        }
        let theme = if frame.style.visuals.dark_mode {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        context.set_theme(theme);
        context.set_style_of(theme, frame.style);
        theme::apply_button_outlines(&context, frame.button_outlines.unwrap_or(true));
        let selection = frame.selection.map(|[a, b]| {
            egui::text::CCursorRange::two(egui::text::CCursor::new(a), egui::text::CCursor::new(b))
        });
        terminal_ui::note_context(&context, &frame.vault, &frame.key.1, &frame.text, selection);
        if panel.running() {
            terminal_ui::write_note_context(&context, &frame.vault);
        }
        if frame.context_only {
            plugin_protocol::write(
                &mut output,
                &Painted {
                    protocol: VERSION,
                    sequence: frame.sequence,
                    ..Default::default()
                },
            )?;
            continue;
        }
        if frame.focus && !frame.disabled {
            panel.focus();
        }
        if frame.disabled {
            frame.input.events.retain(|event| {
                matches!(
                    event,
                    egui::Event::Key { pressed: false, .. }
                        | egui::Event::PointerButton { pressed: false, .. }
                        | egui::Event::PointerMoved(_)
                        | egui::Event::PointerGone
                )
            });
        } else {
            panel.raw_input(&context, &mut frame.input);
        }
        let font = frame.font.unwrap_or_else(|| egui::FontId::monospace(14.0));
        let mut rendered = context.run_ui(frame.input, |ui| {
            if frame.disabled {
                ui.disable();
            }
            panel.show(ui, &frame.vault, &font);
        });
        let meshes = context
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
        plugin_protocol::write(
            &mut output,
            &Painted {
                protocol: VERSION,
                sequence: frame.sequence,
                text: None,
                fallthrough: false,
                meshes,
                textures: std::mem::take(&mut rendered.textures_delta.set)
                    .into_iter()
                    .map(|(id, updates)| (id, updates.into_vec()))
                    .collect(),
                free: std::mem::take(&mut rendered.textures_delta.free)
                    .into_iter()
                    .collect(),
                platform: rendered.platform_output,
                text_focus: context.text_edit_focused(),
                keyboard_focus: context.egui_wants_keyboard_input(),
                fullscreen: panel.fullscreen,
                repaint_ms: rendered
                    .viewport_output
                    .values()
                    .map(|output| output.repaint_delay.as_millis().min(u64::MAX as u128) as u64)
                    .min()
                    .unwrap_or(u64::MAX),
                viewport_commands: rendered
                    .viewport_output
                    .values()
                    .flat_map(|output| output.commands.iter().cloned())
                    .collect(),
                notice: notices::take(&context),
                controls: ui_probe::take(&context),
            },
        )?;
    }
}
fn main() {
    if std::env::args().nth(1).as_deref() == Some("--plugin-check") {
        std::process::exit(
            if std::env::args()
                .nth(2)
                .and_then(|value| value.parse::<u32>().ok())
                == Some(plugin_protocol::VERSION)
            {
                0
            } else {
                1
            },
        );
    }
    let result = serve();
    rustidian::terminal::wait_for_closing();
    if let Err(error) = result {
        eprintln!("Agent: {error}");
        std::process::exit(1);
    }
}
