//! Translate customized chords before the normal command handlers run.
use super::*;
use rustidian::commands::{ALL, Command};
use std::collections::BTreeMap;
type Bindings = BTreeMap<String, String>;

fn bindings(ctx: &egui::Context) -> Bindings {
    let mut map = theme::preferences::read(ctx, "hotkeys", Bindings::new());
    for (old, new) in [
        ("Ctrl+Alt+Up", "Alt+PageUp"),
        ("Ctrl+Alt+Down", "Alt+PageDown"),
    ] {
        if let Some(value) = map.remove(old) {
            map.entry(new.into()).or_insert(value);
        }
    }
    map
}

fn capture_id() -> egui::Id {
    egui::Id::unique("capture-hotkey")
}

/// The Command palette hint is not a registry command; its shortcut lives
/// here so the rendered hint and the binding it shows stay in step.
pub(super) const PALETTE_SHORTCUT: &str = "Ctrl+P";

/// Render a shortcut for the platform: macOS shows the primary modifier as
/// Command with the standard key symbols (⌘ ⇧ ⌥); other platforms keep the
/// stored `Ctrl+…` spelling.
pub(crate) fn display(spec: &str) -> String {
    display_for(spec, cfg!(target_os = "macos"))
}

fn display_for(spec: &str, macos: bool) -> String {
    if !macos {
        return spec.to_owned();
    }
    let Some((modifiers, key)) = chord(spec) else {
        return spec.to_owned();
    };
    // `chord` reads `Ctrl` as both Control and Command so one spec matches
    // on every platform; on macOS the primary modifier is Command. Tab
    // switching keeps physical Control because the system owns Command-Tab.
    let physical_control = key == Key::Tab;
    let modifiers = egui::Modifiers {
        alt: modifiers.alt,
        ctrl: physical_control && modifiers.ctrl,
        shift: modifiers.shift,
        mac_cmd: false,
        command: !physical_control && modifiers.ctrl,
    };
    egui::KeyboardShortcut::new(modifiers, key).format(&egui::ModifierNames::SYMBOLS, true)
}

pub(crate) fn label(ctx: &egui::Context, command: &Command) -> String {
    let shortcut = bindings(ctx)
        .remove(command.shortcut)
        .unwrap_or_else(|| command.shortcut.to_owned());
    display(&shortcut)
}

/// Whether the command's default shortcut has been replaced by a custom chord.
#[cfg(target_os = "macos")]
pub(super) fn overridden(ctx: &egui::Context, shortcut: &str) -> bool {
    bindings(ctx).contains_key(shortcut)
}

fn chord(spec: &str) -> Option<(egui::Modifiers, Key)> {
    let mut m = egui::Modifiers::NONE;
    let mut parts = spec.split('+');
    let key = Key::from_name(parts.next_back()?)?;
    for part in parts {
        match part {
            "Ctrl" => {
                m.ctrl = true;
                m.command = true;
            }
            "Shift" => m.shift = true,
            "Alt" => m.alt = true,
            _ => return None,
        }
    }
    Some((m, key))
}

/// The primary shortcut modifier on this platform: Command on macOS, Control
/// elsewhere.
fn primary(m: egui::Modifiers, macos: bool) -> bool {
    if macos { m.command } else { m.ctrl }
}

/// Whether a pressed key event matches a stored `Ctrl+…` shortcut spec. On
/// macOS the spec's `Ctrl` is the Command key, as in the command handlers —
/// except tab switching, which stays on physical Control because the system
/// owns Command-Tab.
fn chord_matches(pressed: egui::Modifiers, key: Key, spec: &str, macos: bool) -> bool {
    let Some((spec_modifiers, spec_key)) = chord(spec) else {
        return false;
    };
    if spec_key != key {
        return false;
    }
    let primary_pressed = if macos && spec_key == Key::Tab {
        pressed.ctrl
    } else {
        primary(pressed, macos)
    };
    spec_modifiers.alt == pressed.alt
        && spec_modifiers.shift == pressed.shift
        && spec_modifiers.ctrl == primary_pressed
}

fn name(m: egui::Modifiers, k: Key) -> String {
    format!(
        "{}{}{}{}",
        if primary(m, cfg!(target_os = "macos")) {
            "Ctrl+"
        } else {
            ""
        },
        if m.shift { "Shift+" } else { "" },
        if m.alt { "Alt+" } else { "" },
        k.name()
    )
}

