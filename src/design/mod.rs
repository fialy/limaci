//! Adapted from Quiet.md, Copyright (c) 2026 s1dashu, MIT
//!
//!
//! The system is shadcn/ui's Neutral theme on Vega's geometry: 36pt controls
//! at 8pt corners, 8pt menus over 6pt rows of 32, popovers padded 16. Popovers
//! and cards take affectUI's edge (`shadow::popover`, `shadow::frame`): one
//! 0.5pt ring and a soft drop. All corners hang off one base radius, `R`.
//!
//! Tokens only — components (button, menu, calendar …) are not ported yet.
//! Every token reads `theme::dark()` when called.
//!
//! Credits: shadcn/ui (MIT), affectUI (MIT, github.com/flohoeller/affectui).

#![allow(dead_code)]

use crate::theme::{dark, rgbaf};
use gpui::{BoxShadow, Hsla, point, px, rgb};

pub mod blink;
pub mod button;
pub mod dialog;
pub mod floating;
pub mod icons;
pub mod ink;
pub mod menu;
pub mod motion;
pub mod pace;
pub mod paced_scroll;
pub mod paper;
pub mod scroll;
pub mod shape;
pub mod studio;
pub mod text_field;
pub mod tooltip;
pub use icons::icon;

pub const CONTROL_CURSOR: gpui::CursorStyle = gpui::CursorStyle::PointingHand;

/// `cursor_control()` on anything styled: the pointer of a control.
pub trait Pointer: gpui::Styled + Sized {
    fn cursor_control(self) -> Self {
        self.cursor(CONTROL_CURSOR)
    }
}
impl<T: gpui::Styled> Pointer for T {}

/// The neutral ramp (Tailwind's neutral, which shadcn's Neutral theme is built from).
pub mod neutral {
    pub const N0: u32 = 0xffffff;
    pub const N50: u32 = 0xfafafa;
    pub const N100: u32 = 0xf5f5f5;
    pub const N200: u32 = 0xe5e5e5;
    pub const N300: u32 = 0xd4d4d4;
    pub const N400: u32 = 0xa1a1a1;
    pub const N500: u32 = 0x737373;
    pub const N600: u32 = 0x525252;
    pub const N700: u32 = 0x404040;
    pub const N800: u32 = 0x262626;
    pub const N900: u32 = 0x171717;
    pub const N950: u32 = 0x0a0a0a;
}

fn hex(v: u32) -> Hsla {
    rgb(v).into()
}
/// `light` in the light look, `dark` in the dark one.
fn pick(light: u32, dark_v: u32) -> Hsla {
    hex(if dark() { dark_v } else { light })
}
/// `b` over `a` at `t` (0 is `a`), mixed in sRGB as the token table's
/// hexes were; opaque.
/// A toast's ground: the field colour (`color::toast_surface`) with a
/// hairline, no shadow, as the note's save and sync notices have it. Every
/// toast and the mic's pill stand on it (one toast look; coordination,
/// 2026-12-23).
pub fn toast_ground<E: gpui::Styled>(e: E) -> E {
    e.bg(color::toast_surface()).border_1().border_color(color::border())
}

/// A toast: its ground, 12 by 8 inside, corners 8 (`shape::toast_r`), UI
/// text.
pub fn toast<E: gpui::Styled>(e: E) -> E {
    toast_ground(e).px(px(12.)).py(px(8.)).rounded(px(shape::toast_r())).text_size(px(shape::ui_text())).text_color(color::foreground())
}

pub fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (gpui::Rgba::from(a), gpui::Rgba::from(b));
    let m = |x: f32, y: f32| x + (y - x) * t;
    gpui::Rgba { r: m(a.r, b.r), g: m(a.g, b.g), b: m(a.b, b.b), a: 1. }.into()
}
/// `c / a` in Tailwind: the colour at an opacity.
pub fn alpha(mut h: Hsla, a: f32) -> Hsla {
    h.a *= a;
    h
}

/// Semantic colours: shadcn's theme variables (Neutral).
///
/// Our dark page is lighter than shadcn's (0x1c1c1c) and the sidebar lighter
/// still (`theme::window_surface`), so popovers/cards sit above both
/// (#2c2c2e) and `accent` on them follows (#3a3a3c).
pub mod color {
    use super::{alpha, dark, hex, mix, neutral::*, pick};
    use super::floating::table;
    use crate::theme::Theme;
    use gpui::Hsla;

    /// Paper, Studio and Ink carry the brand's level-b accents and the
    /// table's newer tokens; Classic keeps the look from before.
    fn branded() -> bool {
        crate::theme::theme() != Theme::Default
    }

    fn floating() -> bool {
        crate::theme::colours() == Theme::Floating
    }
    fn of((light, dark_v): (u32, u32)) -> Hsla {
        pick(light, dark_v)
    }

