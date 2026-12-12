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

pub(super) fn label(ctx: &egui::Context, command: &Command) -> String {
    bindings(ctx)
        .remove(command.shortcut)
        .unwrap_or_else(|| command.shortcut.to_owned())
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

fn name(m: egui::Modifiers, k: Key) -> String {
    format!(
        "{}{}{}{}",
        if m.ctrl { "Ctrl+" } else { "" },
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
    let mut map = bindings(ctx);
    let value = name(m, key);
    if !m.ctrl && !m.alt
        || m.mac_cmd
        || m.ctrl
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
        return Err("Use Ctrl or Alt. Reserve AltGr for typing.".into());
    }
    let used = ALL
        .iter()
        .any(|c| c.shortcut != default && chord(c.shortcut) == Some((m, key)))
        || map.iter().any(|(k, v)| k != default && v == &value)
        || chord(voice) == Some((m, key))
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
    if chord(default) == Some((m, key)) {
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
    ctx.input_mut(|i| {
        i.events.retain_mut(|event| {
            let egui::Event::Key { key, modifiers, .. } = event else {
                return true;
            };
            let pressed = (*modifiers, *key);
            for (original, custom) in &map {
                if chord(custom) == Some(pressed)
                    && let Some((m, k)) = chord(original)
                {
                    *modifiers = m;
                    *key = k;
                    return true;
                }
            }
            !map.keys().any(|spec| chord(spec) == Some(pressed))
        })
    });
}
