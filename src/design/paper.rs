//! The Paper theme, the brand's look (owner, 2026-12-20). Light only: in
//! dark it has Ink's colours (owner, 2026-12-29; `theme::shown_in`). Every
//! value is from `docs/design/colour-tokens.md`, which gives each one's
//! contrast.
//!
//! It answers for the same tokens as Studio (`studio::get` asks here when
//! Paper is on). The tokens only the brand themes have (the link's
//! underline, code's fill, …) are in `design::color`.

use super::hex;
use super::studio::Tok;
use gpui::Hsla;

/// Token `t` in Paper.
pub fn value(t: Tok) -> Hsla {
    hex(match t {
        Tok::Page => 0xf7f0e4,
        Tok::Surface | Tok::Panel => 0xefe5d3,
        Tok::Field | Tok::Popover => 0xfbf7ef,
        Tok::Text | Tok::Secondary => 0x2a1d14,
        Tok::Muted => 0x6f6054,
        Tok::Border | Tok::Input => 0xded7cb,
        Tok::Hover => 0xe1d7c6,
        // What is selected in the page (and code's ground): a neutral
        // step. The selected sidebar row is tinted (`color::sidebar_selected`).
        Tok::Selected => 0xe9e1d5,
    })
}