pub(super) fn edit(ui: &mut egui::Ui, command: &Command) {
    let ctx = ui.ctx().clone();
    let mut map = bindings(&ctx);
    let default = command.shortcut;
    let capturing = ctx.data(|d| d.get_temp::<String>(capture_id()).as_deref() == Some(default));
    if map.contains_key(default) && ui.button("Reset").clicked() {
        map.remove(default);
        let result = theme::preferences::write(&ctx, "hotkeys", map);
        ctx.data_mut(|d| {
            d.remove::<String>(capture_id());
            d.insert_temp(
                capture_id().with("error"),
                result.err().map(|e| e.to_string()).unwrap_or_default(),
            );
        });
    }
    let button = ui.button(if capturing {
        "Press keys…".into()
    } else {
        label(&ctx, command)
    });
    crate::ui_probe::record(&ctx, format!("hotkey:{default}"), button.rect);
    if button.clicked() {
        ctx.data_mut(|d| {
            d.insert_temp(capture_id(), default.to_owned());
            d.remove::<String>(capture_id().with("error"));
        });
    }
    if capturing {
        let error = ctx
            .data(|d| d.get_temp::<String>(capture_id().with("error")))
            .unwrap_or_default();
        if !error.is_empty() {
            ui.label(error);
        }
    }
}

fn assign(
    ctx: &egui::Context,
    default: &str,
    m: egui::Modifiers,
    key: Key,
    voice: &str,
) -> Result<(), String> {
    let macos = cfg!(target_os = "macos");
    let mut map = bindings(ctx);
    let value = name(m, key);
    let primary_pressed = primary(m, macos);
    if !primary_pressed && !m.alt
        || macos && m.ctrl
        || primary_pressed
            && m.alt
            && !matches!(
                key,
                Key::ArrowUp
                    | Key::ArrowDown
                    | Key::ArrowLeft
                    | Key::ArrowRight
                    | Key::Home
                    | Key::End
                    | Key::PageUp
                    | Key::PageDown
            )
    {
        return Err(if macos {
            "Use Command or Option.".into()
        } else {
            "Use Ctrl or Alt. Reserve AltGr for typing.".into()
        });
    }
    let used = ALL
        .iter()
        .any(|c| c.shortcut != default && chord_matches(m, key, c.shortcut, macos))
        || map.iter().any(|(k, v)| k != default && v == &value)
        || chord_matches(m, key, voice, macos)
        || [
            "Ctrl+Alt+Up",
            "Ctrl+Alt+Down",
            "Ctrl+C",
            "Ctrl+V",
            "Ctrl+X",
            "Ctrl+Z",
            "Ctrl+Y",
            "Ctrl+Shift+Z",
            "Ctrl+A",
            "Ctrl+B",
            "Ctrl+I",
            "Ctrl+U",
            "Ctrl+K",
            "Ctrl+H",
            "Ctrl+J",
            "Ctrl+L",
            "Ctrl+P",
            "Ctrl+Q",
            "Ctrl+F",
            "Ctrl+Shift+F",
            "Ctrl+Left",
            "Ctrl+Right",
            "Ctrl+Up",
            "Ctrl+Down",
            "Alt+Up",
            "Alt+Down",
            "Ctrl+Home",
            "Ctrl+End",
            "Ctrl+Backspace",
            "Ctrl+Delete",
            "Ctrl+Enter",
            "Alt+Left",
            "Alt+Right",
        ]
        .contains(&value.as_str());
    if used {
        return Err("Already in use".into());
    }
    if chord_matches(m, key, default, macos) {
        map.remove(default);
    } else {
        map.insert(default.into(), value);
    }
    theme::preferences::write(ctx, "hotkeys", map).map_err(|e| e.to_string())
}

pub(super) fn capture(ctx: &egui::Context, active: bool, voice: &str) -> bool {
    let Some(default) = ctx.data(|d| d.get_temp::<String>(capture_id())) else {
        return false;
    };
    if !active || ctx.input(|i| i.pointer.any_pressed()) {
        ctx.data_mut(|d| d.remove::<String>(capture_id()));
        return false;
    }
    let event = ctx.input_mut(|i| {
        let event = i.events.iter().find_map(|e| match e {
            egui::Event::Key {
                key:
                    Key::ShiftLeft
                    | Key::ShiftRight
                    | Key::ControlLeft
                    | Key::ControlRight
                    | Key::AltLeft
                    | Key::AltRight
                    | Key::SuperLeft
                    | Key::SuperRight,
                ..
            } => None,
            egui::Event::Key {
                key,
                modifiers,
                pressed: true,
                repeat: false,
                ..
            } => Some((*modifiers, *key)),
            _ => None,
        });
        i.events.retain(|e| {
            !matches!(
                e,
                egui::Event::Key { .. }
                    | egui::Event::Text(_)
                    | egui::Event::Cut
                    | egui::Event::Copy
                    | egui::Event::Paste(_)
            )
        });
        event
    });
    if let Some((m, key)) = event {
        let error = if key == Key::Escape {
            None
        } else {
            assign(ctx, &default, m, key, voice).err()
        };
        ctx.data_mut(|d| {
            if let Some(error) = error {
                d.insert_temp(capture_id().with("error"), error);
            } else {
                d.remove::<String>(capture_id());
            }
        });
    }
    true
}