    pub fn foreground() -> Hsla {
        if let Some(c) = super::studio::get(super::studio::Tok::Text) {
            return c;
        }
        pick(N950, N50)
    }
    /// The page under everything — the note's own ground.
    /// The page (the note column): white; dark #1c1c1c, the deepest layer.
    pub fn background() -> Hsla {
        if let Some(c) = super::studio::get(super::studio::Tok::Page) {
            return c;
        }
        pick(N0, 0x1c1c1c)
    }
    /// The note's body text: near-black #1f2225; dark a soft cool white
    /// (#dbe0e9), easier on long reading than `foreground`'s N50. UI
    /// labels keep `foreground`.
    pub fn page_text() -> Hsla {
        if let Some(c) = super::studio::get(super::studio::Tok::Text) {
            return c;
        }
        pick(0x1f2225, 0xdbe0e9)
    }
    /// Menus, popovers, cards: white; dark #2c2c2e, above the sidebar
    /// (#262727) so a menu over it doesn't disappear into it.
    pub fn popover() -> Hsla {
        if let Some(c) = super::studio::get(super::studio::Tok::Popover) {
            return c;
        }
        pick(N0, 0x2c2c2e)
    }
    /// The agent panel: between the note (`background()`) and the
    /// window surface, so it reads apart from both the editor and the
    /// sidebars. Light #f7f7f8, dark #222223.
    pub fn agent_surface() -> Hsla {
        if let Some(c) = super::studio::get(super::studio::Tok::Panel) {
            return c;
        }
        pick(0xf7f7f8, 0x222223)
    }
    pub fn card() -> Hsla {
        popover()
    }
    /// The app's accent: the icon's purple, as on the iPhone
    /// (`AccentColor`).
    pub const BRAND_LIGHT: u32 = 0x4b43c4;
    pub const BRAND_DARK: u32 = 0xa9a2f7;
    /// Text on the accent: white; on the light dark-mode purple, a deep
    /// one (white would be too faint).
    pub const PRIMARY_FG_LIGHT: u32 = N0;
    pub const PRIMARY_FG_DARK: u32 = 0x17142e;
    /// The accent setting (`theme::accent`); Purple is `BRAND_*`.
    pub fn brand() -> Hsla {
        of(accent_pair())
    }
    /// The brand's plum, the icon's violet plum (owner, 2026-12-31), in
    /// every look and with every accent: the thinking mark, Send, the first
    /// page. The website has the same.
    pub const PLUM: (u32, u32) = (0x953ea3, 0xe19feb);
    pub fn plum() -> Hsla {
        of(PLUM)
    }
    /// Words and signs on it.
    pub fn on_plum() -> Hsla {
        pick(0xffffff, 0x1a120d)
    }
    /// The accent in light and in dark: the saved one's, or Floating
    /// page's own.
    pub fn accent_pair() -> (u32, u32) {
        if floating() {
            return table().accent;
        }
        let (l, d, _) = crate::theme::shown_accent().colors();
        (l, d)
    }
    /// Buttons, ticked to-dos, what's chosen: the accent (in Settings,
    /// `settings::mark`).
    pub fn primary() -> Hsla {
        brand()
    }
    pub fn primary_foreground() -> Hsla {
        if floating() {
            return of(table().on_accent);
        }
        pick(PRIMARY_FG_LIGHT, crate::theme::shown_accent().colors().2)
    }
    /// A filled text button (`button::Kind::Primary`): the accent; Ink's
    /// is its text colour, near-black (near-white in dark), whatever the
    /// accent (Paper's is the accent in dark too). Ticks and what's chosen
    /// stay `primary` (not in Settings: `settings::mark`).
    pub fn button_primary() -> Hsla {
        if floating() {
            return foreground();
        }
        if crate::theme::theme() == Theme::Ink {
            return pick(0x191919, 0xefefef);
        }
        primary()
    }
    pub fn button_primary_foreground() -> Hsla {
        if floating() {
            return of(table().button_label);
        }
        if crate::theme::theme() == Theme::Ink {
            return pick(0xffffff, 0x191919);
        }
        primary_foreground()
    }
    pub fn button_primary_hover() -> Hsla {
        if floating() {
            return of(table().button_hover);
        }
        if crate::theme::theme() == Theme::Ink {
            return pick(0x3c3c3c, 0xd7d7d7);
        }
        primary_hover()
    }
    /// A Send that can't be pressed (`send` is one that can, and Stop):
    /// Floating's is its main button's. In the older themes both are the
    /// accent; Ink's is the brand's Purpleheart (`docs/design/brand.md`),
    /// Blue in dark (owner, 2026-12-29: no pink there), whatever the accent.
    pub fn signature() -> Hsla {
        if floating() {
            return button_primary();
        }
        if crate::theme::theme() == Theme::Ink {
            return pick(0x7a2d5c, 0x84b9f3);
        }
        primary()
    }
    pub fn signature_foreground() -> Hsla {
        if floating() {
            return button_primary_foreground();
        }
        if crate::theme::theme() == Theme::Ink {
            return pick(0xffffff, 0x0b1a2e);
        }
        primary_foreground()
    }
    pub fn signature_hover() -> Hsla {
        alpha(signature(), 0.8)
    }
    /// A Send that can be pressed, and the Stop it turns into: the icon's
    /// plum (the owner, 2026-12-30: no other button). The same in both sets of colours and
    /// both layouts, whatever accent is saved. The older themes keep theirs.
    pub fn send() -> Hsla {
        if floating() { plum() } else { signature() }
    }
    pub fn send_foreground() -> Hsla {
        if floating() { on_plum() } else { signature_foreground() }
    }
    pub fn send_hover() -> Hsla {
        if floating() { pick(0xa248b1, 0xebb8f3) } else { signature_hover() }
    }
    /// Selected text's fill: the accent, faint (25% in the brand themes).
    pub fn selection() -> Hsla {
        if branded() {
            return alpha(brand(), 0.25);
        }
        alpha(brand(), if dark() { 0.30 } else { 0.18 })
    }
    /// The same over a fill already (a table's header row): a step more.
    pub fn selection_strong() -> Hsla {
        alpha(brand(), if dark() { 0.40 } else { 0.26 })
    }
    /// The text caret.
    pub fn caret() -> Hsla {
        if floating() {
            return link();
        }
        brand()
    }
    /// Tooltips stay neutral, so they don't read as buttons. Ink's is
    /// dark in both looks (a raised grey in dark).
    pub fn tooltip() -> Hsla {
        if floating() {
            return of(table().tooltip);
        }
        if crate::theme::colours() == Theme::Ink {
            return pick(0x0b0b0b, 0x303030);
        }
        pick(N900, N200)
    }
    pub fn tooltip_foreground() -> Hsla {
        if floating() {
            return of(table().tooltip_text);
        }
        if crate::theme::colours() == Theme::Ink {
            return pick(0xffffff, 0xededed);
        }
        pick(N50, N900)
    }
    /// A tooltip's shortcut, quieter than its label. Ink's is its own
    /// label's colour (the accent's label would be navy on its dark grey).
    pub fn tooltip_key() -> Hsla {
        if floating() || crate::theme::colours() == Theme::Ink {
            return tooltip_foreground().opacity(0.6);
        }
        primary_foreground().opacity(0.6)
    }
    pub fn secondary() -> Hsla {
        if let Some(c) = super::studio::get(super::studio::Tok::Selected) {
            return c;
        }
        pick(N100, N800)
    }
    pub fn secondary_foreground() -> Hsla {
        if floating() {
            return of(table().on_wash);
        }
        pick(N900, N50)
    }
    /// What is selected.
    pub fn muted() -> Hsla {
        if let Some(c) = super::studio::get(super::studio::Tok::Selected) {
            return c;
        }
        pick(N100, N800)
    }
    /// The words of `chip::neutral`.
    pub fn chip_words() -> Hsla {
        if floating() {
            return of(table().chip);
        }
        if dark() { muted_foreground() } else { hex(0x6b6b6b) }
    }
    /// Captions, icons, row numbers.
    pub fn muted_foreground() -> Hsla {
        if let Some(c) = super::studio::get(super::studio::Tok::Muted) {
            return c;
        }
        pick(N500, N400)
    }
    pub fn placeholder() -> Hsla {
        muted_foreground()
    }
    /// An empty block's quiet word ("Heading 1", "List"): quieter than
    /// muted, muted at 60% on the page, opaque. Every theme follows it, as
    /// it's made from the theme's own two (coordination for the owner,
    /// 2026-12-23).
    pub fn hint() -> Hsla {
        super::mix(background(), muted_foreground(), 0.6)
    }
    /// Under the pointer; a ghost button that is on.
    /// A hovered menu row: dark #3a3a3c, a step above `popover`.
    pub fn accent() -> Hsla {
        if floating() {
            return of(table().on_menu);
        }
        if let Some(c) = super::studio::get(super::studio::Tok::Hover) {
            return c;
        }
        pick(N100, 0x3a3a3c)
    }
    pub fn accent_hover() -> Hsla {
        if floating() {
            return of(table().on_menu);
        }
        if let Some(c) = super::studio::get(super::studio::Tok::Hover) {
            return c;
        }
        if dark() {
            alpha(hex(N0), 0.06)
        } else {
            accent()
        }
    }
    pub fn accent_foreground() -> Hsla {
        if floating() {
            return of(table().on_wash);
        }
        pick(N900, N50)
    }
    pub fn destructive() -> Hsla {
        // In dark the brand themes' red leans orange, apart from the pink
        // accent, and takes a dark label (`destructive_fg`).
        match crate::theme::colours() {
            Theme::Paper => return hex(0xc4122b),
            Theme::Studio => return pick(0xd6000a, 0xff7a59),
            Theme::Ink => return pick(0xc83839, 0xff7a59),
            Theme::Floating => return of(table().destructive),
            Theme::Default => {}
        }
        pick(0xe7000b, 0xff6467)
    }
    /// A filled button that deletes ("Delete" on the AI's question):
    /// deeper than `destructive` in dark, so white text on it reads
    /// (at least 4.5:1 in both).
    pub const DELETE_FILL_LIGHT: u32 = 0xe7000b;
    pub const DELETE_FILL_DARK: u32 = 0xc93a36;
    pub const DELETE_FILL_FG: u32 = 0xffffff;
    pub fn delete_fill() -> Hsla {
        pick(DELETE_FILL_LIGHT, DELETE_FILL_DARK)
    }
    pub fn delete_fill_foreground() -> Hsla {
        hex(DELETE_FILL_FG)
    }
    /// The wavy line under a misspelled word: the system's red, a touch
    /// lighter on dark ground.
    pub fn spelling() -> Hsla {
        pick(0xe5383b, 0xff5f5f)
    }
    /// A link: the accent, without an underline.
    pub fn link() -> Hsla {
        if floating() {
            return of(table().link);
        }
        brand()
    }
    /// A link's underline: the accent at 60% over the page in the brand
    /// themes (3:1 or more, so a link doesn't rest on colour alone); the
    /// accent itself in Classic.
    pub fn link_underline() -> Hsla {
        if branded() {
            return mix(background(), link(), 0.6);
        }
        ring()
    }
    /// Under the pointer on the page or in the header (a step off the
    /// page, where `sidebar_hover` is a step off the sidebar).
    pub fn hover_on_page() -> Hsla {
        match crate::theme::colours() {
            Theme::Paper => hex(0xe9e1d5),
            Theme::Studio => pick(0xe8e8e8, 0x232323),
            Theme::Ink => pick(0xf2f2f2, 0x2a2a2a),
            Theme::Floating => of(table().hover_on_page),
            Theme::Default => muted(),
        }
    }
    /// Inline code's and code blocks' ground.
    pub fn code_fill() -> Hsla {
        match crate::theme::colours() {
            Theme::Paper => hex(0xe9e1d5),
            Theme::Studio => pick(0xe8e8e8, 0x212121),
            Theme::Ink => pick(0xf2f2f2, 0x252525),
            Theme::Floating => of(table().code),
            Theme::Default => muted(),
        }
    }
    /// The ground code's words are made to read on (`highlight`).
    pub fn code_words_on() -> Hsla {
        if floating() { of(table().code_words_on) } else { muted() }
    }
    /// The label on `destructive`: dark in the brand themes' dark mode
    /// (white on the orange-red would fail).
    pub fn destructive_fg() -> Hsla {
        if floating() {
            return of(table().on_destructive);
        }
        if branded() {
            return pick(N0, 0x1a120d);
        }
        hex(N0)
    }
    /// A quote's rule: muted at 40% over the page in the brand themes.
    pub fn quote_rule() -> Hsla {
        if branded() {
            return mix(background(), muted_foreground(), 0.4);
        }
        border()
    }
    /// The person's own message in the AI panel: a step off the panel.
    pub fn own_message() -> Hsla {
        if floating() {
            return of(table().own_message);
        }
        muted()
    }
    /// The bar above selected text: the ground and the icon of a mark the
    /// selection has, and the icon of one it hasn't.
    pub fn mark_on() -> (Hsla, Hsla) {
        if floating() { (of(table().mark_on), of(table().mark_on_icon)) } else { (alpha(primary(), 0.16), primary()) }
    }
    pub fn mark_off() -> Hsla {
        if floating() { muted_foreground() } else { foreground() }
    }
    /// Under the pointer on the AI panel.
    pub fn hover_on_ai() -> Hsla {
        if floating() { of(table().hover_ai) } else { sidebar_hover() }
    }
    /// The AI's message box, its edge without the keys, and what's on it: a
    /// chip, or a button under the pointer.
    pub fn ai_box() -> Hsla {
        if floating() { of(table().ai_box) } else { popover() }
    }
    pub fn ai_box_edge() -> Hsla {
        if floating() { of(table().ai_box_edge) } else { gpui::transparent_black() }
    }
    /// The message box's edge while it has the keys.
    pub fn ai_box_focus() -> Hsla {
        if floating() { of(table().ai_box_focus) } else { quiet_line() }
    }
    /// A question that waits in the chat: its line.
    pub fn waiting_edge() -> Hsla {
        if floating() { of(table().ai_box_edge) } else { border() }
    }
    pub fn on_ai_box() -> Hsla {
        if floating() { of(table().on_ai_box) } else { muted() }
    }
    /// The card with the AI's question, and its line: as the message box.
    pub fn ask_card() -> Hsla {
        if floating() { ai_box() } else { card() }
    }
    pub fn ask_edge() -> Hsla {
        if floating() { ai_box_edge() } else { border() }
    }
    /// The × of a chip in it, under the pointer.
    pub fn on_ai_chip() -> Hsla {
        if floating() { of(table().on_ai_chip) } else { sidebar_hover() }
    }
    /// The pane beside a recording: on the window's ground, not a sheet.
    pub fn said_surface() -> Hsla {
        if floating() { crate::theme::window_surface() } else { agent_surface() }
    }
    /// A line that says where the keys are without calling for the eye (the
    /// AI's message box), and "Untitled" on the page.
    pub fn quiet_line() -> Hsla {
        if floating() {
            return of(table().tick);
        }
        muted_foreground()
    }
    /// A link to a note that doesn't exist.
    pub fn link_broken() -> Hsla {
        if floating() {
            return of(table().link_broken);
        }
        alpha(muted_foreground(), 0.7)
    }
    /// A block a link just opened at, briefly.
    pub fn flash() -> Hsla {
        alpha(pick(0xf5c400, 0xe0b000), if dark() { 0.25 } else { 0.3 })
    }
    /// Vim's search matches: a yellow tint under the text.
    pub fn search_match() -> Hsla {
        alpha(pick(0xf5c400, 0xe0b000), if dark() { 0.35 } else { 0.4 })
    }
    pub fn destructive_soft() -> Hsla {
        alpha(destructive(), if dark() { 0.2 } else { 0.1 })
    }
    pub fn destructive_hover() -> Hsla {
        alpha(destructive(), if dark() { 0.3 } else { 0.2 })
    }
    pub fn warning() -> Hsla {
        pick(0xfe9a00, 0xffb900)
    }
    pub fn warning_foreground() -> Hsla {
        // #bb4d00 is 4.03:1 on the Paper sidebar; #a34300 passes.
        if branded() {
            return pick(0xa34300, 0xffd230);
        }
        pick(0xbb4d00, 0xffd230)
    }
    pub fn warning_soft() -> Hsla {
        match crate::theme::colours() {
            Theme::Paper => return hex(0xf6e5cc),
            Theme::Studio => return pick(0xfaecd6, 0x302509),
            Theme::Ink => return pick(0xfff6e3, 0x2b2519),
            Theme::Floating => return of(table().warning_soft),
            Theme::Default => {}
        }
        alpha(warning(), if dark() { 0.15 } else { 0.1 })
    }
    pub fn success() -> Hsla {
        pick(0x00a63e, 0x00c950)
    }
    pub fn success_foreground() -> Hsla {
        hex(N0)
    }
    /// A 1pt line in the AI panel: a turn's edges, a choice's frame.
    pub fn panel_hairline() -> Hsla {
        border()
    }
    /// The flat layout's lines between the panels and round the open tab.
    pub fn flat_line() -> Hsla {
        of(table().flat_line)
    }
    /// A panel's divider, pointed at and while it's dragged.
    pub fn divider_pointed() -> Hsla {
        of(table().divider_pointed)
    }
    pub fn divider_dragged() -> Hsla {
        of(table().divider_dragged)
    }
    /// A to-do's empty box.
    pub fn tick_box() -> Hsla {
        if floating() { of(table().tick) } else { border() }
    }
    pub fn border() -> Hsla {
        if let Some(c) = super::studio::get(super::studio::Tok::Border) {
            return c;
        }
        if dark() {
            alpha(hex(N0), 0.10)
        } else {
            hex(N200)
        }
    }
    pub fn input() -> Hsla {
        if let Some(c) = super::studio::get(super::studio::Tok::Input) {
            return c;
        }
        if dark() {
            alpha(hex(N0), 0.15)
        } else {
            hex(N200)
        }
    }
    /// Focus rings and active edges: the accent.
    pub fn ring() -> Hsla {
        brand()
    }
    pub fn field() -> Hsla {
        if let Some(c) = super::studio::get(super::studio::Tok::Field) {
            return c;
        }
        if dark() {
            alpha(input(), 0.30)
        } else {
            hex(N0)
        }
    }
    /// A framed field's 1pt edge while it hasn't the keys: `at_rest` (the
    /// border or the input colour, as the field had it). Ink's field is a
    /// wash without an edge, so there it's clear; the 1pt stays, so the
    /// text doesn't move and the focus ring still colours it.
    pub fn field_edge(at_rest: Hsla) -> Hsla {
        if crate::theme::colours() == Theme::Ink {
            return gpui::transparent_black();
        }
        at_rest
    }
    /// What floats over the note and must stay opaque (a toast, the find
    /// bar): the field colour; Ink's field is a wash, so its popover.
    pub fn toast_surface() -> Hsla {
        if floating() || crate::theme::colours() == Theme::Ink {
            return popover();
        }
        field()
    }
    pub fn field_hover() -> Hsla {
        if dark() {
            alpha(input(), 0.50)
        } else {
            field()
        }
    }
    pub fn muted_half() -> Hsla {
        alpha(muted(), 0.5)
    }
    pub fn primary_hover() -> Hsla {
        alpha(primary(), 0.8)
    }
    pub fn secondary_hover() -> Hsla {
        let mut h = secondary();
        h.l = h.l * 0.95 + foreground().l * 0.05;
        h
    }
    pub fn switch_off() -> Hsla {
        if dark() { alpha(input(), 0.8) } else { input() }
    }
    pub fn disabled() -> Hsla {
        alpha(muted_foreground(), 0.5)
    }
    pub fn overlay() -> Hsla {
        crate::theme::rgbaf(0, 0, 0, 0.1)
    }
    /// The dimming behind a modal (the ⌘K search): black at 55%, in both
    /// looks.
    pub fn scrim() -> Hsla {
        crate::theme::rgbaf(0, 0, 0, 0.55)
    }

