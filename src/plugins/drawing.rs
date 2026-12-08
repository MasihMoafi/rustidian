//! Excalidraw editing as a document-renderer plugin.
use super::{DocumentRender, DocumentRenderer, Plugin};
use rustidian::vault::Document;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct DrawingPlugin {
    states: HashMap<(u64, PathBuf), crate::excalidraw_ui::ExcalidrawViewState>,
}

impl Plugin for DrawingPlugin {
    fn id(&self) -> &'static str {
        "drawing"
    }

    fn name(&self) -> &'static str {
        "Drawboard"
    }

    fn document_renderer(&mut self) -> Option<&mut dyn DocumentRenderer> {
        Some(self)
    }
}

impl DocumentRenderer for DrawingPlugin {
    fn render(
        &mut self,
        ui: &mut eframe::egui::Ui,
        key: &(u64, PathBuf),
        document: &mut Document,
        vault_root: &Path,
    ) -> DocumentRender {
        if !rustidian::excalidraw::is_drawing(&document.path, &document.text) {
            return DocumentRender::NotHandled;
        }
        let state = self.states.entry(key.clone()).or_default();
        if !state.show_markdown {
            let changed = crate::excalidraw_ui::show(ui, document, vault_root, state);
            return DocumentRender::Handled { changed };
        }
        if ui.button("Drawing").clicked() {
            state.show_markdown = false;
        }
        DocumentRender::Fallthrough
    }
}
