//! Window surface and look tokens. The design system in `crate::design`
//! builds on `dark()` and `rgbaf()` here.
//!
//! Layers, deepest first: the page (`color::background`, opaque), the
//! window/sidebar (`window_surface`, glass on macOS), then popovers and
//! menus (`color::popover`), which must stay above the sidebar.

use gpui::{App, Hsla, Rgba, WindowAppearance, WindowBackgroundAppearance};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// Current look. Set from the system (or the `appearance` override) by
/// `sync_dark` before the first frame and whenever the system changes.
#[cfg(not(test))]
static DARK: AtomicBool = AtomicBool::new(true);

// Each test's own, as the theme and the accent are: a window opened in
// another test at the same time asks for its own look.
#[cfg(test)]
thread_local! {
    static DARK: AtomicBool = const { AtomicBool::new(true) };
}

/// The look macOS was last told (`sync_dark`): 0 its own, 1 light, 2 dark.
static TOLD: AtomicU8 = AtomicU8::new(0);

/// Whether the window sits on blurred glass: macOS only (Linux and Windows
/// stay opaque).
pub fn glass() -> bool {
    cfg!(target_os = "macos")
}

/// Blurred on macOS, so the desktop tints the sidebar; opaque elsewhere.
pub fn window_background() -> WindowBackgroundAppearance {
    if glass() {
        WindowBackgroundAppearance::Blurred
    } else {
        WindowBackgroundAppearance::Opaque
    }
}

/// The app's look (the Appearance settings): Paper (Ink's colours in dark:
/// `shown_in`) is the brand's, new libraries start in it (`design::paper`); Studio is
/// modelled on Claude's desktop app (`design::studio`); Default, shown as
/// "Classic", is the look before the brand; Ink is the neutral one, white
/// pages (charcoal in dark) with lines and washes in faint ink
/// (`design::ink`). A library that never saved a theme reads as Default, so
/// it looks as it always did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    #[default]
    Default,
    Studio,
    Paper,
    Ink,
    /// The only look the app opens in (the owner, 2026-12-30;
    /// `design::floating`). Never saved: what's saved stays as it was.
    Floating,
}

/// The accent: links, buttons, the caret, selection (not Settings' marks:
/// `design::color::settings`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    #[default]
    Purple,
    /// The brand's (owner, 2026-12-20): new libraries start with it.
    Purpleheart,
    Blue,
    Teal,
    Green,
    Amber,
    Rose,
    Graphite,
    Clay,
}

impl Theme {
    /// The one look the app opens in (the owner, 2026-12-30), whichever theme
    /// and accent are saved; those stay as they are, unread. The other
    /// themes' code is kept, and the tests still draw it.
    pub const SHOWN: Theme = Theme::Floating;
}

impl Accent {
    pub const ALL: [Accent; 9] =
        [Accent::Purpleheart, Accent::Purple, Accent::Blue, Accent::Teal, Accent::Green, Accent::Amber, Accent::Rose, Accent::Graphite, Accent::Clay];

    /// (light, dark, text on it in dark). Each is 4.5:1 as link text on
    /// the pages and as a button's ground (white text on the light one).
    pub fn colors(self) -> (u32, u32, u32) {
        match self {
            Accent::Purple => (0x4b43c4, 0xa9a2f7, 0x17142e),
            // The label in dark is a near-black brown, never white.
            Accent::Purpleheart => (0x7a2d5c, 0xe6a3cc, 0x1a120d),
            Accent::Blue => (0x1f62c9, 0x84b9f3, 0x0b1a2e),
            Accent::Teal => (0x0b6e6e, 0x5fd0c9, 0x062221),
            Accent::Green => (0x237a2f, 0x7fd18a, 0x0b2210),
            Accent::Amber => (0x965000, 0xf3b649, 0x2a1800),
            Accent::Rose => (0xb4234d, 0xf590ad, 0x2e0b16),
            Accent::Graphite => (0x444a52, 0xc2c6cc, 0x15171a),
            // Claude's clay (#d97757), darkened until link text reads.
            Accent::Clay => (0xb4532f, 0xe39272, 0x2a120a),
        }
    }
}

/// How the panels stand in the window (Settings, Look; the owner, 2026-12-30):
/// the same colours either way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    /// The note and the AI panel are sheets with gaps round them.
    #[default]
    Floating,
    /// No gaps, thin lines, and the open tab joins the note (`flat`).
    Flat,
}

/// The colours of the look the app opens in (Settings, Look; the owner,
/// 2026-12-30), light and dark: `design::floating` has both. Not the old
/// saved theme: `Theme::Paper` isn't read for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Colours {
    /// White or charcoal, and cool greys.
    #[default]
    Grey,
    /// Warm: cream and brown.
    Paper,
}

thread_local! {
    static PALETTE: std::cell::Cell<Colours> = const { std::cell::Cell::new(Colours::Grey) };
    static LAYOUT: std::cell::Cell<Layout> = const { std::cell::Cell::new(Layout::Floating) };
    static THEME: std::cell::Cell<Theme> = const { std::cell::Cell::new(Theme::Default) };
    static ACCENT: std::cell::Cell<Accent> = const { std::cell::Cell::new(Accent::Purple) };
}

pub fn theme() -> Theme {
    THEME.with(|t| t.get())
}

pub fn set_theme(t: Theme) {
    THEME.with(|c| c.set(t));
}

pub fn layout() -> Layout {
    LAYOUT.with(|l| l.get())
}

pub fn set_layout(l: Layout) {
    LAYOUT.with(|c| c.set(l));
}