    // ---- sidebar surface tokens (ported from quiet-md/src/theme.rs:485–503)
    //
    // Rows paint over the sidebar's own background (`crate::theme::window_surface`),
    // so the hover / selected tints are subtle washes on top of that rather
    // than full `muted()` blocks. All derived from N1000 with opacities that
    // read the same in light and dark.

    /// Default row text: near-black at 85% (Quiet's N900, #1f2225); dark:
    /// `foreground`, as Quiet found an 85% ink read faint on the dark ground.
    pub fn sidebar_text() -> Hsla {
        if let Some(c) = super::studio::get(super::studio::Tok::Secondary) {
            return c;
        }
        if dark() {
            foreground()
        } else {
            alpha(hex(0x1f2225), 0.85)
        }
    }
    /// Row text when selected / hovered.
    pub fn sidebar_text_on() -> Hsla {
        foreground()
    }
    /// Chevron glyph and row-button icon colour: a caption in the light;
    /// dark: `foreground`, as a thin stroke in `muted_foreground` reads
    /// too faint there (Quiet's `sidebar_chevron`).
    pub fn sidebar_chevron() -> Hsla {
        if dark() && !floating() {
            foreground()
        } else {
            muted_foreground()
        }
    }
    /// Hover wash — very subtle so the drag affordance still reads louder.
    /// Dark: 5% (Quiet's 4.5% read faint on the lighter #262727 glass).
    pub fn sidebar_hover() -> Hsla {
        if let Some(c) = super::studio::get(super::studio::Tok::Hover) {
            return c;
        }
        if dark() {
            alpha(hex(N0), 0.05)
        } else {
            alpha(hex(N950), 0.045)
        }
    }
    /// Selected-row background. Dark: 8% (up from 7.2%, as the hover).
    pub fn sidebar_selected() -> Hsla {
        // Floating page's is the hover's: only what's open is stronger.
        if floating() {
            return sidebar_hover();
        }
        // The brand themes tint it with the accent (level b): 16% over the
        // sidebar, 22% in dark; its text stays AA (10.2 on Paper).
        if branded() {
            let mut side = crate::theme::window_surface();
            side.a = 1.;
            return mix(side, brand(), if dark() { 0.22 } else { 0.16 });
        }
        if let Some(c) = super::studio::get(super::studio::Tok::Selected) {
            return c;
        }
        if dark() {
            alpha(hex(N0), 0.08)
        } else {
            alpha(hex(N950), 0.072)
        }
    }
    /// A chosen row in a menu or a picker, on a popover.
    pub fn menu_selected() -> Hsla {
        if floating() {
            return of(table().on_menu);
        }
        sidebar_selected()
    }
    /// The sidebar's search field.
    pub fn sidebar_search() -> Hsla {
        if floating() { of(table().search) } else { field() }
    }
    /// The selected note, chat and tab in the sidebar, and an open panel's
    /// button in the title row: Paper's is neutral,
    /// without the accent (owner, 2026-12-29), a step past the hover in
    /// both looks; the other themes' is `sidebar_selected`.
    pub fn sidebar_row_selected() -> Hsla {
        if floating() {
            return of(table().open);
        }
        if crate::theme::theme() == Theme::Paper {
            return pick(0xd8c9b0, 0x3a3a3a);
        }
        sidebar_selected()
    }
    /// The selected search result, on a popover: neutral in Paper too, a
    /// step lighter in dark than the sidebar's, as its ground is.
    pub fn search_hit_selected() -> Hsla {
        if floating() {
            return of(table().on_menu);
        }
        if crate::theme::theme() == Theme::Paper {
            return pick(0xd8c9b0, 0x404040);
        }
        sidebar_selected()
    }
    /// The small grey text on it (its path, its snippet, a searched title):
    /// `muted_foreground` alone is under 4.5:1 there.
    pub fn search_hit_quiet() -> Hsla {
        mix(muted_foreground(), foreground(), 0.35)
    }
    /// Settings' card (owner, 2026-12-29, "No pink"): nothing chosen,
    /// focused or on is in the accent there; it's the text's colour.
    /// Paper's values are the design's (light: in dark it has Ink's);
    /// Studio, Ink and Classic take the same steps from their own tokens.
    /// All opaque.
    pub mod settings {
        use super::{Theme, background, dark, foreground, hex, mix, muted_foreground, popover};
        use gpui::Hsla;

