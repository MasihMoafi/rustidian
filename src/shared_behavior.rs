//! Rust implementations of the shared system's small framework-neutral rules.
//! The canonical contracts live in `shared-system/behavior`; these functions
//! keep one owner for the same rules inside this native egui app.

/// One typeahead movement key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeaheadMove {
    Down,
    Up,
    Home,
    End,
}

/// Move a virtual selection, wrapping past both ends. Home and End jump to
/// the ends. Empty lists have no selection.
pub fn typeahead_move(index: usize, count: usize, movement: TypeaheadMove) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let index = index.min(count - 1);
    Some(match movement {
        TypeaheadMove::Down => (index + 1) % count,
        TypeaheadMove::Up => (index + count - 1) % count,
        TypeaheadMove::Home => 0,
        TypeaheadMove::End => count - 1,
    })
}

/// The nearest-edge alignment needed to reveal a row, or none when it is
/// already fully visible. Centring is never used for reveal.
pub fn reveal_alignment(
    row: eframe::egui::Rect,
    view: eframe::egui::Rect,
) -> Option<eframe::egui::Align> {
    if row.top() < view.top() {
        Some(eframe::egui::Align::Min)
    } else if row.bottom() > view.bottom() {
        Some(eframe::egui::Align::Max)
    } else {
        None
    }
}

/// Reveal a row with the smallest scroll that makes it visible.
pub fn reveal_row(row: &eframe::egui::Response, clip: eframe::egui::Rect) {
    if let Some(align) = reveal_alignment(row.rect, clip) {
        row.scroll_to_me(Some(align));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typeahead_wraps_and_jumps_to_the_ends() {
        assert_eq!(typeahead_move(0, 3, TypeaheadMove::Down), Some(1));
        assert_eq!(typeahead_move(2, 3, TypeaheadMove::Down), Some(0));
        assert_eq!(typeahead_move(0, 3, TypeaheadMove::Up), Some(2));
        assert_eq!(typeahead_move(2, 3, TypeaheadMove::Home), Some(0));
        assert_eq!(typeahead_move(0, 3, TypeaheadMove::End), Some(2));
        assert_eq!(typeahead_move(0, 0, TypeaheadMove::Down), None);
    }
}
