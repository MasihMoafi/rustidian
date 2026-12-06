use flate2::read::GzDecoder;
use std::io::Read;
use std::sync::{Arc, OnceLock};

pub(crate) type SharedFont = Arc<Vec<u8>>;

macro_rules! font_asset {
    ($function:ident, $file:literal, $size:expr) => {
        pub(crate) fn $function() -> SharedFont {
            static FONT: OnceLock<SharedFont> = OnceLock::new();
            Arc::clone(FONT.get_or_init(|| {
                let compressed = include_bytes!(concat!(env!("OUT_DIR"), "/", $file));
                let mut decompressed = Vec::with_capacity($size);
                GzDecoder::new(&compressed[..])
                    .read_to_end(&mut decompressed)
                    .unwrap_or_else(|error| panic!("Bundled font {} is corrupt: {error}", $file));
                assert_eq!(
                    decompressed.len(),
                    $size,
                    "Bundled font {} has the wrong size",
                    $file
                );
                Arc::new(decompressed)
            }))
        }
    };
}

font_asset!(inter_regular, "Inter-Regular.otf.gz", 609_600);
font_asset!(inter_semibold, "Inter-SemiBold.otf.gz", 629_912);
font_asset!(inter_bold, "Inter-Bold.otf.gz", 631_880);
font_asset!(inter_italic, "Inter-Italic.otf.gz", 589_784);
font_asset!(dejavu_mono, "DejaVuSansMono.ttf.gz", 343_140);
font_asset!(arabic_regular, "NotoSansArabic-Regular.ttf.gz", 244_072);
font_asset!(arabic_bold, "NotoSansArabic-Bold.ttf.gz", 252_940);
font_asset!(ubuntu_light, "Ubuntu-Light.ttf.gz", 361_676);
font_asset!(hack_regular, "Hack-Regular.ttf.gz", 309_408);
font_asset!(egui_icons, "egui-icons.ttf.gz", 3_484);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressed_fonts_decompress_once_to_their_exact_bytes() {
        assert_eq!(inter_regular().len(), 609_600);
        assert_eq!(inter_semibold().len(), 629_912);
        assert_eq!(inter_bold().len(), 631_880);
        assert_eq!(inter_italic().len(), 589_784);
        assert_eq!(dejavu_mono().len(), 343_140);
        assert_eq!(arabic_regular().len(), 244_072);
        assert_eq!(arabic_bold().len(), 252_940);
        assert_eq!(ubuntu_light().len(), 361_676);
        assert_eq!(hack_regular().len(), 309_408);
        assert_eq!(egui_icons().len(), 3_484);
        assert!(Arc::ptr_eq(&inter_regular(), &inter_regular()));
        assert!(!Arc::ptr_eq(&inter_regular(), &inter_bold()));
    }
}