        fn paper(v: u32) -> Option<Hsla> {
            (crate::theme::colours() == Theme::Paper).then(|| hex(v))
        }
        /// The Floating page's colours, from its own table.
        fn floating(t: super::super::studio::Tok) -> Option<Hsla> {
            super::floating().then(|| super::super::floating::value(t, dark()))
        }
        /// The chosen outline, a switch that's on, the focus ring, the
        /// check's disc, a filled button, how far a move has come.
        pub fn mark() -> Hsla {
            foreground()
        }
        /// A filled button under the pointer: a step towards the page.
        pub fn mark_hover() -> Hsla {
            mix(mark(), page(), 0.15)
        }
        /// Selected text in a field: the mark, faint.
        pub fn selection() -> Hsla {
            super::alpha(mark(), 0.2)
        }
        /// On `mark`: the knob of a switch that's on, the check, a filled
        /// button's label.
        pub fn on_mark() -> Hsla {
            if dark() || super::floating() { background() } else { hex(0xffffff) }
        }
        /// The knob of a switch that's off.
        pub fn knob_off() -> Hsla {
            if super::floating() { super::of(super::table().knob) } else { hex(0xffffff) }
        }
        /// The track of a switch that's off.
        pub fn track_off() -> Hsla {
            paper(0xb9ab99).unwrap_or_else(|| mix(page(), muted_foreground(), 0.47))
        }
        /// The sections' side, the darkest of the three grounds.
        pub fn side() -> Hsla {
            paper(0xefe5d3).or_else(|| floating(super::super::studio::Tok::Surface)).unwrap_or_else(|| if dark() { background() } else { mix(popover(), foreground(), 0.06) })
        }
        /// The page beside it.
        pub fn page() -> Hsla {
            paper(0xf7f0e4).or_else(|| floating(super::super::studio::Tok::Page)).unwrap_or_else(|| {
                if dark() {
                    // Classic's is glass over the window; here it's solid.
                    let mut c = crate::theme::window_surface();
                    c.a = 1.;
                    c
                } else {
                    mix(popover(), foreground(), 0.025)
                }
            })
        }
        /// A group's box on the page.
        pub fn group() -> Hsla {
            paper(0xfbf7ef).or_else(|| floating(super::super::studio::Tok::Page)).unwrap_or_else(popover)
        }
        /// A text field's fill, always opaque: the focus ring is painted
        /// as a full rectangle behind the field, so it shows through one
        /// without a fill. Ink's steps from the box: its field's wash in
        /// light, the page in dark (the wash there leaves a placeholder at
        /// 4.1:1). On the page itself only the field's edge shows, so here
        /// Ink's fields keep theirs at rest.
        pub fn field() -> Hsla {
            match crate::theme::colours() == Theme::Ink {
                true if dark() => page(),
                true => group().blend(super::field()),
                false => group(),
            }
        }
        /// The selected section, and the chosen assistant's card.
        pub fn selected() -> Hsla {
            if super::floating() {
                return super::of(super::table().open);
            }
            paper(0xddcfb8).unwrap_or_else(|| mix(side(), foreground(), if dark() { 0.14 } else { 0.09 }))
        }
        /// Under the pointer on the side: halfway to `selected`.
        pub fn hover() -> Hsla {
            mix(side(), selected(), 0.5)
        }
        /// Under the pointer in a group's box.
        pub fn group_hover() -> Hsla {
            if super::floating() {
                // Its selected is as white as its page.
                return super::of(super::table().on_menu);
            }
            mix(group(), selected(), 0.5)
        }
        /// Options side by side: their track, and the chosen one's
        /// segment, lighter than the track in both looks.
        pub fn track() -> Hsla {
            paper(0xe9e1d5).unwrap_or_else(|| if dark() { side() } else { mix(group(), foreground(), 0.086) })
        }
        pub fn segment() -> Hsla {
            paper(0xffffff).unwrap_or_else(|| match dark() {
                true => mix(group(), foreground(), 0.16),
                false if super::floating() => popover(),
                false => hex(0xffffff),
            })
        }
        /// Quiet text on the side and on a track. The other themes' muted
        /// is too faint on these greys in light (Classic's is 4.2:1).
        pub fn quiet() -> Hsla {
            if dark() || crate::theme::colours() == Theme::Paper {
                return muted_foreground();
            }
            mix(muted_foreground(), foreground(), 0.3)
        }
    }

