//! Read aloud with local Kokoro or Qwen: short pieces feed one continuous PCM player. The next piece
//! is voiced while the current one plays, and Stop ends both at
//! once. The voice runs in a Python worker on the GPU (see `assets/read-aloud`), which keeps
//! the model loaded between reads and leaves after 30 idle minutes to free the GPU.
//!
//! Paths come from `RUSTIDIAN_KOKORO_PYTHON`, `RUSTIDIAN_KOKORO_MODEL` and
//! `RUSTIDIAN_KOKORO_VOICES`; the voice and speed from `RUSTIDIAN_KOKORO_VOICE` (af_heart)
//! and `RUSTIDIAN_KOKORO_SPEED`. Settings → Read aloud can choose a hosted voice instead: the
//! user's own OpenRouter key (`rustidian::voice_account`).
use crate::read_aloud_service::{FloatingConfig, Status};
use base64::Engine as _;
use eframe::egui;
use rustidian::voice_account;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, mpsc};

#[path = "read_aloud/tempo.rs"]
mod tempo;
#[path = "read_aloud/worker.rs"]
mod worker;
use std::time::{Duration, Instant};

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
static SPEED: AtomicU32 = AtomicU32::new(0);

pub fn set_speed(speed: Option<f32>) {
    SPEED.store(speed.map_or(0, f32::to_bits), Ordering::SeqCst);
}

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

const WORKER: &str = include_str!("../assets/read-aloud/kokoro_worker.py");
const QWEN_WORKER: &str = include_str!("../assets/read-aloud/qwen_worker.py");
const SPEECH_TEXT: &str = include_str!("../assets/read-aloud/speech_text.py");
static LOCAL_QWEN: AtomicBool = AtomicBool::new(false);
/// The worker leaves after this long without a read, to give the GPU memory back.
const IDLE: Duration = Duration::from_secs(30 * 60);

struct Shared {
    session: AtomicU64,
    status: Mutex<Status>,
    /// Every sentence of the reading in progress, so a speed change can restart it.
    chunks: Mutex<Arc<Vec<String>>>,
    /// Set by a click on the player: the editor scrolls to the sentence being heard.
    jump: AtomicBool,
    floating: Mutex<FloatingConfig>,
    floating_dirty: AtomicBool,
    hosted: Mutex<Option<Arc<crate::plugin_job::Job>>>,
}

static SHARED: LazyLock<Shared> = LazyLock::new(|| Shared {
    session: AtomicU64::new(0),
    status: Mutex::new(Status::default()),
    chunks: Mutex::new(Arc::default()),
    jump: AtomicBool::new(false),
    floating: Mutex::new(FloatingConfig::default()),
    floating_dirty: AtomicBool::new(false),
    hosted: Mutex::new(None),
});
#[derive(Default)]
struct Services {
    active: Option<Arc<worker::Service>>,
    closing: Vec<Arc<worker::Service>>,
}

static SERVICES: LazyLock<Mutex<Services>> = LazyLock::new(|| Mutex::new(Services::default()));

fn service_for(session: Option<u64>) -> Result<Arc<worker::Service>, String> {
    let mut services = SERVICES.lock().unwrap_or_else(|e| e.into_inner());
    if session.is_some_and(|session| !current(session)) {
        return Err("Reading cancelled.".into());
    }
    services.closing.retain(|service| !service.is_finished());
    if let Some(service) = &services.active {
        return Ok(Arc::clone(service));
    }
    let service = Arc::new(worker::Service::start(
        worker_command,
        worker::Policy {
            startup: Duration::from_secs(60),
            reply: Duration::from_secs(60),
            idle: IDLE,
        },
    )?);
    services.active = Some(Arc::clone(&service));
    Ok(service)
}

fn service() -> Result<Arc<worker::Service>, String> {
    service_for(None)
}

fn existing_service() -> Option<Arc<worker::Service>> {
    SERVICES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .active
        .clone()
}

fn cancel_hosted() {
    if let Some(job) = SHARED
        .hosted
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    {
        job.cancel();
    }
}

