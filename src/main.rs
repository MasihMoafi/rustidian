mod app;
mod callout_ui;
mod code_ui;
mod css_reader;
mod diagrams;
mod dictation_service;
mod dictation_wire;
mod editor_ui;
mod explorer_selection;
mod file_move_ui;
mod file_tree;
mod font_assets;
mod graph_animation;
mod graph_ui;
mod image_view;
#[cfg(unix)]
mod instance;
#[cfg(target_os = "macos")]
mod macos_menu;
#[cfg(target_os = "macos")]
mod macos_url;
mod math_inline;
mod math_ui;
mod media_ui;
mod note_embed_ui;
mod notices;
mod page_pan;
mod page_preview;
mod paged_ui;
#[allow(dead_code)] // Shared subprocess support; service binaries use Job.
mod plugin_job;
mod plugin_packages;
mod plugin_protocol;
mod plugin_repaint;
mod plugin_rpc;
mod plugin_settings;
mod plugin_surface;
mod plugins;
mod preview;
mod properties_ui;
mod read_aloud;
mod read_aloud_service;
mod read_aloud_wire;
mod recovery_ui;
mod session;
mod svg_loader;
mod syntax;
mod table_layout;
mod table_ui;
mod theme;
mod title_ui;
mod ui_probe;
mod vault_manager;
mod window;
mod workspace_ui;

use rustidian::phase_log;
use rustidian::vaults::resolve_input;
use std::{path::PathBuf, time::Instant};

/// Resolve an `obsidian://` or `rustidian://` CLI argument to the file or
/// folder it names, and the heading fragment when it names one.
fn resolve_cli_uri(uri: &str) -> Result<(PathBuf, Option<String>), String> {
    use rustidian::url_scheme::{ResolveContext, Resolved, resolve_str};
    let registered = rustidian::vaults::Vaults::open().ok();
    let roots: Vec<PathBuf> = registered
        .as_ref()
        .map(|list| list.roots().to_vec())
        .unwrap_or_default();
    let default = rustidian::vaults::default_vault();
    let current = rustidian::vaults::last_opened().map(|(root, _)| root);
    let context = ResolveContext {
        current_vault: current.as_deref().or(default.as_deref()),
        default_vault: default.as_deref(),
        registered: &roots,
    };
    match resolve_str(uri, &context)? {
        Resolved::Vault { root } => Ok((root, None)),
        Resolved::Note { path, fragment, .. } => Ok((path, fragment)),
    }
}