    /// Drop indicator while dragging over a row.
    pub fn sidebar_drop() -> Hsla {
        if dark() {
            alpha(hex(N0), 0.05)
        } else {
            alpha(hex(N950), 0.05)
        }
    }
    /// Highlighted drop slot (between rows).
    pub fn sidebar_drop_slot() -> Hsla {
        if dark() {
            alpha(hex(N0), 0.08)
        } else {
            alpha(hex(N950), 0.08)
        }
    }
    /// Glow left behind after a successful drop (fades over ~300ms).
    pub fn sidebar_landed() -> Hsla {
        if dark() {
            alpha(hex(N0), 0.07)
        } else {
            alpha(hex(N950), 0.07)
        }
    }
    /// Rename-field edge (border) colour when focused.
    pub fn sidebar_field_edge() -> Hsla {
        alpha(ring(), 0.60)
    }
    /// Rename-field focus ring (extra outer glow).
    pub fn sidebar_field_ring() -> Hsla {
        alpha(ring(), 0.16)
    }
}

/// Option-colour slots (0..SLOTS): fill + text pairs for tags, chips, row
/// labels. Every slot reads at least 4.5:1 (WCAG AA) on both the page and
/// a menu, verified in Quiet.md's upstream tests.
pub mod chip {
    use super::{alpha, dark, hex};
    use gpui::Hsla;

