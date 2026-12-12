//! One font catalog for the board, text editor and portable exports.
use serde_json::Value;

pub struct Face {
    pub id: i64,
    pub name: &'static str,
    pub bytes: &'static [u8],
}

pub const FACES: &[Face] = &[
    Face {
        id: 1,
        name: "Virgil",
        bytes: include_bytes!("../../assets/fonts/Virgil-Regular.ttf"),
    },
    Face {
        id: 2,
        name: "Liberation Sans",
        bytes: include_bytes!("../../assets/fonts/drawing/LiberationSans-Regular.ttf"),
    },
    Face {
        id: 3,
        name: "Rustidian Legacy Mono",
        bytes: include_bytes!("../../assets/fonts/drawing/Cascadia.ttf"),
    },
    Face {
        id: 5,
        name: "Rustidian Sketch",
        bytes: include_bytes!("../../assets/fonts/drawing/Excalifont.ttf"),
    },
    Face {
        id: 6,
        name: "Rustidian Rounded",
        bytes: include_bytes!("../../assets/fonts/drawing/Nunito.ttf"),
    },
    Face {
        id: 7,
        name: "Rustidian Display",
        bytes: include_bytes!("../../assets/fonts/drawing/Lilita.ttf"),
    },
    Face {
        id: 8,
        name: "Rustidian Sketch Mono",
        bytes: include_bytes!("../../assets/fonts/drawing/ComicShanns.ttf"),
    },
    Face {
        id: 10,
        name: "Rustidian Interface",
        bytes: include_bytes!("../../assets/fonts/drawing/Assistant.ttf"),
    },
];

pub fn face(element: &Value) -> &'static Face {
    let family = &element["fontFamily"];
    let id = family.as_i64().unwrap_or_else(|| {
        match family.as_str().unwrap_or("").to_ascii_lowercase().as_str() {
            "virgil" => 1,
            "helvetica" | "liberation sans" => 2,
            "cascadia" | "cascadia code" => 3,
            "nunito" | "normal" => 6,
            "lilita one" => 7,
            "comic shanns" | "code" => 8,
            "assistant" => 10,
            _ => 5,
        }
    });
    FACES
        .iter()
        .find(|face| face.id == if id == 9 { 2 } else { id })
        .unwrap_or(&FACES[3])
}

/// Excalidraw font-metadata.ts ratios. Imported overrides remain in place
/// until the user picks a different family.
pub fn line_height(family: i64) -> f64 {
    match family {
        2 | 7 | 9 => 1.15,
        3 => 1.2,
        _ => 1.25,
    }
}
