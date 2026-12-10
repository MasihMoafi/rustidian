//! Independently installed speech playback service.
#![allow(dead_code)]
#[path = "../font_assets.rs"]
mod font_assets;
#[path = "../notices.rs"]
mod notices;
#[path = "../plugin_job.rs"]
mod plugin_job;
#[path = "../plugin_protocol.rs"]
mod plugin_protocol;
#[path = "../read_aloud_runtime.rs"]
mod read_aloud;
#[path = "../read_aloud_service.rs"]
mod read_aloud_service;
#[path = "../read_aloud_wire.rs"]
mod read_aloud_wire;
#[path = "../svg_loader.rs"]
mod svg_loader;
#[allow(unused_imports)]
#[path = "../theme.rs"]
mod theme;
#[path = "../ui_probe.rs"]
mod ui_probe;
#[path = "../voice_worker.rs"]
mod voice_worker;
mod plugins {
    #[cfg(test)]
    pub(crate) fn lifecycle_test_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|error| error.into_inner())
    }
    pub fn agent_focus_id() -> eframe::egui::Id {
        eframe::egui::Id::unique("agent-terminal")
    }
}
use read_aloud_wire::{Reply, Request};

fn serve() -> Result<(), String> {
    let context = eframe::egui::Context::default();
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let result = (|| loop {
        let (protocol, sequence, request): (u32, u64, Request) = plugin_protocol::read(&mut input)?;
        if protocol != plugin_protocol::VERSION {
            return Err("Unsupported plugin protocol".into());
        }
        match request {
            Request::Speak(speech) => {
                read_aloud::configure(speech.settings, speech.route);
                read_aloud::speak(&context, speech.chunks);
            }
            Request::Speed(speed) => read_aloud::set_speed(speed),
            Request::Restart => read_aloud::restart_at_heard(&context),
            Request::Pause => read_aloud::toggle_pause(&context),
            Request::Stop => read_aloud::stop(&context),
            Request::Poll => {}
        }
        let mut status = read_aloud::status();
        status.error = read_aloud::take_error();
        let (setup, fallback) = context.data_mut(|data| {
            (
                data.remove_temp::<bool>(eframe::egui::Id::unique("voice-setup"))
                    .unwrap_or(false),
                data.remove_temp::<Vec<String>>(eframe::egui::Id::unique("voice-fallback-speech")),
            )
        });
        let reply = Reply {
            paused: status.paused_at.is_some(),
            status,
            setup,
            fallback,
        };
        plugin_protocol::write(&mut output, &(protocol, sequence, reply))?;
    })();
    read_aloud::shutdown();
    read_aloud::wait_for_closing();
    result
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
    if std::env::args().nth(1).as_deref() == Some(voice_worker::ARGUMENT) {
        std::process::exit(if voice_worker::serve().is_ok() { 0 } else { 1 });
    }
    if let Err(error) = serve() {
        eprintln!("Read aloud: {error}");
    }
}