fn hosted_speak(
    session: u64,
    route: &voice_account::Route,
    text: &str,
    speed: f32,
) -> Result<Vec<u8>, String> {
    let job = Arc::new(crate::plugin_job::Job::default());
    {
        let mut hosted = SHARED.hosted.lock().unwrap_or_else(|e| e.into_inner());
        if !current(session) {
            return Err("Reading cancelled.".into());
        }
        *hosted = Some(Arc::clone(&job));
    }
    let result = crate::voice_worker::speak(&job, route, text, speed);
    let mut hosted = SHARED.hosted.lock().unwrap_or_else(|e| e.into_inner());
    if hosted
        .as_ref()
        .is_some_and(|active| Arc::ptr_eq(active, &job))
    {
        *hosted = None;
    }
    if !current(session) {
        return Err("Reading cancelled.".into());
    }
    result
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(PathBuf::new, PathBuf::from)
}

fn configured(variable: &str, default: impl FnOnce() -> PathBuf) -> PathBuf {
    std::env::var_os(variable).map_or_else(default, PathBuf::from)
}

/// Prefer the pronunciation environment; retain the existing runtime overrides.
fn python() -> PathBuf {
    configured("RUSTIDIAN_KOKORO_PYTHON", || {
        let shared = home().join(".local/share/rustidian/voice-venv/bin/python");
        if shared.exists() {
            return shared;
        }
        let own = home().join(".local/share/rustidian/kokoro-venv/bin/python");
        if own.exists() {
            own
        } else {
            home().join(".local/share/elpis/kokoro-venv/bin/python")
        }
    })
}

fn model() -> PathBuf {
    configured("RUSTIDIAN_KOKORO_MODEL", || {
        home().join(".cache/hyperframes/tts/models/kokoro-v1.0.onnx")
    })
}

fn voices() -> PathBuf {
    configured("RUSTIDIAN_KOKORO_VOICES", || {
        home().join(".cache/hyperframes/tts/voices/voices-v1.0.bin")
    })
}

fn qwen_python() -> PathBuf {
    configured("RUSTIDIAN_QWEN_PYTHON", || {
        let accelerated = home().join(".local/share/rustidian/qwen-fast-venv/bin/python");
        if accelerated.exists() {
            return accelerated;
        }
        home().join(".local/share/rustidian/qwen-venv/bin/python")
    })
}

fn qwen_model() -> PathBuf {
    configured("RUSTIDIAN_QWEN_MODEL", || {
        home().join(".local/share/rustidian/models/Qwen3-TTS-12Hz-1.7B-CustomVoice")
    })
}

fn voice_settings() -> voice_account::Settings {
    voice_account::state_base()
        .map(|base| voice_account::Settings::load(&base))
        .unwrap_or_default()
}

fn select_local_engine(engine: voice_account::Engine) {
    let qwen = engine == voice_account::Engine::Qwen;
    if LOCAL_QWEN.swap(qwen, Ordering::SeqCst) != qwen
        && let Some(service) = existing_service()
    {
        service.reset();
    }
}

fn scratch() -> PathBuf {
    std::env::temp_dir().join(format!("rustidian-read-aloud-{}", std::process::id()))
}

/// Why the selected local engine cannot run here, if it cannot.
fn unavailable_for(engine: voice_account::Engine) -> Option<String> {
    let (name, paths) = if engine == voice_account::Engine::Qwen {
        let model = qwen_model();
        (
            "Qwen",
            vec![
                qwen_python(),
                model.join("model.safetensors"),
                model.join("speech_tokenizer/model.safetensors"),
            ],
        )
    } else {
        ("Kokoro", vec![python(), model(), voices()])
    };
    let missing: Vec<String> = paths
        .into_iter()
        .filter(|path| !path.exists())
        .map(|path| path.display().to_string())
        .collect();
    (!missing.is_empty())
        .then(|| format!("Read aloud needs {name}: missing {}", missing.join(", ")))
}

fn worker_command() -> Result<Command, String> {
    let folder = scratch();
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let qwen = LOCAL_QWEN.load(Ordering::SeqCst);
    let script = folder.join(if qwen {
        "qwen_worker.py"
    } else {
        "kokoro_worker.py"
    });
    std::fs::write(&script, if qwen { QWEN_WORKER } else { WORKER })
        .map_err(|error| error.to_string())?;
    std::fs::write(folder.join("speech_text.py"), SPEECH_TEXT)
        .map_err(|error| error.to_string())?;
    let mut command = Command::new(if qwen { qwen_python() } else { python() });
    command.arg("-u").arg(script);
    if qwen {
        command.arg(qwen_model());
    } else {
        command.arg(model()).arg(voices());
    }
    command
        .env_remove("RUSTIDIAN_KOKORO_LIBS")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Ok(command)
}

