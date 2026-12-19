//! Exercise `<iframe>` embeds through the Reading renderer and real pointer events.
use eframe::egui;
use egui_commonmark::CommonMarkCache;
use rustidian::{tab::Tab, vault::Document};

fn document(path: &str, text: &str) -> Document {
    let mut document = Document::new(path.into());
    document.text = text.into();
    document
}

fn text_shapes(shape: &egui::Shape, result: &mut Vec<(String, egui::Rect)>) {
    match shape {
        egui::Shape::Text(text) => result.push((
            text.galley.job.text.clone(),
            text.galley.rect.translate(text.pos.to_vec2()),
        )),
        egui::Shape::Vec(children) => {
            for child in children {
                text_shapes(child, result);
            }
        }
        _ => {}
    }
}

fn frame(
    ctx: &egui::Context,
    tab: &mut Tab,
    events: Vec<egui::Event>,
) -> (Vec<(String, egui::Rect)>, Option<String>) {
    let mut cache = CommonMarkCache::default();
    let mut follow = None;
    let output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900.0, 700.0),
            )),
            events,
            ..Default::default()
        },
        |ui| {
            follow = super::show(ui, &mut cache, tab, None, None);
        },
    );
    let mut result = Vec::new();
    for shape in &output.shapes {
        text_shapes(&shape.shape, &mut result);
    }
    output.drop_without_applying_deltas();
    (result, follow)
}

fn button(at: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

fn click(ctx: &egui::Context, tab: &mut Tab, at: egui::Pos2) -> Option<String> {
    frame(ctx, tab, vec![egui::Event::PointerMoved(at)]);
    let (_, pressed) = frame(ctx, tab, vec![button(at, true)]);
    let (_, released) = frame(ctx, tab, vec![button(at, false)]);
    pressed.or(released)
}

const YOUTUBE_NOTE: &str = "---\nsource: https://youtu.be/ib2m9HVX7as\n---\nTags: [[YouTube]]\n\n---\n\n<iframe title=\"There Are Only 5 Safe Places to Build in AI Right Now\" src=\"https://www.youtube.com/embed/ib2m9HVX7as?feature=oembed\" height=\"113\" width=\"200\" allowfullscreen=\"\" allow=\"fullscreen\" style=\"aspect-ratio: 1.76991 / 1; width: 100%; height: 100%;\"></iframe>\n\n---\n\n## Overview\n\nBody.\n";

#[test]
fn youtube_iframe_renders_a_video_card_without_raw_markup() {
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    egui_extras::install_image_loaders(&ctx);
    let mut tab = Tab::new(document("note.md", YOUTUBE_NOTE));
    let (rendered, follow) = frame(&ctx, &mut tab, vec![]);
    assert!(follow.is_none(), "nothing opens without a click");
    let texts: Vec<&str> = rendered.iter().map(|(text, _)| text.as_str()).collect();
    assert!(
        texts
            .iter()
            .any(|text| text.contains("There Are Only 5 Safe Places")),
        "the card shows the embed title: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|text| text.contains("https://www.youtube.com/watch?v=ib2m9HVX7as")),
        "the card shows the watch link with the video id: {texts:?}"
    );
    assert!(
        texts.iter().all(|text| !text.contains("<iframe")),
        "raw iframe markup is not rendered as text: {texts:?}"
    );
    let watch = rendered
        .iter()
        .find(|(text, _)| text.contains("Watch on YouTube"))
        .expect("the card has a watch button")
        .1
        .center();
    let follow = click(&ctx, &mut tab, watch);
    assert_eq!(
        follow.as_deref(),
        Some("https://www.youtube.com/watch?v=ib2m9HVX7as")
    );
}

#[test]
fn non_youtube_iframe_renders_an_open_in_browser_link_from_src() {
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    egui_extras::install_image_loaders(&ctx);
    let source = "Before.\n\n<iframe title=\"Example Map\" src=\"https://example.com/maps/embed?pb=1\" width=\"400\" height=\"300\"></iframe>\n\nAfter.\n";
    let mut tab = Tab::new(document("note.md", source));
    let (rendered, follow) = frame(&ctx, &mut tab, vec![]);
    assert!(follow.is_none(), "nothing opens without a click");
    let texts: Vec<&str> = rendered.iter().map(|(text, _)| text.as_str()).collect();
    assert!(
        texts.iter().any(|text| text.contains("Example Map")),
        "the link shows the embed title: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|text| text.contains("https://example.com/maps/embed?pb=1")),
        "the link shows its src: {texts:?}"
    );
    assert!(
        texts.iter().all(|text| !text.contains("<iframe")),
        "raw iframe markup is not rendered as text: {texts:?}"
    );
    assert!(texts.iter().any(|text| text.contains("Before.")));
    assert!(texts.iter().any(|text| text.contains("After.")));
    let open = rendered
        .iter()
        .find(|(text, _)| text.contains("Open in browser"))
        .expect("the link has an open button")
        .1
        .center();
    let follow = click(&ctx, &mut tab, open);
    assert_eq!(
        follow.as_deref(),
        Some("https://example.com/maps/embed?pb=1")
    );
}
