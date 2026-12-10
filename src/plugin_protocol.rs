//! Versioned serialized process boundary. No Rust pointers or ABI cross it.
use eframe::egui;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::PathBuf,
};

pub const VERSION: u32 = 2;
pub const MAX_PACKET: usize = 32 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub struct Frame {
    pub protocol: u32,
    pub sequence: u64,
    pub key: (u64, PathBuf),
    pub text: String,
    pub vault: PathBuf,
    pub input: egui::RawInput,
    pub style: egui::Style,
    pub show_drawing: bool,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub context_only: bool,
    #[serde(default)]
    pub selection: Option<[usize; 2]>,
    #[serde(default)]
    pub focus: bool,
    #[serde(default)]
    pub font: Option<egui::FontId>,
}

#[derive(Serialize, Deserialize)]
pub struct Mesh {
    pub clip: egui::Rect,
    pub mesh: egui::epaint::Mesh,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Painted {
    pub protocol: u32,
    pub sequence: u64,
    pub text: Option<String>,
    pub fallthrough: bool,
    pub meshes: Vec<Mesh>,
    pub textures: Vec<(egui::TextureId, Vec<egui::epaint::ImageDelta>)>,
    pub free: Vec<egui::TextureId>,
    pub platform: egui::PlatformOutput,
    pub text_focus: bool,
    #[serde(default)]
    pub keyboard_focus: bool,
    #[serde(default)]
    pub fullscreen: bool,
    #[serde(default)]
    pub repaint_ms: u64,
    #[serde(default)]
    pub viewport_commands: Vec<egui::ViewportCommand>,
    pub controls: BTreeMap<String, [f32; 4]>,
}

/// JSON cannot represent infinity; an effectively unbounded scroll speed
/// preserves the host's zero-duration scrolling without emitting null.
pub fn wire_style(style: &egui::Style) -> egui::Style {
    let mut style = style.clone();
    if !style.scroll_animation.points_per_second.is_finite() {
        style.scroll_animation.points_per_second = f32::MAX;
    }
    style
}

pub fn write<T: Serialize>(writer: &mut impl Write, value: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_PACKET {
        return Err("Plugin message exceeds the size limit".into());
    }
    writer
        .write_all(&(bytes.len() as u32).to_le_bytes())
        .and_then(|()| writer.write_all(&bytes))
        .and_then(|()| writer.flush())
        .map_err(|e| e.to_string())
}

pub fn read<T: DeserializeOwned>(reader: &mut impl Read) -> Result<T, String> {
    let mut length = [0; 4];
    reader.read_exact(&mut length).map_err(|e| e.to_string())?;
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_PACKET {
        return Err("Plugin message exceeds the size limit".into());
    }
    let mut bytes = vec![0; length];
    reader.read_exact(&mut bytes).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}
