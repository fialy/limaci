//! The Floating page look (the owner, 2026-12-30): the note is a sheet that
//! floats on one calm ground: the window, the sidebar, the tab row and the
//! right list. The AI panel is a second sheet beside it. Only links, the text
//! cursor and the AI chat's Send and Stop have a colour (`color::link`,
//! `color::caret`; `color::send` is the same in both sets); other buttons,
//! ticks, focus rings and what's chosen are neutral or the text's colour.
//!
//! It comes in two sets of colours (Settings, Look; `theme::Colours`): Grey,
//! white or charcoal, and Paper, warm. A set is one `Table`, and has only
//! colours: sizes, corners and shadows are the same in both. (The old
//! `Theme::Paper`, `design::paper`, is something else and isn't shown.)
//!
//! It answers for the same tokens as Studio (`studio::get` asks here when
//! it's on). What it changes besides is in `design::color`.

use super::hex;
use super::studio::Tok;
use crate::theme::Colours;
use gpui::Hsla;

/// One colour: (light, dark).
pub type Pair = (u32, u32);

/// A set's colours.
pub struct Table {
    /// The note, and the AI panel's sheet.
    pub page: Pair,
    /// The ground the sheets float on: the window, the sidebar, the tab row and
    /// the right list.
    pub surface: Pair,
    /// A text field; in dark one on a menu is a well.
    pub field: Pair,
    /// Above the page in dark, as its shadow hardly shows there.
    pub popover: Pair,
    pub text: Pair,
    pub secondary: Pair,
    pub muted: Pair,
    pub border: Pair,
    /// A field's edge and a switch's track.
    pub input: Pair,
    /// Under the pointer on the ground.
    pub hover: Pair,
    /// Under the pointer, and what's chosen, on a menu or the page: the
    /// ground's own hover would be darker than a menu in dark.
    pub on_menu: Pair,
    /// The sidebar's search field.
    pub search: Pair,
    /// The open note's row and the open tab.
    pub open: Pair,
    /// The one accent: focus rings, ticks, what's chosen; and what's on it.
    pub accent: Pair,
    pub on_accent: Pair,
    /// A filled button's label (its ground is the text's colour), and its
    /// ground under the pointer.
    pub button_label: Pair,
    pub button_hover: Pair,
    /// Links and the text cursor.
    pub link: Pair,
    /// A link to a note that doesn't exist.
    pub link_broken: Pair,
    /// A tick box's line: 3:1 on the page.
    pub tick: Pair,
    /// Under the pointer on the page or in the header.
    pub hover_on_page: Pair,
    /// Code's ground on the page.
    pub code: Pair,
    /// The ground code's words are made to read on: Grey's is its menus' own, as
    /// it was; Paper's code stands on a darker one than that.
    pub code_words_on: Pair,
    /// The person's own message, on the AI panel's sheet.
    pub own_message: Pair,
    /// The AI's message box on the sheet, its edge, what's on it (a chip, a
    /// button under the pointer), and a chip's × under the pointer.
    pub ai_box: Pair,
    pub ai_box_edge: Pair,
    /// The message box's edge while it has the keys: one thin line, no ring.
    pub ai_box_focus: Pair,
    pub on_ai_box: Pair,
    pub on_ai_chip: Pair,
    /// Under the pointer on the AI's sheet: in dark the ground's own hover is
    /// the sheet's colour.
    pub hover_ai: Pair,
    /// The bar above selected text, a mark the selection has: its ground and
    /// its icon.
    pub mark_on: Pair,
    pub mark_on_icon: Pair,
    pub tooltip: Pair,
    pub tooltip_text: Pair,
    /// A delete's red, and what's written on it.
    pub destructive: Pair,
    pub on_destructive: Pair,
    pub warning_soft: Pair,
    /// The flat layout's lines, and a panel's divider pointed at and dragged.
    pub flat_line: Pair,
    pub divider_pointed: Pair,
    pub divider_dragged: Pair,
    /// Words on a menu's lit row, a chip and a second button.
    pub on_wash: Pair,
    /// The words of a chip without a colour of its own.
    pub chip: Pair,
    /// The knob of a switch that's off.
    pub knob: Pair,
}