fn main() -> eframe::Result {
    phase_log::mark("process_start");
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--install-plugin")) {
        let result = std::env::args_os()
            .nth(2)
            .ok_or_else(|| "Pass an extracted plugin package directory".to_owned())
            .and_then(|path| {
                plugin_packages::install_with_settings(
                    &PathBuf::from(path),
                    plugin_settings::enable_installed,
                )
            });
        match result {
            Ok(id) => {
                println!("Installed {id}");
                return Ok(());
            }
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
    }
    let started = Instant::now();
    #[cfg(target_os = "linux")]
    if window::use_x11_for_drops(
        std::env::var_os("RUSTIDIAN_WAYLAND").is_some(),
        std::env::var_os("WAYLAND_DISPLAY").is_some(),
        std::env::var_os("DISPLAY").is_some(),
    ) {
        // SAFETY: this runs first in `main`, before any thread starts.
        unsafe { std::env::remove_var("WAYLAND_DISPLAY") };
        eprintln!("backend: X11 (file drops reach only X11 windows)");
    }
    let mut arguments = std::env::args_os().skip(1);
    let mut first = arguments.next();
    if first
        .as_deref()
        .is_some_and(|arg| arg == "--version" || arg == "-V")
    {
        println!("{} {}", rustidian::APP_NAME, env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if first
        .as_deref()
        .is_some_and(|arg| arg == "--help" || arg == "-h")
    {
        println!(
            "{} — native Markdown notebook and text editor\n\nUsage: rustidian [VAULT_FOLDER | FILE]\n       rustidian --check-vault VAULT_FOLDER\n       rustidian --install-plugin PACKAGE_FOLDER\n\nOpen Markdown, plain text and supported source-code files. RUSTIDIAN_DEFAULT_VAULT selects the default vault; otherwise opens the included demo vault. Ctrl+P opens commands.",
            rustidian::APP_NAME
        );
        return Ok(());
    }
    if first.as_deref() == Some(std::ffi::OsStr::new("--check-vault")) {
        let Some(root) = arguments.next() else {
            eprintln!("Pass a vault folder after --check-vault");
            std::process::exit(2);
        };
        match rustidian::vault::Vault::open(&PathBuf::from(root)) {
            Ok(vault) => {
                println!(
                    "vault={} notes={} index_us={} warnings={}",
                    vault.root.display(),
                    vault.notes.len(),
                    vault.index_time.as_micros(),
                    vault.warnings.len()
                );
                for warning in &vault.warnings {
                    eprintln!("{warning}");
                }
            }
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    let mut startup_fragment: Option<String> = None;
    if let Some(uri) = first
        .as_ref()
        .and_then(|arg| arg.to_str())
        .filter(|arg| rustidian::url_scheme::is_app_uri(arg))
    {
        match resolve_cli_uri(uri) {
            Ok((path, fragment)) => {
                first = Some(path.into_os_string());
                startup_fragment = fragment;
            }
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(2);
            }
        }
    }
    #[cfg(target_os = "macos")]
    macos_url::install();
    // Set once the window exists; launches handed over before then wait in
    // the queue for its first pass.
    #[cfg(unix)]
    let ui_context = std::sync::Arc::<std::sync::OnceLock<eframe::egui::Context>>::default();
    #[cfg(unix)]
    let launches = {
        let requested = first
            .as_ref()
            .map(|input| std::path::absolute(input).unwrap_or_else(|_| PathBuf::from(input)));
        match instance::launch(requested.as_deref(), startup_fragment.as_deref()) {
            instance::Launch::HandedOff => return Ok(()),
            instance::Launch::Serve(instance) => {
                let ui_context = ui_context.clone();
                Some(instance.serve(move || {
                    let opened = ui_context.get();
                    if let Some(ctx) = opened {
                        ctx.request_repaint();
                    }
                    opened.is_some()
                }))
            }
            instance::Launch::Alone => None,
        }
    };
    let default_vault = rustidian::vaults::default_vault();
    // Without a CLI target: env/saved default vault > last-opened vault > writable demo vault.
    let remembered = first
        .is_none()
        .then(rustidian::vaults::last_opened)
        .flatten();
    let launched_with_input = first.is_some();
    let input = first.map(PathBuf::from).unwrap_or_else(|| {
        rustidian::vaults::startup_vault(
            default_vault.as_deref(),
            remembered.as_ref().map(|(root, _)| root.as_path()),
            || {
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                {
                    let executable = std::env::current_exe().ok()?;
                    let catalog = rustidian::vaults::location()?;
                    match rustidian::vaults::bundled_demo_vault(&executable, catalog.parent()?) {
                        Ok(demo) => demo,
                        Err(error) => {
                            eprintln!("Cannot prepare the bundled demo vault: {error}");
                            std::process::exit(2);
                        }
                    }
                }
                #[cfg(not(any(target_os = "linux", target_os = "macos")))]
                None
            },
        )
        .unwrap_or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|executable| executable.parent().map(|parent| parent.join("demo-vault")))
                .filter(|vault| vault.is_dir())
                .unwrap_or_else(|| PathBuf::from("demo-vault"))
        })
    });
    let registered = if input.is_file() {
        rustidian::vaults::Vaults::open().ok()
    } else {
        None
    };
    let roots = registered.as_ref().map_or(&[][..], |list| list.roots());
    let (root, startup_document) = match resolve_input(&input, default_vault.as_deref(), roots) {
        Ok((root, document)) => {
            let page = document.or_else(|| {
                remembered
                    .as_ref()
                    .filter(|(remembered_root, _)| *remembered_root == root)
                    .and_then(|(_, page)| page.clone())
            });
            (root, page)
        }
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };
    // A CLI folder or vault URL is an explicit vault choice; a file, note URL or
    // argument-less startup keeps a removed pin removed.
    let startup_explicit = launched_with_input && startup_document.is_none();
    // macOS renders the bundle's Rustidian.icns inside the system tile and
    // derives the Dock icon from it; overriding it at runtime with the raw
    // transparent PNG drops the tile and enlarges the icon. An empty icon
    // suppresses eframe's default egui logo so the bundle icon stays. Linux
    // and Windows keep the bundled brand icon as the window icon.
    #[cfg(target_os = "macos")]
    let icon = eframe::egui::IconData::default();
    #[cfg(not(target_os = "macos"))]
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/brand/rustidian.png"))
        .expect("the bundled Rustidian brand icon is a valid PNG");
    let window_state = rustidian::paths::state_base()
        .map(|base| rustidian::paths::app_directory(&base).join("window.ron"));
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(rustidian::APP_NAME)
            .with_app_id("rustidian")
            .with_icon(std::sync::Arc::new(icon))
            // macOS keeps the native window frame (traffic lights, resize,
            // fullscreen); other platforms draw the custom title bar.
            .with_decorations(cfg!(target_os = "macos"))
            .with_inner_size([1380.0, 900.0])
            .with_min_inner_size([860.0, 560.0]),
        renderer: eframe::Renderer::Glow,
        persist_window: true,
        persistence_path: window_state,
        ..Default::default()
    };
    phase_log::mark("run_native_start");
    let result = eframe::run_native(
        rustidian::APP_NAME,
        options,
        Box::new(move |cc| {
            phase_log::mark("creation_closure");
            window::close_on_signals(cc.egui_ctx.clone());
            #[cfg(unix)]
            let _ = ui_context.set(cc.egui_ctx.clone());
            #[cfg(target_os = "macos")]
            macos_url::set_waker({
                let ctx = cc.egui_ctx.clone();
                move || ctx.request_repaint()
            });
            #[cfg(target_os = "macos")]
            macos_menu::set_waker({
                let ctx = cc.egui_ctx.clone();
                move || ctx.request_repaint()
            });
            let mut app = app::NotesApp::new(
                cc,
                &root,
                started,
                startup_document,
                startup_fragment,
                startup_explicit,
            );
            #[cfg(target_os = "macos")]
            {
                macos_menu::install();
                macos_menu::probe_installed();
            }
            #[cfg(unix)]
            {
                app.launches = launches;
            }
            Ok(Box::new(app))
        }),
    );
    // The socket file stays: the next launch finds nobody listening on it and
    // replaces it. Removing it here could remove a newer window's socket.
    // The window is gone; an agent that ignores SIGTERM still gets its SIGKILL.
    read_aloud_service::wait_for_closing();
    result
}
