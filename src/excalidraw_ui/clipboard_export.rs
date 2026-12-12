//! Clipboard exports use the same portable renderer as exported files.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Format {
    Png,
    Svg,
    Text,
}

pub(super) fn copy(
    ui: &egui::Ui,
    elements: &[Value],
    drawing: &Drawing,
    state: &ExcalidrawViewState,
    ids: &[String],
    format: Format,
) {
    let ids = deletion_ids(
        elements,
        &xelements::selection_with_frame_children(elements, ids),
    );
    let exported: Vec<_> = elements
        .iter()
        .filter(|element| visible(element) && (ids.is_empty() || selected(element, &ids)))
        .cloned()
        .collect();
    if exported.is_empty() {
        return;
    }
    let background = if drawing.data["appState"]["exportBackground"].as_bool() == Some(false) {
        "transparent".to_owned()
    } else {
        color_hex(canvas_background(state))
    };
    let result = match format {
        Format::Svg => {
            ui.ctx()
                .copy_text(xexport::svg(&exported, &drawing.data["files"], &background));
            Ok(())
        }
        Format::Text => {
            ui.ctx().copy_text(
                exported
                    .iter()
                    .filter(|element| element["type"] == "text")
                    .filter_map(|element| {
                        element["originalText"]
                            .as_str()
                            .or_else(|| element["text"].as_str())
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            Ok(())
        }
        Format::Png => {
            let scale = drawing.data["appState"]["exportScale"]
                .as_f64()
                .unwrap_or(1.0) as f32;
            xexport::png(&exported, &drawing.data["files"], &background, scale).and_then(|bytes| {
                let image = image::load_from_memory(&bytes)
                    .map_err(|error| error.to_string())?
                    .to_rgba8();
                ui.ctx()
                    .copy_image(egui::ColorImage::from_rgba_unmultiplied(
                        [image.width() as usize, image.height() as usize],
                        image.as_raw(),
                    ));
                Ok(())
            })
        }
    };
    if let Err(error) = result {
        crate::notices::report(ui.ctx(), format!("Cannot copy drawing: {error}"));
    }
}