    /// (light fill, light text, dark fill, dark fill opacity, dark text)
    pub struct Chip(pub u32, pub u32, pub u32, pub f32, pub u32);
    pub const BLUE: Chip = Chip(0xbedbff, 0x193cb8, 0x162456, 0.6, 0x8ec5ff);
    pub const LIME: Chip = Chip(0xd8f999, 0x3c6300, 0x192e03, 0.6, 0x7ccf00);
    pub const YELLOW: Chip = Chip(0xfff085, 0x894b00, 0x432004, 0.6, 0xf0b100);
    pub const ORANGE: Chip = Chip(0xffd6a7, 0x9f2d00, 0x441306, 0.6, 0xff6900);
    pub const ROSE: Chip = Chip(0xffccd3, 0xa50036, 0x4d0218, 0.6, 0xff637e);
    pub const PINK: Chip = Chip(0xfccee8, 0xa3004c, 0x510424, 0.6, 0xfb64b6);
    pub const PURPLE: Chip = Chip(0xe9d4ff, 0x6e11b0, 0x3c0366, 0.6, 0xc27aff);
    pub const CYAN: Chip = Chip(0xa2f4fd, 0x005f78, 0x053345, 0.6, 0x00d3f2);
    pub const SKY: Chip = Chip(0xb8e6fe, 0x00598a, 0x052f4a, 0.6, 0x00bcff);
    pub const ALL: [&Chip; 9] = [
        &BLUE, &LIME, &YELLOW, &ORANGE, &ROSE, &PINK, &PURPLE, &CYAN, &SKY,
    ];
    pub const DEEPER: [Chip; 10] = [
        Chip(0xbacefd, 0x0c296e, 0x193cb8, 0.55, 0xbedbff),
        Chip(0xb7edb1, 0x124b0c, 0x016630, 0.55, 0xb9f8cf),
        Chip(0xf8e6ab, 0x5c3a00, 0x894b00, 0.55, 0xfff085),
        Chip(0xfed4a4, 0x6f3604, 0x9f2d00, 0.55, 0xffd6a7),
        Chip(0xfbbfbc, 0x7a1512, 0x9f0712, 0.55, 0xffc9c9),
        Chip(0xf9aed9, 0x6c0d47, 0xa3004c, 0.55, 0xfccee8),
        Chip(0xcdb2fa, 0x3a1b85, 0x5d0ec0, 0.55, 0xddd6ff),
        Chip(0xa9efe6, 0x06443c, 0x005f5a, 0.55, 0x96f7e4),
        Chip(0xb1e8fc, 0x0a4563, 0x00598a, 0.55, 0xb8e6fe),
        Chip(0xdee0e3, 0x1f2329, 0x404040, 0.8, 0xe5e5e5),
    ];
    pub const SLOTS: usize = 20;