pub(super) fn translate(ctx: &egui::Context) {
    if !ctx.input(|i| {
        i.events
            .iter()
            .any(|e| matches!(e, egui::Event::Key { .. }))
    }) {
        return;
    }
    let map = bindings(ctx);
    if map.is_empty() {
        return;
    }
    let macos = cfg!(target_os = "macos");
    ctx.input_mut(|i| {
        i.events.retain_mut(|event| {
            let egui::Event::Key { key, modifiers, .. } = event else {
                return true;
            };
            for (original, custom) in &map {
                if chord_matches(*modifiers, *key, custom, macos)
                    && let Some((m, k)) = chord(original)
                {
                    *modifiers = m;
                    *key = k;
                    return true;
                }
            }
            !map.keys()
                .any(|spec| chord_matches(*modifiers, *key, spec, macos))
        })
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustidian::commands::ALL;

    /// The macOS label built straight from the shortcut spec in egui's symbol
    /// order: Control, Shift, Option, Command. Tab switching stays on Control.
    fn expected_mac(spec: &str) -> String {
        let mut parts: Vec<&str> = spec.split('+').collect();
        let key = Key::from_name(parts.pop().expect("a key")).expect("a known key");
        let mut label = String::new();
        if parts.contains(&"Ctrl") && key == Key::Tab {
            label.push('⌃');
        }
        if parts.contains(&"Shift") {
            label.push('⇧');
        }
        if parts.contains(&"Alt") {
            label.push('⌥');
        }
        if parts.contains(&"Ctrl") && key != Key::Tab {
            label.push('⌘');
        }
        label.push_str(key.symbol_or_name());
        label
    }

    #[test]
    fn shortcut_hints_match_their_bindings() {
        for command in ALL.iter().filter(|command| !command.shortcut.is_empty()) {
            chord(command.shortcut)
                .unwrap_or_else(|| panic!("{} has an unreadable shortcut", command.name));
            let mac = display_for(command.shortcut, true);
            assert_eq!(mac, expected_mac(command.shortcut), "{}", command.name);
            assert!(
                !mac.contains("Ctrl"),
                "{} shows Ctrl on macOS",
                command.name
            );
            assert_eq!(
                display_for(command.shortcut, false),
                command.shortcut,
                "{} changed off macOS",
                command.name
            );
        }
    }

    #[test]
    fn file_action_hints_match_the_picker_shortcuts() {
        let (open_file, key) = chord(rustidian::commands::OPEN_FILE_SHORTCUT).unwrap();
        assert_eq!(key, Key::O);
        assert!(open_file.matches_logically(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT));
        assert_eq!(
            display_for(rustidian::commands::OPEN_FILE_SHORTCUT, true),
            "⇧⌘O"
        );
        let (open_folder, key) = chord(rustidian::commands::OPEN_FOLDER_SHORTCUT).unwrap();
        assert_eq!(key, Key::O);
        assert!(open_folder.matches_logically(egui::Modifiers::COMMAND | egui::Modifiers::ALT));
        assert_eq!(
            display_for(rustidian::commands::OPEN_FOLDER_SHORTCUT, true),
            "⌥⌘O"
        );
    }

    #[test]
    fn file_menu_labels_use_the_formatted_shortcuts() {
        let ctx = egui::Context::default();
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::unique(("appearance-preference", "hotkeys")),
                Bindings::new(),
            );
        });
        let macos = cfg!(target_os = "macos");
        for (name, shortcut) in [
            (
                rustidian::commands::OPEN_FILE,
                rustidian::commands::OPEN_FILE_SHORTCUT,
            ),
            (
                rustidian::commands::OPEN_FOLDER,
                rustidian::commands::OPEN_FOLDER_SHORTCUT,
            ),
        ] {
            let command = ALL
                .iter()
                .find(|command| command.name == name)
                .unwrap_or_else(|| panic!("{name} is a command"));
            assert_eq!(label(&ctx, command), display_for(shortcut, macos), "{name}");
        }
    }

    #[test]
    fn palette_hint_shows_command_on_macos() {
        assert_eq!(display_for(PALETTE_SHORTCUT, true), "⌘P");
        assert_eq!(display_for(PALETTE_SHORTCUT, false), "Ctrl+P");
    }

    #[test]
    fn tab_switching_keeps_control_on_macos() {
        assert_eq!(display_for("Ctrl+Tab", true), "⌃Tab");
        assert_eq!(display_for("Ctrl+Shift+Tab", true), "⌃⇧Tab");
        assert_eq!(display_for("Ctrl+Tab", false), "Ctrl+Tab");
    }

    #[test]
    fn macos_chords_match_the_command_key() {
        let cmd = egui::Modifiers {
            command: true,
            mac_cmd: true,
            ..egui::Modifiers::NONE
        };
        let physical_ctrl = egui::Modifiers {
            ctrl: true,
            ..egui::Modifiers::NONE
        };
        let linux_ctrl = egui::Modifiers {
            ctrl: true,
            command: true,
            ..egui::Modifiers::NONE
        };
        assert!(chord_matches(cmd, Key::K, "Ctrl+K", true));
        assert!(!chord_matches(physical_ctrl, Key::K, "Ctrl+K", true));
        assert!(chord_matches(linux_ctrl, Key::K, "Ctrl+K", false));
        assert!(!chord_matches(cmd, Key::K, "Ctrl+K", false));
        let cmd_shift = egui::Modifiers {
            command: true,
            mac_cmd: true,
            shift: true,
            ..egui::Modifiers::NONE
        };
        assert!(chord_matches(cmd_shift, Key::N, "Ctrl+Shift+N", true));
        assert!(!chord_matches(cmd, Key::N, "Ctrl+Shift+N", true));
    }

    #[test]
    fn macos_tab_chords_match_physical_control() {
        let physical_ctrl = egui::Modifiers {
            ctrl: true,
            ..egui::Modifiers::NONE
        };
        let cmd = egui::Modifiers {
            command: true,
            mac_cmd: true,
            ..egui::Modifiers::NONE
        };
        let physical_ctrl_shift = egui::Modifiers {
            ctrl: true,
            shift: true,
            ..egui::Modifiers::NONE
        };
        assert!(chord_matches(physical_ctrl, Key::Tab, "Ctrl+Tab", true));
        assert!(!chord_matches(cmd, Key::Tab, "Ctrl+Tab", true));
        assert!(chord_matches(
            physical_ctrl_shift,
            Key::Tab,
            "Ctrl+Shift+Tab",
            true
        ));
        assert!(!chord_matches(
            physical_ctrl,
            Key::Tab,
            "Ctrl+Shift+Tab",
            true
        ));
        let linux_ctrl = egui::Modifiers {
            ctrl: true,
            command: true,
            ..egui::Modifiers::NONE
        };
        assert!(chord_matches(linux_ctrl, Key::Tab, "Ctrl+Tab", false));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn remapping_a_tab_shortcut_suppresses_physical_control_on_macos() {
        let ctx = egui::Context::default();
        let mut map = Bindings::new();
        map.insert("Ctrl+Tab".into(), "Ctrl+Alt+J".into());
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::unique(("appearance-preference", "hotkeys")),
                map.clone(),
            );
        });
        let press = |modifiers, key| egui::Event::Key {
            key,
            physical_key: Some(key),
            pressed: true,
            repeat: false,
            modifiers,
        };
        let physical_control = egui::Modifiers {
            ctrl: true,
            ..egui::Modifiers::NONE
        };
        let command_alt = egui::Modifiers {
            command: true,
            mac_cmd: true,
            alt: true,
            ..egui::Modifiers::NONE
        };
        let mut input = egui::RawInput::default();
        input.events = vec![
            press(physical_control, Key::Tab),
            press(command_alt, Key::J),
        ];
        let mut remaining = Vec::new();
        let mut output = ctx.run_pass(input, |ctx| {
            translate(ctx);
            remaining = ctx.input(|input| input.events.clone());
        });
        output.textures_delta.clear();
        assert!(
            !remaining.iter().any(|event| matches!(
                event,
                egui::Event::Key {
                    key: Key::Tab,
                    modifiers,
                    ..
                } if modifiers.ctrl && !modifiers.command
            )),
            "the remapped Ctrl+Tab must stop the physical Control chord"
        );
        assert!(
            remaining.iter().any(|event| matches!(
                event,
                egui::Event::Key {
                    key: Key::Tab,
                    modifiers,
                    ..
                } if modifiers.ctrl && modifiers.command
            )),
            "the new binding must translate to the Ctrl+Tab chord the next-tab handler consumes"
        );
    }
}