/// The set of colours that shows (`colours` is the theme's).
pub fn palette() -> Colours {
    PALETTE.with(|c| c.get())
}

pub fn set_palette(p: Colours) {
    PALETTE.with(|c| c.set(p));
}

pub fn flat() -> bool {
    layout() == Layout::Flat
}

pub fn accent() -> Accent {
    ACCENT.with(|a| a.get())
}

pub fn set_accent(a: Accent) {
    ACCENT.with(|c| c.set(a));
}

/// The theme and accent whose colours `t` with `a` is drawn in: Paper in
/// dark is Ink's dark, and its Purpleheart is Ink's Blue there (owner,
/// 2026-12-29); another accent stays. Floating page has one accent,
/// neutral, whichever is saved. What's saved doesn't change.
pub fn shown_in(t: Theme, a: Accent, dark: bool) -> (Theme, Accent) {
    if t == Theme::Floating {
        return (t, Accent::Graphite);
    }
    if t != Theme::Paper || !dark {
        return (t, a);
    }
    (Theme::Ink, if a == Accent::Purpleheart { Accent::Blue } else { a })
}

/// The theme whose colours show now. Only for colours: the settings
/// go by `theme`. Shapes, sizes and times are the same in every theme.
pub fn colours() -> Theme {
    shown_in(theme(), accent(), dark()).0
}

/// The accent that shows now (`accent` is the saved one).
pub fn shown_accent() -> Accent {
    shown_in(theme(), accent(), dark()).1
}

pub fn dark() -> bool {
    #[cfg(test)]
    return DARK.with(|d| d.load(Ordering::Relaxed));
    #[cfg(not(test))]
    DARK.load(Ordering::Relaxed)
}

/// Switch the look; true when it changed.
pub fn set_dark(v: bool) -> bool {
    #[cfg(test)]
    return DARK.with(|d| d.swap(v, Ordering::Relaxed)) != v;
    #[cfg(not(test))]
    {
        DARK.swap(v, Ordering::Relaxed) != v
    }
}

/// Draw light or dark as the `appearance` meta (`system` / `light` /
/// `dark`, default `system`) and the Mac say. True when the look changed.
/// What macOS draws for the app (its messages, menus, file panels) gets the
/// chosen look too, or follows the Mac again: without it, a message is dark
/// over a light app when the Mac is dark. So the Mac's look is asked for
/// after, and of the app: a window's own (`Window::appearance`) still says
/// the last chosen one until GPUI hears of the change.
pub fn sync_dark(cx: &App) -> bool {
    let chosen = chosen_dark(crate::persistence::read_meta("appearance").as_deref());
    // Only a new choice: macOS tells every window, and they ask here again.
    let told = chosen.map_or(0, |dark| 1 + dark as u8);
    if TOLD.swap(told, Ordering::Relaxed) != told {
        cx.set_window_appearance(chosen.map(|dark| if dark { WindowAppearance::Dark } else { WindowAppearance::Light }));
    }
    set_dark(chosen.unwrap_or_else(|| matches!(cx.window_appearance(), WindowAppearance::Dark | WindowAppearance::VibrantDark)))
}

/// The `appearance` meta: `light` or `dark` chosen (is it dark?), or
/// `None` to follow the Mac.
fn chosen_dark(pref: Option<&str>) -> Option<bool> {
    match pref {
        Some("light") => Some(false),
        Some("dark") => Some(true),
        _ => None,
    }
}

/// A literal colour, never adapted (shadows, scrims, glyphs over images).
pub fn rgbaf(r: u8, g: u8, b: u8, a: f32) -> Hsla {
    Rgba {
        r: r as f32 / 255.,
        g: g as f32 / 255.,
        b: b as f32 / 255.,
        a,
    }
    .into()
}

/// Window/sidebar surface, light: a cool light grey (Quiet's window).
const WINDOW_LIGHT: u32 = 0xeff0f1;
/// Window/sidebar surface, dark: a step above the #1c1c1c page.
const WINDOW_DARK: u32 = 0x262727;
/// The window surface's opacity on glass: the desktop tints it slightly.
const GLASS_ALPHA: f32 = 0.84;

/// The surface the sidebar and title bar sit on (the window's own
/// background), a step away from the page (`design::color::background()`)
/// so the two read as separate planes. On macOS it's 84% over the blurred
/// desktop; elsewhere opaque.
pub fn window_surface() -> Hsla {
    if let Some(c) = crate::design::studio::get(crate::design::studio::Tok::Surface) {
        return c;
    }
    let mut c: Hsla = gpui::rgb(if dark() { WINDOW_DARK } else { WINDOW_LIGHT }).into();
    if glass() {
        c.a = GLASS_ALPHA;
    }
    c
}

/// The title row's ground over the note (the tabs or the breadcrumb).
/// `None`: nothing is painted and the window surface shows, glass
/// included, as in Classic, Studio and Paper. Ink's (and Paper's in dark)
/// is the page, so the row joins the note under it and only the sidebar
/// keeps the surface.
pub fn title_surface() -> Option<Hsla> {
    (colours() == Theme::Ink).then(crate::design::color::background)
}

#[cfg(test)]
mod tests {
    /// macOS's own messages take the look chosen in the app, and follow the
    /// Mac only when the app does.
    #[test]
    fn a_chosen_look_is_macos_s_too_and_system_follows_the_mac() {
        assert_eq!(super::chosen_dark(Some("light")), Some(false));
        assert_eq!(super::chosen_dark(Some("dark")), Some(true));
        assert_eq!([Some("system"), Some("neon"), None].map(super::chosen_dark), [None; 3]);
    }
}