    fn of(c: &Chip) -> (Hsla, Hsla) {
        if dark() {
            (alpha(hex(c.2), c.3), hex(c.4))
        } else {
            (hex(c.0), hex(c.1))
        }
    }
    pub fn colors(i: usize) -> (Hsla, Hsla) {
        of(ALL[i])
    }
    pub fn neutral() -> (Hsla, Hsla) {
        (
            super::color::secondary(),
            super::color::chip_words(),
        )
    }
    pub fn slot(slot: usize) -> (Hsla, Hsla) {
        match slot % SLOTS {
            s @ 0..9 => colors(s),
            9 => neutral(),
            s => of(&DEEPER[s - 10]),
        }
    }
}

/// A menu's width: one of three.
pub mod menu_w {
    pub const SM: f32 = 224.;
    pub const MD: f32 = 256.;
    pub const LG: f32 = 288.;
}

/// Corner radii past the `R` steps.
pub mod radius {
    pub const PILL: f32 = 999.;
}

/// Type sizes (Tailwind's text-sm / text-xs).
pub mod text {
    pub const SM: f32 = 14.;
    pub const SM_LINE: f32 = 20.;
    pub const XS: f32 = 12.;
    pub const XS_LINE: f32 = 16.;
}


/// Touch (iPhone and iPad): the HIG's 44pt targets and 17pt body text.
/// Always `false` here — no mobile build yet.
pub const fn touch() -> bool {
    false
}

/// Shadows: ladder of elevation. 1 resting (`open`, `page`, `xs`,
/// `sm`, `rest`, `frame`, `sheet`), 2 lifted (`toast`), 3 floating (`popover`),
/// 4 modal (`dialog`); `sticky` apart. Heavier in dark so they still read.
pub mod shadow {
    use super::*;