/// Only the producer waits; cancellation and exit never wait on this receiver.
fn synthesize(
    text: &str,
    speed: Option<f32>,
    session: u64,
    epoch: u64,
    voice: &str,
    mut emit: impl FnMut(Vec<u8>) -> Result<(), String>,
) -> Result<(), String> {
    if !current(session) {
        return Err("Reading cancelled.".into());
    }
    let service = service_for(Some(session))?;
    let mut request = serde_json::json!({"text": text, "voice": voice});
    if let Some(speed) = speed {
        request["speed"] = speed.into();
    }
    let replies = service.submit(epoch, Some(request));
    let mut emitted = false;
    for message in replies {
        if !current(session) {
            return Err("Reading cancelled.".into());
        }
        let message = message?;
        if let Some(device) = message["device"].as_str() {
            SHARED
                .status
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .device = Some(device.into());
        }
        if message["ok"] != true {
            return Err(message["error"]
                .as_str()
                .unwrap_or("The voice could not say this.")
                .into());
        }
        if message["done"] == true {
            break;
        }
        if message["rate"].as_u64() != Some(24_000) {
            return Err("The voice returned an unsupported sample rate.".into());
        }
        let pcm = base64::engine::general_purpose::STANDARD
            .decode(message["pcm"].as_str().unwrap_or(""))
            .map_err(|error| error.to_string())?;
        if !pcm.is_empty() {
            emit(pcm)?;
            emitted = true;
        }
    }
    if emitted {
        Ok(())
    } else {
        Err("The voice returned no audio.".into())
    }
}

fn current(session: u64) -> bool {
    SHARED.session.load(Ordering::SeqCst) == session
}

fn update(ctx: &egui::Context, session: u64, change: impl FnOnce(&mut Status)) {
    let mut status = SHARED.status.lock().unwrap_or_else(|e| e.into_inner());
    if current(session) {
        change(&mut status);
        ctx.request_repaint();
    }
}

/// Warm the selected local model when the pointer reaches a speaker; reading a note
/// without using its speakers does not load a voice model.
pub fn warm_up() {
    let settings = voice_settings();
    if status().active || settings.engine == voice_account::Engine::OpenRouter {
        return;
    }
    select_local_engine(settings.engine);
    if unavailable_for(settings.engine).is_none()
        && let Ok(service) = service()
    {
        let _ = service.submit(service.epoch(), None);
    }
}

/// Read a selection through one continuous mono PCM player.
pub fn speak(ctx: &egui::Context, chunks: Vec<String>) {
    start(ctx, Arc::new(chunks), 0, true);
}

/// Start the current reading again at the sentence being heard, so a new speed is heard at
/// once rather than after the sentences already voiced at the old one.
fn restart_at_heard(ctx: &egui::Context) {
    let status = status();
    if status.active {
        let chunks = SHARED
            .chunks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        start(ctx, chunks, status.index.saturating_sub(1), false);
    }
}

