//! Online transcription service; the host owns the target note and insertion.
#![allow(dead_code)]
#[path = "../dictation.rs"]
mod dictation;
#[path = "../dictation_runtime.rs"]
mod dictation_runtime;
#[path = "../dictation_service.rs"]
mod dictation_service;
#[path = "../dictation_wire.rs"]
mod dictation_wire;
#[path = "../plugin_job.rs"]
mod plugin_job;
#[path = "../plugin_protocol.rs"]
mod plugin_protocol;
#[path = "../voice_worker.rs"]
mod voice_worker;
use dictation_service::Dictation;
use dictation_wire::{Reply, Request};

fn serve() -> Result<(), String> {
    let runtime = dictation_runtime::Runtime::default();
    let context = eframe::egui::Context::default();
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let result = (|| loop {
        let (protocol, sequence, request): (u32, u64, Request) = plugin_protocol::read(&mut input)?;
        if protocol != plugin_protocol::VERSION {
            return Err("Unsupported plugin protocol".into());
        }
        let error = match request {
            Request::Start(transcriber) => runtime.start(transcriber).err(),
            Request::Finish => {
                runtime.finish(context.clone());
                None
            }
            Request::Stop => {
                runtime.shutdown();
                None
            }
            Request::Poll => None,
        };
        let reply = Reply {
            available: runtime.available(),
            recording: runtime.recording(),
            transcribing: runtime.transcribing(),
            result: runtime.take_result(),
            error,
        };
        plugin_protocol::write(&mut output, &(protocol, sequence, reply))?;
    })();
    runtime.shutdown();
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
        eprintln!("Speech to text: {error}");
    }
}
