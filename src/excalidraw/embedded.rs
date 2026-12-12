//! Excalidraw's version 2 embedded-scene format. Both containers carry the
//! same zlib byte string. PNG tEXt and SVG's base64 payload use Latin-1.
use base64::{Engine, engine::general_purpose::STANDARD};
use flate2::{Compression, Crc, read::ZlibDecoder, write::ZlibEncoder};
use serde_json::{Value, json};
use std::io::{Read, Write};

const KEY: &[u8] = b"application/vnd.excalidraw+json\0";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
const START: &str = "<!-- payload-start -->";
const END: &str = "<!-- payload-end -->";
const LIMIT: u64 = 64 * 1024 * 1024;
const MISSING: &str = "This image has no embedded Excalidraw scene.";

fn byte_string(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| char::from(b)).collect()
}

fn bytes(text: &str) -> Result<Vec<u8>, String> {
    text.chars()
        .map(|c| u8::try_from(c).map_err(|_| "Invalid scene byte string.".to_owned()))
        .collect()
}

fn encode(scene: &Value) -> Result<Vec<u8>, String> {
    let source = serde_json::to_vec(scene).map_err(|e| e.to_string())?;
    if source.len() as u64 > LIMIT {
        return Err("The embedded scene exceeds 64 MB.".into());
    }
    let mut compressed = ZlibEncoder::new(Vec::new(), Compression::default());
    compressed.write_all(&source).map_err(|e| e.to_string())?;
    let payload = compressed.finish().map_err(|e| e.to_string())?;
    bytes(&json!({"version":"1","encoding":"bstring","compressed":true,"encoded":byte_string(&payload)}).to_string())
}

fn decode(data: &[u8]) -> Result<Value, String> {
    let wrapper: Value =
        serde_json::from_str(&byte_string(data)).map_err(|e| format!("Invalid scene data: {e}"))?;
    if wrapper["type"] == "excalidraw" {
        return Ok(wrapper);
    }
    if wrapper["encoding"] != "bstring" {
        return Err("Unknown embedded scene encoding.".into());
    }
    let mut source = bytes(wrapper["encoded"].as_str().ok_or(MISSING)?)?;
    if wrapper["compressed"] == true {
        let mut decoded = Vec::new();
        ZlibDecoder::new(source.as_slice())
            .take(LIMIT + 1)
            .read_to_end(&mut decoded)
            .map_err(|e| e.to_string())?;
        if decoded.len() as u64 > LIMIT {
            return Err("The embedded scene exceeds 64 MB.".into());
        }
        source = decoded;
    }
    serde_json::from_slice(&source).map_err(|e| format!("Invalid drawing: {e}"))
}

pub fn svg(mut image: String, scene: &Value) -> Result<String, String> {
    let pos = image.find('>').ok_or("Missing SVG root.")? + 1;
    let payload = STANDARD.encode(encode(scene)?);
    image.insert_str(pos, &format!("<!-- svg-source:excalidraw --><metadata><!-- payload-type:application/vnd.excalidraw+json --><!-- payload-version:2 -->{START}{payload}{END}</metadata>"));
    Ok(image)
}

fn crc(data: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(data);
    crc.sum()
}

pub fn png(mut image: Vec<u8>, scene: &Value) -> Result<Vec<u8>, String> {
    let payload = encode(scene)?;
    if !image.starts_with(PNG)
        || image.len() < 20
        || &image[image.len() - 8..image.len() - 4] != b"IEND"
    {
        return Err("Missing PNG end chunk.".into());
    }
    let last = image.split_off(image.len() - 12);
    image.extend_from_slice(&((KEY.len() + payload.len()) as u32).to_be_bytes());
    let start = image.len();
    image.extend_from_slice(b"tEXt");
    image.extend_from_slice(KEY);
    image.extend_from_slice(&payload);
    image.extend_from_slice(&crc(&image[start..]).to_be_bytes());
    image.extend_from_slice(&last);
    Ok(image)
}

pub fn read(data: &[u8]) -> Result<Value, String> {
    if let Some(mut chunks) = data.strip_prefix(PNG) {
        while chunks.len() >= 12 {
            let size = u32::from_be_bytes(chunks[..4].try_into().unwrap()) as usize;
            if size > chunks.len() - 12 {
                return Err("Truncated PNG chunk.".into());
            }
            let content = &chunks[4..8 + size];
            if let Some(payload) = content
                .strip_prefix(b"tEXt")
                .and_then(|b| b.strip_prefix(KEY))
            {
                if crc(content).to_be_bytes() != chunks[8 + size..12 + size] {
                    return Err("Damaged PNG metadata.".into());
                }
                return decode(payload);
            }
            chunks = &chunks[12 + size..];
        }
        return Err(MISSING.into());
    }
    let text = std::str::from_utf8(data)
        .map_err(|_| "Choose an Excalidraw file or an image with an embedded scene.")?;
    if text.trim_start().starts_with('<') {
        let (header, tail) = text.split_once(START).ok_or(MISSING)?;
        let payload = tail.split_once(END).ok_or(MISSING)?.0.trim();
        let data = STANDARD.decode(payload).map_err(|e| e.to_string())?;
        return if header.contains("payload-version:2") {
            decode(&data)
        } else {
            serde_json::from_slice(&data).map_err(|e| e.to_string())
        };
    }
    super::Drawing::parse(text).map(|drawing| drawing.data)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_scene_is_editable_without_losing_unicode_or_private_extensions() {
        let scene = json!({"type":"excalidraw","version":2,"elements":[{"id":"label","type":"text","text":"طرح 📐"}],"custom":{"keep":true}});
        let svg = svg("<svg></svg>".into(), &scene).unwrap();
        assert_eq!(read(svg.as_bytes()).unwrap(), scene);
        let mut image = png(
            crate::excalidraw::export::png(&[], &json!({}), "transparent", 1.).unwrap(),
            &scene,
        )
        .unwrap();
        assert!(image::load_from_memory(&image).is_ok());
        assert_eq!(read(&image).unwrap(), scene);
        let at = image.len() - 14;
        image[at] ^= 1;
        assert!(read(&image).is_err());
        assert!(read(&image[..at]).is_err());
        assert!(read(b"<svg></svg>").is_err());
    }
}