pub static GREY: Table = Table {
    page: (0xffffff, 0x232427),
    surface: (0xe9eaed, 0x141517),
    field: (0xffffff, 0x232427),
    popover: (0xffffff, 0x292a2e),
    text: (0x1b1c1f, 0xececee),
    secondary: (0x43454b, 0xc1c3c8),
    muted: (0x585b62, 0x9a9da5),
    border: (0xe3e4e8, 0x35373c),
    input: (0xc9cbd1, 0x4a4c53),
    hover: (0xdfe1e5, 0x232427),
    on_menu: (0xeeeff2, 0x33353a),
    search: (0xdcdee2, 0x232427),
    open: (0xffffff, 0x303237),
    accent: (0x444a52, 0xc2c6cc),
    on_accent: (0xffffff, 0x15171a),
    button_label: (0xffffff, 0x141517),
    button_hover: (0x3a3c42, 0xd4d5d9),
    link: (0x1f5fc4, 0x8fb8f5),
    link_broken: (0x73767e, 0x8b8e96),
    tick: (0x8a8d95, 0x777a82),
    hover_on_page: (0xeeeff2, 0x303237),
    code: (0xf3f4f6, 0x1b1c1f),
    code_words_on: (0xeeeff2, 0x33353a),
    own_message: (0xe9eaed, 0x37393f),
    ai_box: (0xf3f4f6, 0x1b1c1f),
    ai_box_edge: (0xd3d5da, 0x3d3f45),
    ai_box_focus: (0xa9acb3, 0x5d6068),
    on_ai_box: (0xdfe1e5, 0x33353a),
    on_ai_chip: (0xd3d5da, 0x232427),
    hover_ai: (0xdfe1e5, 0x303237),
    mark_on: (0xd3d5da, 0x505259),
    mark_on_icon: (0x1b1c1f, 0xffffff),
    tooltip: (0x1b1c1f, 0x3b3d43),
    tooltip_text: (0xffffff, 0xececee),
    destructive: (0xb8202f, 0xff8a75),
    on_destructive: (0xffffff, 0x1a120d),
    warning_soft: (0xfff3dc, 0x33291a),
    flat_line: (0xd5d7dc, 0x3a3c42),
    divider_pointed: (0xc3c5cb, 0x42454b),
    divider_dragged: (0x8f929a, 0x73767e),
    on_wash: (0x171717, 0xfafafa),
    chip: (0x6b6b6b, 0x9a9da5),
    knob: (0xffffff, 0xffffff),
};

pub static PAPER: Table = Table {
    page: (0xf7f0e4, 0x252320),
    surface: (0xefe5d3, 0x171614),
    field: (0xfbf7ef, 0x252320),
    popover: (0xfbf7ef, 0x2b2925),
    text: (0x2a1d14, 0xedeae4),
    secondary: (0x4a3a2e, 0xc6c1b8),
    muted: (0x685a4e, 0xa09b91),
    border: (0xded7cb, 0x383530),
    input: (0xcbbfad, 0x4e4a43),
    hover: (0xe6dac6, 0x252320),
    on_menu: (0xefe7da, 0x36332e),
    search: (0xe6dac6, 0x252320),
    open: (0xfbf7ef, 0x34312c),
    accent: (0x4f4238, 0xc9c4ba),
    on_accent: (0xfbf7ef, 0x1b1a17),
    button_label: (0xf7f0e4, 0x252320),
    button_hover: (0x46382d, 0xd4d0c8),
    // (The brand's plum, a hair deeper: words on a row under the pointer.)
    link: (0x923ba0, 0xe0a98c),
    link_broken: (0x7b6b5d, 0x938e84),
    tick: (0x8f7d6c, 0x7f7a71),
    hover_on_page: (0xebe3d5, 0x34312c),
    code: (0xede4d4, 0x1b1a17),
    code_words_on: (0xede4d4, 0x1b1a17),
    own_message: (0xe9e1d5, 0x3a3732),
    ai_box: (0xfbf7ef, 0x1b1a17),
    ai_box_edge: (0xd3c8b8, 0x423f39),
    ai_box_focus: (0xb3a390, 0x635e55),
    on_ai_box: (0xe9e1d5, 0x36332e),
    on_ai_chip: (0xd3c8b8, 0x252320),
    hover_ai: (0xe9e1d5, 0x34312c),
    mark_on: (0xd9cdba, 0x57534b),
    mark_on_icon: (0x2a1d14, 0xffffff),
    tooltip: (0x2a1d14, 0x3e3b35),
    tooltip_text: (0xfbf7ef, 0xedeae4),
    destructive: (0xb8202f, 0xff8a75),
    on_destructive: (0xfbf7ef, 0x1b1a17),
    warning_soft: (0xf6e5cc, 0x332a1b),
    flat_line: (0xd8cebd, 0x3d3a34),
    divider_pointed: (0xc9bca8, 0x46423b),
    divider_dragged: (0x8e7f6d, 0x79746a),
    on_wash: (0x2a1d14, 0xedeae4),
    chip: (0x685a4e, 0xa09b91),
    knob: (0xfbf7ef, 0xedeae4),
};

/// The set that shows now.
pub fn table() -> &'static Table {
    match crate::theme::palette() {
        Colours::Grey => &GREY,
        Colours::Paper => &PAPER,
    }
}

/// Token `t` in Floating page.
pub fn value(t: Tok, dark: bool) -> Hsla {
    let c = table();
    let (l, d) = match t {
        Tok::Page | Tok::Panel => c.page,
        Tok::Surface => c.surface,
        Tok::Field => c.field,
        Tok::Popover => c.popover,
        Tok::Text => c.text,
        Tok::Secondary => c.secondary,
        Tok::Muted => c.muted,
        Tok::Border => c.border,
        Tok::Input => c.input,
        Tok::Hover => c.hover,
        Tok::Selected => c.on_menu,
    };
    hex(if dark { d } else { l })
}
