//! The app's shapes: corner radii, the UI's text sizes (not the note's:
//! that's the Editor settings' look) and the menus' measures. The same in
//! every theme: a theme changes colours only (the owner, 2026-12-30).

/// Controls, menus, popups' rows.
pub fn radius() -> f32 {
    6.
}

/// Small chips and marks.
pub fn radius_small() -> f32 {
    4.
}

/// UI text (rows, labels, buttons).
pub fn ui_text() -> f32 {
    13.
}

/// Smaller UI text (notes under a setting, buttons' labels).
pub fn ui_small() -> f32 {
    12.
}

/// Captions.
pub fn ui_caption() -> f32 {
    11.
}

/// A dialog's or full-window message's title (the settings' section
/// titles' size).
pub fn dialog_title() -> f32 {
    17.
}

/// A dialog card's corners.
pub fn dialog_r() -> f32 {
    10.
}

/// A card's or floating bar's corners (a pack's card, the link preview,
/// the format bar).
pub fn card_r() -> f32 {
    10.
}

/// The AI panel's composer's corners.
pub fn composer_r() -> f32 {
    12.
}

/// A toast's corners.
pub fn toast_r() -> f32 {
    8.
}

/// Menus (row 24: one size system, what he's seen since 884 kept): the
/// card's radius and padding, a row's height, radius and side padding,
/// the gap between a row's tick, icon and label, a separator's inset.
pub fn menu_r() -> f32 {
    10.
}
pub fn menu_pad() -> f32 {
    4.
}
pub fn menu_row_h() -> f32 {
    32.
}
pub fn menu_row_r() -> f32 {
    8.
}
pub fn menu_row_px() -> f32 {
    8.
}
pub fn menu_gap() -> f32 {
    8.
}
pub fn rule_inset() -> f32 {
    12.
}
/// Menu text: 14 on a 20 line (row 24 keeps it a point above UI text,
/// for reading at a glance).
pub fn menu_text() -> f32 {
    14.
}
pub fn menu_line() -> f32 {
    20.
}

/// A tooltip's radius and padding.
pub fn tip_r() -> f32 {
    10.
}
pub fn tip_px() -> f32 {
    12.
}
pub fn tip_py() -> f32 {
    6.
}

#[cfg(test)]
mod tests {
    /// The fold changes no size: each is what `design::G` gave.
    #[test]
    fn the_fold_keeps_every_size() {
        use super::*;
        assert_eq!([menu_r(), menu_pad(), menu_row_h(), menu_row_r(), menu_row_px(), menu_gap(), rule_inset()], [10., 4., 32., 8., 8., 8., 12.]);
        assert_eq!([menu_text(), menu_line()], [14., 20.]);
        assert_eq!([tip_r(), tip_px(), tip_py()], [10., 12., 6.]);
        assert_eq!(dialog_title(), 17.);
    }
}

/// The note's sheet: its corners, and the ground left free around it (at
/// its right and bottom, and at its left without the sidebar).
/// Both nothing in the flat layout (`flat`).
pub const SHEET_R: f32 = 12.;
pub const SHEET_GAP: f32 = 8.;
pub fn sheet_r() -> f32 {
    if crate::theme::flat() { 0. } else { SHEET_R }
}
pub fn sheet_gap() -> f32 {
    if crate::theme::flat() { 0. } else { SHEET_GAP }
}
/// The open tab, and one under the pointer: a pill this high.
pub const TAB_H: f32 = 30.;
pub const TAB_R: f32 = 8.;
/// The path row, on top of the sheet.
pub const PATH_H: f32 = 40.;