    fn drop(a: f32, y: f32, blur: f32, spread: f32) -> BoxShadow {
        let a = if dark() { (a * 3.).min(0.6) } else { a };
        BoxShadow {
            color: rgbaf(0, 0, 0, a),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: false,
        }
    }
    fn s(c: Hsla, y: f32, blur: f32, spread: f32) -> BoxShadow {
        BoxShadow {
            color: c,
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: false,
        }
    }
    /// affectUI's edge: a ring of `c`, `w` wide, drawn by the shadow.
    pub fn ring(c: Hsla, w: f32) -> BoxShadow {
        s(c, 0., 0., w)
    }
    /// A framed field's focus ring, outside its 1pt border in the ring
    /// colour (`text_field::ring`): a 1pt ring of the accent.
    pub fn focus() -> Vec<BoxShadow> {
        focus_in(color::ring())
    }
    /// `focus` in another colour than the accent (Settings' fields).
    pub fn focus_in(c: Hsla) -> Vec<BoxShadow> {
        vec![ring(c, 1.)]
    }
    /// shadow-xs: fields and outline buttons.
    pub fn xs() -> Vec<BoxShadow> {
        if dark() { vec![] } else { rest() }
    }
    /// Level 1 on an opaque face.
    pub fn rest() -> Vec<BoxShadow> {
        vec![drop(0.05, 1., 2., 0.)]
    }
    /// Level 1, a loose sheet on a page.
    pub fn sheet() -> Vec<BoxShadow> {
        vec![drop(0.035, 8., 22., -2.)]
    }
    /// The note's sheet on the window's ground; none in the flat layout.
    pub fn page() -> Vec<BoxShadow> {
        if crate::theme::flat() {
            return vec![];
        }
        vec![ring(rgbaf(0, 0, 0, 0.08), 0.5), s(rgbaf(0, 0, 0, if dark() { 0.3 } else { 0.07 }), 2., 8., 0.)]
    }
    /// What's open: its note's row in the sidebar, and its tab.
    pub fn open() -> Vec<BoxShadow> {
        vec![s(rgbaf(0, 0, 0, if dark() { 0.3 } else { 0.1 }), 1., 2., 0.)]
    }
    /// shadow-sm: the picked segment of a segmented control.
    pub fn sm() -> Vec<BoxShadow> {
        if dark() {
            vec![]
        } else {
            vec![drop(0.1, 1., 3., 0.), drop(0.1, 1., 2., -1.)]
        }
    }
    /// A card's edge.
    pub fn frame() -> Vec<BoxShadow> {
        if dark() {
            return vec![
                ring(rgbaf(255, 255, 255, 0.12), 0.5),
                s(rgbaf(0, 0, 0, 0.4), 1., 2., 0.),
            ];
        }
        vec![
            ring(rgbaf(0, 0, 0, 0.10), 0.5),
            s(rgbaf(0, 0, 0, 0.1), 1., 1., -1.),
            s(rgbaf(0, 0, 0, 0.05), 1., 2., 0.),
        ]
    }
    /// Level 1, a card picked among cards edged at rest.
    pub fn picked() -> Vec<BoxShadow> {
        if dark() {
            return vec![
                ring(rgbaf(255, 255, 255, 0.14), 0.5),
                s(rgbaf(0, 0, 0, 0.45), 2., 6., -1.),
                s(rgbaf(0, 0, 0, 0.3), 1., 2., 0.),
            ];
        }
        vec![
            ring(rgbaf(0, 0, 0, 0.10), 0.5),
            s(rgbaf(0, 0, 0, 0.08), 2., 6., -1.),
            s(rgbaf(0, 0, 0, 0.05), 1., 2., 0.),
        ]
    }
    /// Level 3, affectUI's popover edge (menus, popovers, floating panels).
    pub fn popover() -> Vec<BoxShadow> {
        if dark() {
            return vec![
                ring(rgbaf(255, 255, 255, 0.14), 0.5),
                s(rgbaf(0, 0, 0, 0.6), 12., 32., -8.),
            ];
        }
        vec![
            ring(rgbaf(0, 0, 0, 0.08), 0.5),
            s(rgbaf(0, 0, 0, 0.14), 8., 24., -6.),
            s(rgbaf(0, 0, 0, 0.06), 2., 6., -2.),
        ]
    }
    /// A frozen column's edge over the columns scrolled under it.
    pub fn sticky() -> Vec<BoxShadow> {
        let side = |a: f32, x: f32, blur: f32, spread: f32| {
            let mut d = drop(a, 0., blur, spread);
            d.offset.x = px(x);
            d
        };
        vec![side(0.1, 1., 3., 0.), side(0.1, 1., 2., -1.)]
    }
    /// Level 4, a dialog.
    pub fn dialog() -> Vec<BoxShadow> {
        if dark() {
            return vec![
                ring(rgbaf(255, 255, 255, 0.14), 0.5),
                s(rgbaf(0, 0, 0, 0.6), 24., 48., -12.),
            ];
        }
        vec![
            ring(rgbaf(0, 0, 0, 0.08), 0.5),
            s(rgbaf(0, 0, 0, 0.18), 24., 48., -12.),
            s(rgbaf(0, 0, 0, 0.06), 4., 12., -4.),
        ]
    }
}

#[cfg(test)]
pub(crate) mod theme_tests;
#[cfg(test)]
mod shape_tests;
#[cfg(test)]
mod accent_tests {
    use super::color;
    use super::neutral::N0;

    /// WCAG's contrast ratio of two colours.
    fn contrast(a: u32, b: u32) -> f32 {
        fn lum(v: u32) -> f32 {
            let ch = |s: u32| {
                let x = ((v >> s) & 0xff) as f32 / 255.;
                if x <= 0.03928 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch(16) + 0.7152 * ch(8) + 0.0722 * ch(0)
        }
        let (a, b) = (lum(a), lum(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn the_brand_is_the_iphones_purple_and_primary_is_the_brand() {
        assert_eq!((color::BRAND_LIGHT, color::BRAND_DARK), (0x4b43c4, 0xa9a2f7));
        assert_eq!(color::primary(), color::brand());
        assert_eq!(color::link(), color::brand());
        assert_eq!(color::ring(), color::brand());
    }

    #[test]
    fn white_on_the_delete_button_is_readable() {
        for fill in [color::DELETE_FILL_LIGHT, color::DELETE_FILL_DARK] {
            assert!(contrast(color::DELETE_FILL_FG, fill) >= 4.5, "{fill:06x}: {:.2}", contrast(color::DELETE_FILL_FG, fill));
        }
    }

    #[test]
    fn text_on_the_brand_and_links_on_the_page_are_readable() {
        assert!(contrast(color::PRIMARY_FG_LIGHT, color::BRAND_LIGHT) >= 4.5);
        assert!(contrast(color::PRIMARY_FG_DARK, color::BRAND_DARK) >= 4.5);
        // Links: on the page, on popovers and on the agent panel.
        for bg in [N0, 0xf7f7f8] {
            assert!(contrast(color::BRAND_LIGHT, bg) >= 4.5, "{bg:x}");
        }
        for bg in [0x1c1c1c, 0x2c2c2e, 0x222223] {
            assert!(contrast(color::BRAND_DARK, bg) >= 4.5, "{bg:x}");
        }
    }
}
