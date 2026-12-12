//! Small app-wide preferences, independent of the current vault or session.
use eframe::egui;
use serde::{Serialize, de::DeserializeOwned};
use std::io::Write;

pub const SHORTCUTS: [(&str, &str); 9] = [
    ("sidebar", "Toggle left sidebar"),
    ("new-note", "New note"),
    ("graph", "Graph view"),
    ("daily-note", "Daily note"),
    ("home-note", "Home"),
    ("history", "Local history"),
    ("templates", "Insert template"),
    ("drawing", "New drawing"),
    ("commands", "Commands"),
];

pub const EXTRA_SHORTCUTS: [(&str, &str); 9] = [
    ("files", "Files"),
    ("search", "Search"),
    ("bookmarks", "Bookmarks"),
    ("new-folder", "New folder"),
    ("outline", "Outline"),
    ("backlinks", "Backlinks"),
    ("outgoing", "Outgoing links"),
    ("agent", "Agent"),
    ("settings", "Settings"),
];

pub(crate) fn read<T>(ctx: &egui::Context, name: &str, default: T) -> T
where
    T: Clone + Send + Sync + DeserializeOwned + 'static,
{
    let id = egui::Id::unique(("appearance-preference", name));
    if let Some(value) = ctx.data(|data| data.get_temp::<T>(id)) {
        return value;
    }
    let value = path(name)
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(default);
    ctx.data_mut(|data| data.insert_temp(id, value.clone()));
    value
}

fn path(name: &str) -> Option<std::path::PathBuf> {
    super::palette::state_base().map(|base| {
        rustidian::paths::app_directory(&base)
            .join("ui-preferences")
            .join(name)
    })
}

pub(crate) fn write<T>(ctx: &egui::Context, name: &str, value: T) -> std::io::Result<()>
where
    T: Clone + Send + Sync + Serialize + 'static,
{
    let path =
        path(name).ok_or_else(|| std::io::Error::other("No settings directory is available"))?;
    let parent = path.parent().expect("preference has a parent directory");
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(&serde_json::to_vec(&value)?)?;
    file.persist(path)?;
    ctx.data_mut(|data| data.insert_temp(egui::Id::unique(("appearance-preference", name)), value));
    ctx.request_repaint();
    Ok(())
}

pub fn math_percent(ctx: &egui::Context) -> u16 {
    read(ctx, "math-percent", 120_u16).clamp(80, 200)
}

pub fn set_math_percent(ctx: &egui::Context, value: u16) -> std::io::Result<()> {
    write(ctx, "math-percent", value.clamp(80, 200))
}

pub fn shortcut_visible(ctx: &egui::Context, name: &str) -> bool {
    read(
        ctx,
        &format!("shortcut-{name}"),
        SHORTCUTS.iter().any(|(id, _)| *id == name),
    )
}

pub fn set_shortcut_visible(ctx: &egui::Context, name: &str, value: bool) -> std::io::Result<()> {
    if !SHORTCUTS
        .iter()
        .chain(&EXTRA_SHORTCUTS)
        .any(|(id, _)| *id == name)
    {
        return Err(std::io::Error::other("Unknown shortcut"));
    }
    write(ctx, &format!("shortcut-{name}"), value)
}
