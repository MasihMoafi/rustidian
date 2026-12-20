//! macOS system typography: the interface font follows the system UI face.

use std::ffi::c_void;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;

use eframe::egui;
use objc2_app_kit::NSFont;

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    static kCTFontURLAttribute: *const c_void;
    fn CTFontCopyAttribute(font: *const c_void, attribute: *const c_void) -> *const c_void;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    // CoreFoundation declares `Boolean` as `unsigned char`, not C99 `bool`.
    fn CFURLGetFileSystemRepresentation(
        url: *const c_void,
        resolve: u8,
        buffer: *mut u8,
        max_length: isize,
    ) -> u8;
    fn CFRelease(value: *const c_void);
}

/// The system UI font family name, as AppKit reports it.
pub fn system_ui_family() -> Option<String> {
    let font = NSFont::systemFontOfSize(14.0);
    font.familyName().map(|name| name.to_string())
}

/// The system UI font's family name and its file bytes.
pub fn system_ui_font() -> Option<(String, egui::FontData)> {
    let family = system_ui_family()?;
    let font = NSFont::systemFontOfSize(14.0);
    // SAFETY: `NSFont` is toll-free bridged to `CTFont`; `kCTFontURLAttribute`
    // yields a +1 `CFURL` for the font file.
    let url = unsafe {
        CTFontCopyAttribute(
            &*font as *const NSFont as *const c_void,
            kCTFontURLAttribute,
        )
    };
    if url.is_null() {
        return None;
    }
    let mut buffer = vec![0u8; 4096];
    // SAFETY: `url` is a CFURL; the buffer is valid for `buffer.len()` bytes.
    let ok = unsafe {
        CFURLGetFileSystemRepresentation(url, 1, buffer.as_mut_ptr(), buffer.len() as isize)
    };
    // SAFETY: `CTFontCopyAttribute` returned a +1 reference.
    unsafe { CFRelease(url) };
    if ok == 0 {
        return None;
    }
    let len = buffer.iter().position(|&byte| byte == 0)?;
    let path = PathBuf::from(std::ffi::OsStr::from_bytes(&buffer[..len]));
    let bytes = std::fs::read(path).ok()?;
    let data = egui::FontData::from_owned(bytes);
    data.is_parseable().then_some((family, data))
}

/// Put the system UI font in front of the interface's proportional, semibold,
/// bold and italic families when no interface font was chosen explicitly.
/// Returns the family in use first.
pub fn apply_interface_font(
    definitions: &mut egui::FontDefinitions,
    loaded: Option<(String, egui::FontData)>,
    chosen_interface: &str,
) -> Option<String> {
    if !chosen_interface.trim().is_empty() {
        return None;
    }
    let (family, data) = loaded?;
    definitions
        .font_data
        .insert("system-ui".into(), data.into());
    for key in interface_families() {
        definitions
            .families
            .entry(key)
            .or_default()
            .insert(0, "system-ui".into());
    }
    Some(family)
}

/// The interface font families: proportional (regular) and the named faces.
fn interface_families() -> [egui::FontFamily; 4] {
    [
        egui::FontFamily::Proportional,
        egui::FontFamily::Name("semibold".into()),
        egui::FontFamily::Name("bold".into()),
        egui::FontFamily::Name("italic".into()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{FontData, FontDefinitions, FontFamily};

    fn sample_definitions() -> FontDefinitions {
        let mut definitions = FontDefinitions::empty();
        definitions.font_data.insert(
            "inter".into(),
            FontData::from_blob(crate::font_assets::inter_regular(), 0).into(),
        );
        definitions.font_data.insert(
            "mono".into(),
            FontData::from_blob(crate::font_assets::dejavu_mono(), 0).into(),
        );
        definitions
            .families
            .insert(FontFamily::Proportional, vec!["inter".into()]);
        definitions
            .families
            .insert(FontFamily::Monospace, vec!["mono".into()]);
        for face in ["semibold", "bold", "italic"] {
            definitions
                .families
                .insert(FontFamily::Name(face.into()), vec!["inter".into()]);
        }
        for face in ["text-regular", "text-semibold", "text-bold", "text-italic"] {
            definitions
                .families
                .insert(FontFamily::Name(face.into()), vec!["inter".into()]);
        }
        definitions
    }

    #[test]
    fn macos_interface_font_is_the_system_ui_family() {
        let family = system_ui_family().expect("system UI font family");
        let loaded = system_ui_font().expect("system UI font data");
        assert_eq!(loaded.0, family);
        assert!(loaded.1.is_parseable());

        let mut definitions = sample_definitions();
        let before = definitions.families.clone();
        let installed = apply_interface_font(&mut definitions, Some(loaded), "");
        assert_eq!(installed.as_deref(), Some(family.as_str()));
        for key in [
            FontFamily::Proportional,
            FontFamily::Name("semibold".into()),
            FontFamily::Name("bold".into()),
            FontFamily::Name("italic".into()),
        ] {
            assert_eq!(definitions.families[&key][0], "system-ui", "{key:?}");
        }
        assert!(definitions.font_data.contains_key("system-ui"));
        // Note text and code keep their own families.
        for face in ["text-regular", "text-semibold", "text-bold", "text-italic"] {
            let key = FontFamily::Name(face.into());
            assert_eq!(definitions.families[&key], before[&key], "{face}");
        }
        assert_eq!(
            definitions.families[&FontFamily::Monospace],
            before[&FontFamily::Monospace]
        );
    }

    #[test]
    fn interface_font_falls_back_when_the_system_font_is_unavailable() {
        let mut definitions = sample_definitions();
        let before = definitions.families.clone();
        assert_eq!(apply_interface_font(&mut definitions, None, ""), None);
        assert_eq!(definitions.families, before);
    }

    #[test]
    fn interface_font_respects_an_explicit_interface_choice() {
        let loaded = system_ui_font().expect("system UI font data");
        let mut definitions = sample_definitions();
        let before = definitions.families.clone();
        assert_eq!(
            apply_interface_font(&mut definitions, Some(loaded), "Avenir Next"),
            None
        );
        assert_eq!(definitions.families, before);
        assert!(!definitions.font_data.contains_key("system-ui"));
    }
}