/// Read `chunks` from index `first`; `saved_speed` takes the speed from the saved settings
/// (a restart keeps the speed just chosen, which may not be saved yet).
fn start(ctx: &egui::Context, chunks: Arc<Vec<String>>, first: usize, saved_speed: bool) {
    let session = SHARED.session.fetch_add(1, Ordering::SeqCst) + 1;
    cancel_hosted();
    if status().active
        && let Some(service) = existing_service()
    {
        service.cancel();
    }
    if first >= chunks.len() {
        return;
    }
    let settings = voice_settings();
    if settings.engine == voice_account::Engine::Qwen
        && let Some(error) = unavailable_for(settings.engine)
    {
        stop(ctx);
        crate::notices::report(ctx, error);
        return;
    }
    if saved_speed {
        set_speed(settings.speed);
    }
    let choice = voice_account::choose_engine(
        settings.engine,
        unavailable_for(settings.engine).is_none(),
        settings.selected_account().is_some(),
    );
    if matches!(
        choice,
        voice_account::VoiceChoice::Setup | voice_account::VoiceChoice::OfferHosted
    ) {
        let mut status = SHARED.status.lock().unwrap_or_else(|e| e.into_inner());
        status.active = false;
        status.preparing = false;
        status.error = None;
        drop(status);
        ctx.data_mut(|data| match choice {
            voice_account::VoiceChoice::Setup => {
                data.insert_temp(egui::Id::unique("voice-setup"), true);
            }
            voice_account::VoiceChoice::OfferHosted => {
                data.insert_temp(
                    egui::Id::unique("voice-fallback-speech"),
                    chunks[first..].to_vec(),
                );
            }
            _ => unreachable!(),
        });
        ctx.request_repaint();
        return;
    }
    let hosted = choice == voice_account::VoiceChoice::Hosted;
    let qwen = !hosted && settings.engine == voice_account::Engine::Qwen;
    let local_voice = if qwen {
        settings.qwen_voice.clone()
    } else {
        settings.kokoro_voice.clone()
    };
    if !hosted {
        select_local_engine(settings.engine);
    }
    let epoch = service().map_or(0, |service| service.epoch());
    {
        let mut status = SHARED.status.lock().unwrap_or_else(|e| e.into_inner());
        let device = status.device.take();
        let origin = if saved_speed { session } else { status.origin };
        *status = Status {
            active: true,
            paused_at: (!saved_speed && status.paused_at.is_some()).then(Instant::now),
            paused_for: Duration::ZERO,
            index: first + 1,
            total: chunks.len(),
            current: chunks[first].clone(),
            preparing: true,
            error: None,
            device,
            session,
            origin,
        };
    }
    *SHARED.chunks.lock().unwrap_or_else(|e| e.into_inner()) = Arc::clone(&chunks);
    ctx.request_repaint();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let result = (|| -> Result<(), String> {
            let route = if hosted {
                Some(settings.route(voice_account::Stores::app())?)
            } else {
                None
            };
            let chosen = std::env::var("RUSTIDIAN_READ_ALOUD_PLAYER").ok();
            let programs: Vec<&str> = chosen
                .as_deref()
                .map_or_else(|| vec!["pw-play", "paplay", "aplay"], |p| vec![p]);
            let mut player = programs
                .iter()
                .find_map(|program| {
                    let mut command = Command::new(program);
                    if chosen.is_some() {
                        command.args([
                            "--raw",
                            "--rate",
                            "24000",
                            "--channels",
                            "1",
                            "--format",
                            "s16le",
                        ]);
                    } else if *program == "pw-play" {
                        command.args([
                            "--raw",
                            "--rate",
                            "24000",
                            "--channels",
                            "1",
                            "--format",
                            "s16",
                        ]);
                        command.arg("-");
                    } else if *program == "paplay" {
                        command.args(["--raw", "--rate=24000", "--channels=1", "--format=s16le"]);
                    } else {
                        command.args(["-t", "raw", "-r", "24000", "-c", "1", "-f", "S16_LE"]);
                    }
                    command
                        .stdin(Stdio::piped())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                        .ok()
                })
                .ok_or("No audio player (pw-play, paplay or aplay) is installed.")?;
            let mut input = player.stdin.take().ok_or("The player has no input")?;
            #[cfg(target_os = "linux")]
            let _ = rustix::pipe::fcntl_setpipe_size(&input, 4096);
            let player = Arc::new(Mutex::new(player));
            let watcher = Arc::clone(&player);
            let done = Arc::new(AtomicBool::new(false));
            let watching = Arc::clone(&done);
            // When each written sentence starts to be heard: the player holds audio written
            // ahead, so the bar and the underline follow this clock, not the writes.
            let heard: Arc<Mutex<std::collections::VecDeque<(Instant, usize, String)>>> =
                Arc::default();
            let schedule = Arc::clone(&heard);
            let monitor_ctx = ctx.clone();
            let monitor = std::thread::spawn(move || {
                let mut player_paused = false;
                while !watching.load(Ordering::SeqCst) {
                    if !current(session) {
                        let _ = watcher.lock().unwrap_or_else(|e| e.into_inner()).kill();
                        break;
                    }
                    let (paused, now) = {
                        let status = SHARED.status.lock().unwrap_or_else(|e| e.into_inner());
                        (status.paused_at.is_some(), status.playback_time())
                    };
                    if paused != player_paused {
                        // The player owns buffered PCM even after the last sentence was written.
                        let mut child = watcher.lock().unwrap_or_else(|e| e.into_inner());
                        if matches!(child.try_wait(), Ok(None))
                            && let Ok(pid) = i32::try_from(child.id())
                            && let Some(pid) = rustix::process::Pid::from_raw(pid)
                        {
                            use rustix::process::Signal;
                            let signal = if paused { Signal::STOP } else { Signal::CONT };
                            let _ = rustix::process::kill_process(pid, signal);
                        }
                        player_paused = paused;
                    }
                    let due = {
                        let mut queue = schedule.lock().unwrap_or_else(|e| e.into_inner());
                        let mut due = None;
                        while queue
                            .front()
                            .is_some_and(|(at, _, _)| !paused && *at <= now)
                        {
                            due = queue.pop_front();
                        }
                        due
                    };
                    if let Some((_, index, text)) = due {
                        update(&monitor_ctx, session, |status| {
                            status.index = index + 1;
                            status.current = text;
                            status.preparing = false;
                        });
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
            let (sender, receiver) = mpsc::sync_channel(1);
            let producer = std::thread::spawn(move || {
                for (index, text) in chunks.iter().enumerate().skip(first) {
                    if !current(session) {
                        return;
                    }
                    let bits = SPEED.load(Ordering::SeqCst);
                    let speed = (bits != 0).then(|| f32::from_bits(bits));
                    let mut emit = |pcm: Vec<u8>| {
                        sender
                            .send((index, text.clone(), Ok(pcm)))
                            .map_err(|_| "Reading cancelled.".to_owned())
                    };
                    let result = (|| match &route {
                        Some(route) => {
                            let wav = hosted_speak(session, route, text, effective_speed(speed))?;
                            emit(wav.get(44..).ok_or("Invalid hosted audio")?.to_vec())
                        }
                        None => {
                            synthesize(text, Some(1.0), session, epoch, &local_voice, &mut emit)
                        }
                    })();
                    if !current(session) {
                        return;
                    }
                    if let Err(error) = result {
                        let _ = sender.send((index, text.clone(), Err(error)));
                        return;
                    }
                }
            });
            let played = (|| -> Result<(), String> {
                let mut audio_end = status().playback_time();
                let mut tempo: Option<tempo::Tempo> = None;
                let mut scheduled = None;
                for (index, text, pcm) in receiver {
                    if !current(session) {
                        break;
                    }
                    // The producer can prepare the next sentence while this one plays.
                    // Read speed between short writes, so buffered sentences also change immediately.
                    for part in pcm?.chunks(4096) {
                        if !current(session) {
                            break;
                        }
                        let mut pcm = part.to_vec();
                        if !hosted {
                            let bits = SPEED.load(Ordering::SeqCst);
                            let speed = effective_speed((bits != 0).then(|| f32::from_bits(bits)));
                            if tempo.is_none() && speed != 1.0 {
                                tempo = Some(tempo::Tempo::new(24_000, speed)?);
                            }
                            if let Some(tempo) = &mut tempo {
                                tempo.speed(speed);
                                pcm = tempo.process(&pcm)?;
                            }
                        }
                        if pcm.is_empty() {
                            continue;
                        }
                        // 24 kHz mono, two bytes a sample.
                        // Bound backend buffering to one short write ahead of the clock.
                        let now = loop {
                            if !current(session) {
                                return Ok(());
                            }
                            {
                                let status =
                                    SHARED.status.lock().unwrap_or_else(|e| e.into_inner());
                                let now = status.playback_time();
                                if status.paused_at.is_none()
                                    && audio_end <= now + Duration::from_millis(85)
                                {
                                    break now;
                                }
                            }
                            std::thread::sleep(Duration::from_millis(10));
                        };
                        let begins = audio_end.max(now);
                        audio_end = begins + Duration::from_secs_f64(pcm.len() as f64 / 48_000.0);
                        if scheduled != Some(index) {
                            heard.lock().unwrap_or_else(|e| e.into_inner()).push_back((
                                begins,
                                index,
                                text.clone(),
                            ));
                            scheduled = Some(index);
                        }
                        input
                            .write_all(&pcm)
                            .map_err(|error| format!("Audio player stopped: {error}"))?;
                    }
                }
                if let Some(tempo) = &mut tempo {
                    input
                        .write_all(&tempo.finish()?)
                        .map_err(|error| error.to_string())?;
                }
                Ok(())
            })();
            drop(input);
            let _ = producer.join();
            // Poll instead of waiting under the mutex, so Stop can kill a draining player.
            let exit = loop {
                let result = player.lock().unwrap_or_else(|e| e.into_inner()).try_wait();
                match result {
                    Ok(Some(exit)) => break Ok(exit),
                    Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                    Err(error) => break Err(error),
                }
            };
            done.store(true, Ordering::SeqCst);
            let _ = monitor.join();
            played?;
            if current(session) && !exit.map_err(|e| e.to_string())?.success() {
                return Err("The audio player failed.".into());
            }
            Ok(())
        })();
        update(&ctx, session, |status| {
            if let Err(error) = result {
                status.error = Some(error);
            }
            status.active = false;
            status.preparing = false;
        });
    });
}

fn toggle_pause(ctx: &egui::Context) {
    let mut status = SHARED.status.lock().unwrap_or_else(|e| e.into_inner());
    if status.active {
        if let Some(at) = status.paused_at.take() {
            status.paused_for += at.elapsed();
        } else {
            status.paused_at = Some(Instant::now());
        }
        ctx.request_repaint();
    }
}

/// Leave Space to text fields, open menus and the embedded terminal.
pub fn space_shortcut(ctx: &egui::Context) {
    if !SHARED
        .status
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .active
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

/// Stop reading at once: the sentence playing and the ones being voiced.
pub fn stop(ctx: &egui::Context) {
    SHARED.session.fetch_add(1, Ordering::SeqCst);
    cancel_hosted();
    if let Some(service) = existing_service() {
        service.cancel();
    }
    let mut status = SHARED.status.lock().unwrap_or_else(|e| e.into_inner());
    status.active = false;
    status.preparing = false;
    ctx.request_repaint();
}

pub fn status() -> Status {
    SHARED
        .status
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// The exit callback only requests cancellation. Reaping stays outside the UI.
pub fn shutdown() {
    SHARED.session.fetch_add(1, Ordering::SeqCst);
    cancel_hosted();
    SELECTION.lock().unwrap_or_else(|e| e.into_inner()).clear();
    let mut status = SHARED.status.lock().unwrap_or_else(|e| e.into_inner());
    status.active = false;
    status.preparing = false;
    status.current.clear();
    status.index = 0;
    status.total = 0;
    status.error = None;
    drop(status);
    *SHARED.chunks.lock().unwrap_or_else(|e| e.into_inner()) = Arc::default();
    SHARED.jump.store(false, Ordering::SeqCst);
    let mut services = SERVICES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(service) = services.active.take() {
        service.shutdown();
        services.closing.push(service);
    }
}

pub fn wait_for_closing() {
    let mut services = SERVICES.lock().unwrap_or_else(|e| e.into_inner());
    let mut closing = std::mem::take(&mut services.closing);
    if let Some(service) = services.active.take() {
        closing.push(service);
    }
    drop(services);
    for service in closing {
        let _ = service.wait_shutdown(Duration::from_secs(2));
    }
    let _ = std::fs::remove_dir_all(scratch());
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
    if SHARED.floating_dirty.load(Ordering::SeqCst) {
        return;
    }
    let mut cfg = SHARED.floating.lock().unwrap_or_else(|e| e.into_inner());
    cfg.hidden = settings.floating_button_hidden;
    cfg.pinned = settings.floating_button_pinned;
    cfg.pos = settings.floating_button_pos;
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
            let mut cfg = SHARED.floating.lock().unwrap_or_else(|e| e.into_inner());
            cfg.hidden = true;
            SHARED.floating_dirty.store(true, Ordering::SeqCst);
            ui.close();
        }
    });
    let pressed = speaker_pressed(ui, &response, rect);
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
    SHARED
        .status
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .error
        .take()
}

/// Whether speech is playing this frame.
pub fn player_visible() -> bool {
    let status = status();
    status.active
}

/// The player: Stop, which sentence is playing, and its words, in the strip under `area`.
pub fn player_bar(ctx: &egui::Context, area: egui::Rect, speed: &mut Option<f32>) -> bool {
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
