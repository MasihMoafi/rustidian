//! KaTeX TrueType fonts embedded compressed at compile time for `ratex-svg` /
//! `ratex-render` `embed-fonts` features.
//!
//! The upstream crate embeds the font bytes directly. They compress well, are
//! only needed when mathematics is rendered, and are copied onto the heap by
//! the font loader either way, so this vendored copy decompresses each font
//! once on first use and then lends the same static bytes to every caller.

use flate2::read::GzDecoder;
use std::borrow::Cow;
use std::io::Read;
use std::sync::LazyLock;

macro_rules! compressed_font {
    ($compressed:literal, $size:expr) => {{
        static FONT: LazyLock<Vec<u8>> = LazyLock::new(|| {
            let compressed = include_bytes!($compressed);
            let mut decompressed = Vec::with_capacity($size);
            GzDecoder::new(&compressed[..])
                .read_to_end(&mut decompressed)
                .unwrap_or_else(|error| panic!("Bundled KaTeX font is corrupt: {error}"));
            assert_eq!(
                decompressed.len(),
                $size,
                "Bundled KaTeX font has the wrong size"
            );
            decompressed
        });
        LazyLock::force(&FONT).as_slice()
    }};
}

/// Returns embedded font bytes for a KaTeX TTF filename (e.g. `KaTeX_Main-Regular.ttf`).
pub fn ttf_bytes(filename: &str) -> Option<Cow<'static, [u8]>> {
    let bytes = match filename {
        "KaTeX_AMS-Regular.ttf" => compressed_font!("../fonts/KaTeX_AMS-Regular.ttf.gz", 63_632),
        "KaTeX_Caligraphic-Bold.ttf" => {
            compressed_font!("../fonts/KaTeX_Caligraphic-Bold.ttf.gz", 12_368)
        }
        "KaTeX_Caligraphic-Regular.ttf" => {
            compressed_font!("../fonts/KaTeX_Caligraphic-Regular.ttf.gz", 12_344)
        }
        "KaTeX_Fraktur-Bold.ttf" => compressed_font!("../fonts/KaTeX_Fraktur-Bold.ttf.gz", 19_584),
        "KaTeX_Fraktur-Regular.ttf" => {
            compressed_font!("../fonts/KaTeX_Fraktur-Regular.ttf.gz", 19_572)
        }
        "KaTeX_Main-Bold.ttf" => compressed_font!("../fonts/KaTeX_Main-Bold.ttf.gz", 51_336),
        "KaTeX_Main-BoldItalic.ttf" => {
            compressed_font!("../fonts/KaTeX_Main-BoldItalic.ttf.gz", 32_968)
        }
        "KaTeX_Main-Italic.ttf" => compressed_font!("../fonts/KaTeX_Main-Italic.ttf.gz", 33_580),
        "KaTeX_Main-Regular.ttf" => compressed_font!("../fonts/KaTeX_Main-Regular.ttf.gz", 53_580),
        "KaTeX_Math-BoldItalic.ttf" => {
            compressed_font!("../fonts/KaTeX_Math-BoldItalic.ttf.gz", 31_196)
        }
        "KaTeX_Math-Italic.ttf" => compressed_font!("../fonts/KaTeX_Math-Italic.ttf.gz", 31_308),
        "KaTeX_SansSerif-Bold.ttf" => {
            compressed_font!("../fonts/KaTeX_SansSerif-Bold.ttf.gz", 24_504)
        }
        "KaTeX_SansSerif-Italic.ttf" => {
            compressed_font!("../fonts/KaTeX_SansSerif-Italic.ttf.gz", 22_364)
        }
        "KaTeX_SansSerif-Regular.ttf" => {
            compressed_font!("../fonts/KaTeX_SansSerif-Regular.ttf.gz", 19_436)
        }
        "KaTeX_Script-Regular.ttf" => {
            compressed_font!("../fonts/KaTeX_Script-Regular.ttf.gz", 16_648)
        }
        "KaTeX_Size1-Regular.ttf" => {
            compressed_font!("../fonts/KaTeX_Size1-Regular.ttf.gz", 12_228)
        }
        "KaTeX_Size2-Regular.ttf" => {
            compressed_font!("../fonts/KaTeX_Size2-Regular.ttf.gz", 11_508)
        }
        "KaTeX_Size3-Regular.ttf" => compressed_font!("../fonts/KaTeX_Size3-Regular.ttf.gz", 7_588),
        "KaTeX_Size4-Regular.ttf" => {
            compressed_font!("../fonts/KaTeX_Size4-Regular.ttf.gz", 10_364)
        }
        "KaTeX_Typewriter-Regular.ttf" => {
            compressed_font!("../fonts/KaTeX_Typewriter-Regular.ttf.gz", 27_556)
        }
        _ => return None,
    };
    Some(Cow::Borrowed(bytes))
}
