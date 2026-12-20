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
    fn CTFontCreateCopyWithSymbolicTraits(
        font: *const c_void,
        size: f64,
        matrix: *const c_void,
        sym_trait_value: u32,
        sym_trait_mask: u32,
    ) -> *const c_void;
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

/// The `CTFontSymbolicTraits` italic bit (`CTFontTraits.h`).
const CT_FONT_ITALIC_TRAIT: u32 = 1 << 0;

/// The system UI font family name, as AppKit reports it.
pub fn system_ui_family() -> Option<String> {
    let font = NSFont::systemFontOfSize(14.0);
    font.familyName().map(|name| name.to_string())
}

/// The system UI font faces for the interface: regular, semibold, bold and italic.
pub struct SystemUiFonts {
    pub family: String,
    pub regular: egui::FontData,
    pub semibold: egui::FontData,
    pub bold: egui::FontData,
    pub italic: egui::FontData,
}

/// The font file behind a CoreText font object.
fn font_file_bytes(font: *const c_void) -> Option<Vec<u8>> {
    // SAFETY: `font` is a `CTFont`; `kCTFontURLAttribute` yields a +1 `CFURL`
    // for the font file.
    let url = unsafe { CTFontCopyAttribute(font, kCTFontURLAttribute) };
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
    std::fs::read(path).ok()
}

/// The system font at an explicit weight on the `wght` variation axis. Cloning
/// `FontData` shares the font file bytes; only the variation coordinates differ.
fn weighted(font: &egui::FontData, weight: f32) -> egui::FontData {
    let mut data = font.clone();
    data.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", weight)]);
    data
}

/// The system UI font's family name and its interface faces. Semibold and bold
/// use the system font's `wght` axis; italic uses the system italic font file.
pub fn system_ui_fonts() -> Option<SystemUiFonts> {
    let family = system_ui_family()?;
    let font = NSFont::systemFontOfSize(14.0);
    let regular_bytes = font_file_bytes(&*font as *const NSFont as *const c_void)?;
    let regular = egui::FontData::from_owned(regular_bytes);
    if !regular.is_parseable() {
        return None;
    }
    // SAFETY: `NSFont` is toll-free bridged to `CTFont`; the italic copy is a
    // +1 `CTFont` for the system italic font.
    let italic_font = unsafe {
        CTFontCreateCopyWithSymbolicTraits(
            &*font as *const NSFont as *const c_void,
            14.0,
            std::ptr::null(),
            CT_FONT_ITALIC_TRAIT,
            CT_FONT_ITALIC_TRAIT,
        )
    };
    let italic = if italic_font.is_null() {
        regular.clone()
    } else {
        // SAFETY: the copy returned a +1 `CTFont`; release it after reading.
        let bytes = font_file_bytes(italic_font).map(egui::FontData::from_owned);
        unsafe { CFRelease(italic_font) };
        bytes.unwrap_or_else(|| regular.clone())
    };
    Some(SystemUiFonts {
        family,
        semibold: weighted(&regular, 600.0),
        bold: weighted(&regular, 700.0),
        regular,
        italic,
    })
}

/// Put the system UI font in front of the interface's proportional, semibold,
/// bold and italic families when no interface font was chosen explicitly.
/// Returns the family in use first.
pub fn apply_interface_font(
    definitions: &mut egui::FontDefinitions,
    loaded: Option<SystemUiFonts>,
    chosen_interface: &str,
) -> Option<String> {
    if !chosen_interface.trim().is_empty() {
        return None;
    }
    let fonts = loaded?;
    definitions
        .font_data
        .insert("system-ui".into(), fonts.regular.into());
    definitions
        .font_data
        .insert("system-ui-semibold".into(), fonts.semibold.into());
    definitions
        .font_data
        .insert("system-ui-bold".into(), fonts.bold.into());
    definitions
        .font_data
        .insert("system-ui-italic".into(), fonts.italic.into());
    for (family, key) in interface_families() {
        definitions
            .families
            .entry(family)
            .or_default()
            .insert(0, key.into());
    }
    Some(fonts.family)
}

/// The interface font families and the system font key each one puts first.
fn interface_families() -> [(egui::FontFamily, &'static str); 4] {
    [
        (egui::FontFamily::Proportional, "system-ui"),
        (
            egui::FontFamily::Name("semibold".into()),
            "system-ui-semibold",
        ),
        (egui::FontFamily::Name("bold".into()), "system-ui-bold"),
        (egui::FontFamily::Name("italic".into()), "system-ui-italic"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::epaint::text::VariationCoords;
    use eframe::egui::{FontData, FontDefinitions, FontFamily};
    use std::sync::Arc;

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
        let loaded = system_ui_fonts().expect("system UI font data");
        assert_eq!(loaded.family, family);
        assert!(loaded.regular.is_parseable());
        assert!(loaded.semibold.is_parseable());
        assert!(loaded.bold.is_parseable());
        assert!(loaded.italic.is_parseable());
        assert!(
            loaded
                .regular
                .variation_axes()
                .iter()
                .any(|axis| axis.tag.to_be_bytes() == *b"wght"),
            "the system font must carry a weight axis"
        );
        assert_ne!(
            loaded.italic.bytes(),
            loaded.regular.bytes(),
            "the italic face must be the system italic font"
        );

        let mut definitions = sample_definitions();
        let before = definitions.families.clone();
        let installed = apply_interface_font(&mut definitions, Some(loaded), "");
        assert_eq!(installed.as_deref(), Some(family.as_str()));
        for (key, font) in interface_families() {
            assert_eq!(definitions.families[&key][0], font, "{key:?}");
        }
        assert_eq!(
            definitions.font_data["system-ui-semibold"].tweak.coords,
            VariationCoords::new([(b"wght", 600.0)])
        );
        assert_eq!(
            definitions.font_data["system-ui-bold"].tweak.coords,
            VariationCoords::new([(b"wght", 700.0)])
        );
        assert_eq!(
            definitions.font_data["system-ui"].tweak.coords,
            VariationCoords::default()
        );
        for key in ["system-ui-semibold", "system-ui-bold"] {
            assert!(
                Arc::ptr_eq(
                    &definitions.font_data["system-ui"].font,
                    &definitions.font_data[key].font
                ),
                "{key} must share the system font bytes"
            );
        }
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
        assert!(!definitions.font_data.contains_key("system-ui"));
    }

    #[test]
    fn interface_font_respects_an_explicit_interface_choice() {
        let loaded = system_ui_fonts().expect("system UI font data");
        let mut definitions = sample_definitions();
        let before = definitions.families.clone();
        assert_eq!(
            apply_interface_font(&mut definitions, Some(loaded), "Avenir Next"),
            None
        );
        assert_eq!(definitions.families, before);
        assert!(!definitions.font_data.contains_key("system-ui"));
        assert!(!definitions.font_data.contains_key("system-ui-semibold"));
        assert!(!definitions.font_data.contains_key("system-ui-bold"));
        assert!(!definitions.font_data.contains_key("system-ui-italic"));
    }
}
