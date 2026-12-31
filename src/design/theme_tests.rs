//! Themes and accents (the Appearance settings): Default keeps today's
//! colours exactly; Studio reads its table; every accent stays readable.

use super::{alpha, color, hex};
use crate::theme::{self, Accent, Theme};

/// WCAG's contrast ratio of two colours.
pub(crate) fn contrast(a: u32, b: u32) -> f32 {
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

/// Light and dark is one global (the theme and accent are per thread), and
/// tests run side by side: every test here that switches it holds this.
static LOOK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) fn hold_look() -> std::sync::MutexGuard<'static, ()> {
    LOOK.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn default_keeps_todays_colours_and_studio_reads_its_table() {
    let _look = hold_look();
    let was = theme::dark();
    theme::set_accent(Accent::Purple);
    for dark in [false, true] {
        theme::set_dark(dark);
        theme::set_theme(Theme::Default);
        let pick = |l: u32, d: u32| hex(if dark { d } else { l });
        assert_eq!(color::background(), pick(0xffffff, 0x1c1c1c));
        assert_eq!(color::foreground(), pick(0x0a0a0a, 0xfafafa));
        assert_eq!(color::page_text(), pick(0x1f2225, 0xdbe0e9));
        assert_eq!(color::popover(), pick(0xffffff, 0x2c2c2e));
        assert_eq!(color::agent_surface(), pick(0xf7f7f8, 0x222223));
        assert_eq!(color::muted(), pick(0xf5f5f5, 0x262626));
        assert_eq!(color::muted_foreground(), pick(0x737373, 0xa1a1a1));
        assert_eq!(color::accent(), pick(0xf5f5f5, 0x3a3a3c));
        let border = if dark { alpha(hex(0xffffff), 0.10) } else { hex(0xe5e5e5) };
        assert_eq!(color::border(), border);
        let mut surface = pick(0xeff0f1, 0x262727);
        if theme::glass() {
            surface.a = 0.84;
        }
        assert_eq!(theme::window_surface(), surface);
        assert_eq!(color::brand(), pick(0x4b43c4, 0xa9a2f7));

        theme::set_theme(Theme::Studio);
        let text = if dark { 0xefefef } else { 0x0b0b0b };
        let ink = if dark { hex(0xffffff) } else { hex(text) };
        assert_eq!(color::background(), pick(0xf9f9f9, 0x0b0b0b));
        assert_eq!(theme::window_surface(), pick(0xfcfcfc, 0x151515), "opaque, no glass");
        assert_eq!(color::agent_surface(), pick(0xfcfcfc, 0x151515));
        assert_eq!(color::field(), pick(0xffffff, 0x1a1a1a));
        assert_eq!(color::popover(), pick(0xffffff, 0x202020));
        assert_eq!(color::foreground(), hex(text));
        assert_eq!(color::page_text(), hex(text));
        assert_eq!(color::sidebar_text(), pick(0x515151, 0xc2c2c2));
        assert_eq!(color::muted_foreground(), pick(0x6b6b6b, 0x878787));
        assert_eq!(color::border(), alpha(ink, 0.10));
        assert_eq!(color::input(), alpha(ink, 0.15));
        let hover = alpha(ink, if dark { 0.075 } else { 0.05 });
        assert_eq!((color::accent(), color::accent_hover(), color::sidebar_hover()), (hover, hover, hover));
        let selected = alpha(ink, if dark { 0.10 } else { 0.08 });
        assert_eq!((color::muted(), color::secondary()), (selected, selected));
        // The selected sidebar row is tinted with the accent (level b), as
        // the token table has it with Purpleheart.
        theme::set_accent(Accent::Purpleheart);
        near(color::sidebar_selected(), pick(0xe7dbe2, 0x43343d));
        near(color::link_underline(), pick(0xad7f9b, 0x8e667f));
        assert_eq!((color::hover_on_page(), color::code_fill()), (pick(0xe8e8e8, 0x232323), pick(0xe8e8e8, 0x212121)));
        assert_eq!((color::destructive(), color::warning_foreground()), (pick(0xd6000a, 0xff7a59), pick(0xa34300, 0xffd230)));
        assert_eq!(color::warning_soft(), pick(0xfaecd6, 0x302509));
        theme::set_accent(Accent::Purple);
        assert_eq!(color::brand(), pick(0x4b43c4, 0xa9a2f7), "Studio uses the accent setting");

        // The accent is the brand: links, buttons, rings.
        theme::set_accent(Accent::Teal);
        let (l, d, on) = Accent::Teal.colors();
        assert_eq!((color::brand(), color::link(), color::primary(), color::ring()), (pick(l, d), pick(l, d), pick(l, d), pick(l, d)));
        assert_eq!(color::primary_foreground(), pick(0xffffff, on));
        theme::set_accent(Accent::Purple);
    }
    theme::set_theme(Theme::Default);
    theme::set_dark(was);
}

#[test]
fn every_accent_is_readable_as_links_and_as_buttons() {
    for a in Accent::ALL {
        let (light, dark, on_dark) = a.colors();
        for page in [0xffffff, 0xf9f9f9, 0xf7f7f8, 0xfafafa] {
            assert!(contrast(light, page) >= 4.5, "{a:?} on {page:06x}: {:.2}", contrast(light, page));
        }
        for page in [0x1c1c1c, 0x0b0b0b, 0x2c2c2e, 0x202020, 0x222223, 0x151515, 0x191919, 0x1f1f1f, 0x303030] {
            assert!(contrast(dark, page) >= 4.5, "{a:?} on {page:06x}: {:.2}", contrast(dark, page));
        }
        assert!(contrast(0xffffff, light) >= 4.5, "white on {a:?}");
        assert!(contrast(on_dark, dark) >= 4.5, "text on {a:?} in dark");
    }
}

#[test]
fn purple_is_the_default_accent_and_clay_is_darkened_to_be_readable() {
    assert_eq!(Accent::default(), Accent::Purple);
    assert_eq!(Accent::Purple.colors(), (0x4b43c4, 0xa9a2f7, 0x17142e));
    assert_ne!(Accent::Clay.colors().0, 0xd97757, "the brand clay is too light for link text");
    assert_eq!(Theme::default(), Theme::Default);
}

/// Paper in light: exactly the table's values
/// (`docs/design/colour-tokens.md`), Purpleheart the accent.
#[test]
fn paper_reads_the_token_table() {
    let _look = hold_look();
    let was = theme::dark();
    theme::set_theme(Theme::Paper);
    theme::set_accent(Accent::Purpleheart);
    theme::set_dark(false);
    assert_eq!(color::background(), hex(0xf7f0e4), "page");
    assert_eq!(theme::window_surface(), hex(0xefe5d3), "sidebar, opaque");
    assert_eq!(color::agent_surface(), hex(0xefe5d3), "the AI panel");
    assert_eq!(color::panel_hairline(), hex(0xded7cb), "between the panels");
    assert_eq!(color::foreground(), hex(0x2a1d14));
    assert_eq!(color::page_text(), hex(0x2a1d14));
    assert_eq!(color::muted_foreground(), hex(0x6f6054));
    assert_eq!(color::border(), hex(0xded7cb));
    assert_eq!(color::sidebar_hover(), hex(0xe1d7c6));
    assert_eq!(color::hover_on_page(), hex(0xe9e1d5));
    assert_eq!(color::popover(), hex(0xfbf7ef));
    assert_eq!(color::code_fill(), hex(0xe9e1d5));
    assert_eq!(color::brand(), hex(0x7a2d5c));
    assert_eq!(color::primary_foreground(), hex(0xffffff));
    assert_eq!(color::destructive(), hex(0xc4122b));
    assert_eq!(color::destructive_fg(), hex(0xffffff));
    assert_eq!(color::warning_foreground(), hex(0xa34300));
    assert_eq!(color::warning_soft(), hex(0xf6e5cc));
    // Mixed from the accent, so another accent follows: within a step
    // of the table's hexes.
    near(color::link_underline(), hex(0xac7b92));
    near(color::sidebar_selected(), hex(0xdcc8c0));
    near(color::quote_rule(), hex(0xc1b6aa));
    theme::set_theme(Theme::Default);
    theme::set_accent(Accent::Purple);
    theme::set_dark(was);
}

/// Everything `color` draws with that a theme decides, to compare looks
/// (not the main button's: Paper's is the accent, Ink's near-white).
fn all_colours() -> Vec<(&'static str, gpui::Hsla)> {
    use color::settings as s;
    macro_rules! list { ($($m:ident $(:: $f:ident)?),* $(,)?) => { vec![$((stringify!($m $(:: $f)?), list!(@ $m $(:: $f)?))),*] }; (@ $f:ident) => { color::$f() }; (@ $m:ident :: $f:ident) => { $m::$f() } }
    let mut all = list![
        background, foreground, page_text, popover, agent_surface, said_surface, ai_box, ai_box_edge, on_ai_box, hover_on_ai, card, brand, primary, primary_foreground, primary_hover, signature, signature_foreground, signature_hover, send, send_foreground, send_hover, selection, selection_strong, caret, tooltip,
        tooltip_foreground, tooltip_key, secondary, secondary_hover, muted, muted_half, muted_foreground, accent, accent_foreground, accent_hover,
        destructive, destructive_fg, link, link_underline, link_broken, hover_on_page, code_fill, quote_rule, flash, warning_foreground,
        warning_soft, panel_hairline, border, input, ring, field, field_hover, toast_surface, switch_off, disabled, sidebar_text, sidebar_text_on,
        sidebar_chevron, sidebar_hover, sidebar_selected, sidebar_field_edge, sidebar_field_ring, s::mark, s::selection, s::on_mark, s::knob_off,
        s::track_off, s::side, s::page, s::group, s::field, s::selected, s::hover, s::group_hover, s::track, s::segment, s::quiet,
    ];
    all.push(("field edge", color::field_edge(color::border())));
    all.push(("window surface", theme::window_surface()));
    all.push(("title row", theme::title_surface().unwrap_or(gpui::transparent_black())));
    all
}

/// Paper in dark is drawn in Ink's dark, Blue for its Purpleheart, and no
/// pink is left (owner, 2026-12-29). The theme and the accent stay as they
/// were saved, and so do Paper's own shapes, sizes and times.
#[test]
fn paper_in_dark_has_inks_colours_and_keeps_the_rest() {
    use super::{motion, shadow, shape};
    let _look = hold_look();
    let was = theme::dark();
    theme::set_dark(true);
    let shapes = || (shape::radius(), shape::ui_text(), shape::ui_small(), shape::ui_caption(), shape::dialog_title(), shape::dialog_r(), shape::composer_r());
    theme::set_theme(Theme::Ink);
    theme::set_accent(Accent::Blue);
    let ink = all_colours();
    theme::set_theme(Theme::Paper);
    theme::set_accent(Accent::Purpleheart);
    assert_eq!(all_colours(), ink);
    assert_eq!(color::signature(), color::brand(), "Send");
    assert_eq!((color::button_primary(), color::button_primary_foreground()), (hex(0x84b9f3), hex(0x0b1a2e)), "a main button, the accent as in light");
    assert_eq!(color::button_primary_hover(), color::primary_hover());
    for (what, c) in all_colours() {
        assert_ne!(hex_of(c), 0xe6a3cc, "{what}");
    }
    assert_eq!((theme::theme(), theme::accent()), (Theme::Paper, Accent::Purpleheart), "as saved");
    assert_eq!(shadow::focus(), vec![shadow::ring(color::ring(), 1.)], "Paper's own ring");
    let dark = (shapes(), motion::pop());
    theme::set_dark(false);
    assert_eq!((shapes(), motion::pop()), dark, "nothing moves between light and dark");
    // Another accent stays in both, on Ink's grounds in dark.
    for a in Accent::ALL.into_iter().filter(|&a| a != Accent::Purpleheart) {
        theme::set_accent(a);
        for dark in [false, true] {
            theme::set_dark(dark);
            let (l, d, _) = a.colors();
            assert_eq!((color::brand(), color::signature()), (hex(if dark { d } else { l }), hex(if dark { d } else { l })), "{a:?} dark={dark}");
        }
        assert_eq!(color::background(), hex(0x191919), "{a:?}");
    }
    // Only Paper: the others are drawn as themselves.
    for t in [Theme::Default, Theme::Studio, Theme::Ink] {
        assert_eq!(theme::shown_in(t, Accent::Purpleheart, true), (t, Accent::Purpleheart));
    }
    theme::set_theme(Theme::Default);
    theme::set_accent(Accent::Purple);
    theme::set_dark(was);
}

/// Paper's blue in dark, as words and as a button, on every ground it can
/// be on.
#[test]
fn papers_blue_reads_on_every_dark_ground() {
    use color::settings as s;
    let _look = hold_look();
    let was = theme::dark();
    theme::set_dark(true);
    theme::set_theme(Theme::Paper);
    theme::set_accent(Accent::Purpleheart);
    let page = color::background();
    let grounds = [
        ("page", page),
        ("sidebar", theme::window_surface()),
        ("selected row", color::sidebar_selected()),
        ("AI panel", color::agent_surface()),
        ("menu", color::popover()),
        ("hover", color::hover_on_page()),
        ("code", color::code_fill()),
        ("warning", color::warning_soft()),
        ("field", page.blend(color::field())),
        ("field in the AI panel", color::agent_surface().blend(color::field())),
        ("Settings' side", s::side()),
        ("Settings' page", s::page()),
        ("Settings' box", s::group()),
        ("Settings' selected", s::selected()),
    ];
    for (what, g) in grounds {
        let c = contrast(hex_of(color::brand()), hex_of(g));
        assert!(c >= 4.5, "blue on the {what} is {c:.2}");
    }
    let c = contrast(hex_of(color::primary_foreground()), hex_of(color::primary()));
    assert!(c >= 4.5, "its label is {c:.2}");
    theme::set_theme(Theme::Default);
    theme::set_accent(Accent::Purple);
    theme::set_dark(was);
}

/// The sidebar's selected row in Paper has no accent in it, whichever is
/// saved; it's told from the hover and the sidebar, its text reads, and so
/// does the ring of the row that has the keys. The other themes keep
/// their tinted one.
#[test]
fn papers_selected_row_is_neutral_and_told_from_the_hover() {
    let _look = hold_look();
    let was = theme::dark();
    for dark in [false, true] {
        theme::set_dark(dark);
        for a in Accent::ALL {
            theme::set_accent(a);
            theme::set_theme(Theme::Paper);
            let side = theme::window_surface();
            let row = color::sidebar_row_selected();
            assert_eq!(row, hex(if dark { 0x3a3a3a } else { 0xd8c9b0 }), "{a:?}");
            let c = |x: gpui::Hsla, y: gpui::Hsla| contrast(hex_of(x), hex_of(y));
            let hover = side.blend(color::sidebar_hover());
            assert!(c(row, side) >= 1.25 && c(row, side) > c(hover, side), "dark={dark}: from the sidebar {:.2}", c(row, side));
            assert!(c(row, hover) >= 1.12, "dark={dark}: from the hover {:.2}", c(row, hover));
            assert!(c(color::sidebar_text_on(), row) >= 4.5, "dark={dark}: its text");
            assert!(c(color::ring(), row) >= 3., "{a:?} dark={dark}: the ring {:.2}", c(color::ring(), row));
            // The search's, on its popover, and the text on it.
            let hit = color::search_hit_selected();
            assert_eq!(hit, hex(if dark { 0x404040 } else { 0xd8c9b0 }), "{a:?}");
            assert!(c(hit, color::popover()) >= 1.25, "dark={dark}: a result from its list {:.2}", c(hit, color::popover()));
            assert!(c(color::foreground(), hit) >= 4.5, "dark={dark}: a result's text");
            for t in [Theme::Default, Theme::Studio, Theme::Ink] {
                theme::set_theme(t);
                assert_eq!(color::sidebar_row_selected(), color::sidebar_selected(), "{t:?} {a:?}");
                assert_eq!(color::search_hit_selected(), color::sidebar_selected(), "{t:?} {a:?}");
            }
        }
    }
    theme::set_theme(Theme::Default);
    theme::set_accent(Accent::Purple);
    theme::set_dark(was);
}

/// The small grey text on a selected search result reads in every look and
/// accent, and stays quieter than the text.
#[test]
fn a_selected_results_small_text_reads() {
    let _look = hold_look();
    let was = theme::dark();
    let mut low = vec![];
    for dark in [false, true] {
        theme::set_dark(dark);
        for t in [Theme::Paper, Theme::Ink, Theme::Studio, Theme::Default] {
            for a in Accent::ALL {
                theme::set_theme(t);
                theme::set_accent(a);
                let ground = hex_of(color::popover().blend(color::search_hit_selected()));
                let c = |x: gpui::Hsla| contrast(hex_of(x), ground);
                let (quiet, text) = (c(color::search_hit_quiet()), c(color::foreground()));
                if quiet < 4.5 || quiet >= text {
                    low.push(format!("{t:?} {a:?} dark={dark}: {quiet:.2}, the text {text:.2}"));
                }
            }
        }
    }
    theme::set_theme(Theme::Default);
    theme::set_accent(Accent::Purple);
    theme::set_dark(was);
    assert!(low.is_empty(), "{low:#?}");
}

/// Ink, light and dark: exactly the table's values
/// (`docs/design/colour-tokens.md`); its lines and washes are ink (black,
/// white in dark) at an opacity. The accent stays the person's own.
#[test]
fn ink_reads_its_table() {
    let _look = hold_look();
    let was = theme::dark();
    theme::set_theme(Theme::Ink);
    theme::set_accent(Accent::Blue);
    for dark in [false, true] {
        theme::set_dark(dark);
        let pick = |l: u32, d: u32| hex(if dark { d } else { l });
        let ink = |l: f32, d: f32| alpha(pick(0x000000, 0xffffff), if dark { d } else { l });
        assert_eq!(color::background(), pick(0xffffff, 0x191919), "page");
        assert_eq!(theme::window_surface(), pick(0xfafafa, 0x1f1f1f), "sidebar, opaque");
        assert_eq!(color::agent_surface(), pick(0xffffff, 0x1f1f1f), "the AI panel");
        assert_eq!(color::field(), ink(0.05, 0.05), "a wash");
        assert_eq!(color::popover(), pick(0xffffff, 0x303030));
        assert_eq!((color::foreground(), color::page_text()), (pick(0x191919, 0xefefef), pick(0x191919, 0xefefef)));
        assert_eq!(color::sidebar_text(), pick(0x515151, 0xc2c2c2));
        assert_eq!(color::muted_foreground(), pick(0x666666, 0x9c9c9c));
        assert_eq!(color::border(), ink(0.08, 0.10));
        assert_eq!(color::panel_hairline(), ink(0.08, 0.10));
        assert_eq!(color::input(), ink(0.20, 0.20));
        let hover = ink(0.05, 0.075);
        assert_eq!((color::accent(), color::accent_hover(), color::sidebar_hover()), (hover, hover, hover));
        let selected = ink(0.10, 0.15);
        assert_eq!((color::muted(), color::secondary()), (selected, selected));
        assert_eq!((color::destructive(), color::destructive_fg()), (pick(0xc83839, 0xff7a59), pick(0xffffff, 0x1a120d)));
        assert_eq!((color::hover_on_page(), color::code_fill()), (pick(0xf2f2f2, 0x2a2a2a), pick(0xf2f2f2, 0x252525)));
        assert_eq!((color::warning_foreground(), color::warning_soft()), (pick(0xa34300, 0xffd230), pick(0xfff6e3, 0x2b2519)));
        // The accent is the setting's, and tints the selected sidebar row.
        assert_eq!(color::brand(), pick(0x1f62c9, 0x84b9f3));
        near(color::sidebar_selected(), pick(0xd7e2f2, 0x35414e));
    }
    theme::set_theme(Theme::Default);
    theme::set_accent(Accent::Purple);
    theme::set_dark(was);
}

/// `a` within one step per channel of `b` (rounding in the mix).
fn near(a: gpui::Hsla, b: gpui::Hsla) {
    let (a, b) = (gpui::Rgba::from(a), gpui::Rgba::from(b));
    for (x, y) in [(a.r, b.r), (a.g, b.g), (a.b, b.b)] {
        assert!((x - y).abs() <= 1.5 / 255., "{a:?} vs {b:?}");
    }
}

/// AA for every theme with Purpleheart: text and muted on the page and
/// the sidebar, the accent as a link and under its label, the
/// destructive label, the warning on the sidebar, and the link's
/// underline at 3:1. Ink once more with Blue, the accent it's made for
/// (its underline on white is under 3:1 with Blue, as Studio's is, so
/// that row is Purpleheart's only).
#[test]
fn every_theme_with_purpleheart_passes_aa() {
    let _look = hold_look();
    let was = theme::dark();
    let rgb = |c: gpui::Hsla| {
        let c = gpui::Rgba::from(c);
        ((c.r * 255.).round() as u32) << 16 | ((c.g * 255.).round() as u32) << 8 | (c.b * 255.).round() as u32
    };
    for (t, a) in [(Theme::Paper, Accent::Purpleheart), (Theme::Studio, Accent::Purpleheart), (Theme::Ink, Accent::Purpleheart), (Theme::Ink, Accent::Blue)] {
        theme::set_theme(t);
        theme::set_accent(a);
        for dark in [false, true] {
            theme::set_dark(dark);
            let mut side = theme::window_surface();
            side.a = 1.;
            let (page, side) = (rgb(color::background()), rgb(side));
            let checks = [
                ("text", rgb(color::page_text()), page, 4.5),
                ("muted on the sidebar", rgb(color::muted_foreground()), side, 4.5),
                ("link", rgb(color::link()), page, 4.5),
                ("accent label", rgb(color::primary_foreground()), rgb(color::primary()), 4.5),
                ("destructive label", rgb(color::destructive_fg()), rgb(color::destructive()), 4.5),
                ("warning on the sidebar", rgb(color::warning_foreground()), side, 4.5),
                ("link underline", rgb(color::link_underline()), page, 3.),
            ];
            for (what, fg, bg, min) in checks {
                if what == "link underline" && a != Accent::Purpleheart {
                    continue;
                }
                let c = contrast(fg, bg);
                assert!(c >= min, "{t:?} {a:?} dark={dark}: {what} {fg:06x} on {bg:06x} is {c:.2}");
            }
        }
    }
    theme::set_theme(Theme::Default);
    theme::set_accent(Accent::Purple);
    theme::set_dark(was);
}

#[test]
fn the_themes_are_paper_studio_ink_and_classic() {
    assert_eq!(Theme::ALL, [Theme::Paper, Theme::Studio, Theme::Ink, Theme::Default]);
    assert_eq!((Theme::Ink.label(), Theme::Ink.to_meta()), ("Ink", "ink"));
    assert_eq!(Theme::from_meta(Some("ink")), Theme::Ink);
    assert_eq!(Theme::Default.label(), "Classic", "the old look, by a name that isn't the default's");
    assert_eq!(Theme::Default.to_meta(), "default", "saved choices still read the same");
    assert_eq!(Theme::from_meta(Some("paper")), Theme::Paper);
    assert_eq!(Accent::Purpleheart.colors(), (0x7a2d5c, 0xe6a3cc, 0x1a120d));
    assert_eq!(Accent::from_meta(Some("purpleheart")), Accent::Purpleheart);
    assert_eq!(Accent::ALL[0], Accent::Purpleheart, "first in the picker");
}

/// Each of the three themes from before, light and dark, with every
/// accent (not Paper in dark, which has Ink's colours): for the tests that show a token added for Ink left them as
/// they were. Holds the look and puts everything back.
fn in_each_theme_from_before(check: impl Fn(&str)) {
    let _look = hold_look();
    let was = theme::dark();
    for t in [Theme::Default, Theme::Studio, Theme::Paper] {
        for dark in [false, true] {
            if t == Theme::Paper && dark {
                continue;
            }
            for a in Accent::ALL {
                theme::set_theme(t);
                theme::set_dark(dark);
                theme::set_accent(a);
                check(&format!("{t:?} dark={dark} {a:?}"));
            }
        }
    }
    theme::set_theme(Theme::Default);
    theme::set_accent(Accent::Purple);
    theme::set_dark(was);
}

/// Light and dark with Ink on, then everything put back.
fn in_ink(check: impl Fn(bool)) {
    let _look = hold_look();
    let was = theme::dark();
    theme::set_theme(Theme::Ink);
    for dark in [false, true] {
        theme::set_dark(dark);
        check(dark);
    }
    theme::set_theme(Theme::Default);
    theme::set_accent(Accent::Purple);
    theme::set_dark(was);
}

/// B(iv): tooltips keep their colours in the themes from before; Ink's
/// are its own, and its shortcut is its label's colour at 60%.
#[test]
fn tooltips_are_as_before_and_ink_has_its_own() {
    in_each_theme_from_before(|at| {
        let pick = |l: u32, d: u32| hex(if theme::dark() { d } else { l });
        assert_eq!((color::tooltip(), color::tooltip_foreground()), (pick(0x171717, 0xe5e5e5), pick(0xfafafa, 0x171717)), "{at}");
        assert_eq!(color::tooltip_key(), color::primary_foreground().opacity(0.6), "{at}");
    });
    in_ink(|dark| {
        let pick = |l: u32, d: u32| hex(if dark { d } else { l });
        assert_eq!((color::tooltip(), color::tooltip_foreground()), (pick(0x0b0b0b, 0x303030), pick(0xffffff, 0xededed)));
        assert_eq!(color::tooltip_key(), color::tooltip_foreground().opacity(0.6));
    });
}

/// B(i-a): a filled button is the accent in the themes from before,
/// whatever the accent; Ink's is near-black (near-white in dark) with
/// every accent, and its ticks stay the accent.
#[test]
fn the_primary_button_is_the_accent_as_before_and_inks_is_near_black() {
    in_each_theme_from_before(|at| {
        assert_eq!(color::button_primary(), color::primary(), "{at}");
        assert_eq!(color::button_primary_foreground(), color::primary_foreground(), "{at}");
        assert_eq!(color::button_primary_hover(), color::primary_hover(), "{at}");
    });
    in_ink(|dark| {
        let pick = |l: u32, d: u32| hex(if dark { d } else { l });
        for a in Accent::ALL {
            theme::set_accent(a);
            assert_eq!(color::button_primary(), pick(0x191919, 0xefefef), "{a:?}");
            assert_eq!(color::button_primary_foreground(), pick(0xffffff, 0x191919), "{a:?}");
            assert_eq!(color::button_primary_hover(), pick(0x3c3c3c, 0xd7d7d7), "{a:?}");
            assert_eq!(color::primary(), color::brand(), "{a:?}: ticks");
        }
    });
}

/// B(iii): a field keeps its edge and its fill in the themes from
/// before, and a toast stands on the field colour; Ink's field is a wash
/// with a clear edge, and what floats stands on its opaque popover.
#[test]
fn fields_keep_their_edge_and_inks_are_a_wash() {
    in_each_theme_from_before(|at| {
        for edge in [color::border(), color::input()] {
            assert_eq!(color::field_edge(edge), edge, "{at}");
        }
        assert_eq!(color::toast_surface(), color::field(), "{at}");
    });
    in_ink(|dark| {
        assert_eq!(color::field_edge(color::border()).a, 0., "no edge at rest");
        assert_eq!(color::field(), alpha(hex(if dark { 0xffffff } else { 0x000000 }), 0.05));
        assert_eq!(color::toast_surface(), color::popover());
        assert_eq!(color::toast_surface().a, 1., "opaque over the note");
    });
}

/// B(ii): the title row over the note paints nothing in the themes from
/// before (the window surface shows, glass included); Ink's is the page.
#[test]
fn the_title_row_is_unpainted_as_before_and_inks_is_the_page() {
    in_each_theme_from_before(|at| assert_eq!(theme::title_surface(), None, "{at}"));
    in_ink(|_| {
        assert_eq!(theme::title_surface(), Some(color::background()));
        assert_ne!(theme::title_surface(), Some(theme::window_surface()), "the sidebar keeps the surface");
    });
}

/// B(i-b): Send and Stop are the accent in the themes from before,
/// whatever the accent; Ink's are the brand's Purpleheart with every
/// accent, Blue in dark, never the study's clay.
#[test]
fn send_and_stop_are_the_accent_as_before_and_inks_are_purpleheart_or_blue() {
    in_each_theme_from_before(|at| {
        assert_eq!(color::signature(), color::primary(), "{at}");
        assert_eq!(color::signature_foreground(), color::primary_foreground(), "{at}");
        assert_eq!(color::signature_hover(), color::primary_hover(), "{at}");
        assert_eq!((color::send(), color::send_foreground(), color::send_hover()), (color::signature(), color::signature_foreground(), color::signature_hover()), "{at}");
    });
    in_ink(|dark| {
        let pick = |l: u32, d: u32| hex(if dark { d } else { l });
        for a in Accent::ALL {
            theme::set_accent(a);
            assert_eq!(color::signature(), pick(0x7a2d5c, 0x84b9f3), "{a:?}");
            assert_eq!(color::signature_foreground(), pick(0xffffff, 0x0b1a2e), "{a:?}");
            assert_eq!(color::signature_hover(), alpha(pick(0x7a2d5c, 0x84b9f3), 0.8), "{a:?}");
            assert_ne!(color::signature(), hex(0xd97757), "{a:?}: not the clay");
            assert_eq!((color::send(), color::send_foreground(), color::send_hover()), (color::signature(), color::signature_foreground(), color::signature_hover()), "{a:?}");
        }
        assert!(contrast(if dark { 0x0b1a2e } else { 0xffffff }, if dark { 0x84b9f3 } else { 0x7a2d5c }) >= 4.5);
    });
}

/// The AI panel's composer has the same corners and focus ring in every
/// theme.
#[test]
fn the_composer_is_the_same_in_every_theme() {
    use super::{shadow, shape};
    use crate::agent_panel::composer_shadow;
    in_every_look(|t, dark, a| {
        let mut ringed = shadow::frame();
        ringed.push(shadow::ring(color::quiet_line(), 1.));
        assert_eq!(composer_shadow(true), ringed, "{t:?} dark={dark} {a:?}");
        assert_eq!(composer_shadow(false), shadow::frame(), "{t:?} dark={dark} {a:?}");
        assert_eq!(shape::composer_r(), 12.);
        assert_eq!(crate::agent_panel::swap_fade().as_millis(), 150, "Send turning into Stop");
    });
}

fn hex_of(c: gpui::Hsla) -> u32 {
    let c = gpui::Rgba::from(c);
    ((c.r * 255.).round() as u32) << 16 | ((c.g * 255.).round() as u32) << 8 | (c.b * 255.).round() as u32
}

/// Every theme, light and dark, with every accent; everything put back.
fn in_every_look(check: impl Fn(Theme, bool, Accent)) {
    let _look = hold_look();
    let was = theme::dark();
    for t in Theme::ALL {
        for dark in [false, true] {
            for a in Accent::ALL {
                theme::set_theme(t);
                theme::set_dark(dark);
                theme::set_accent(a);
                check(t, dark, a);
            }
        }
    }
    theme::set_theme(Theme::Default);
    theme::set_accent(Accent::Purple);
    theme::set_dark(was);
}

/// Settings' colours in Paper in light are the design's ("No pink",
/// 2026-12-29); in dark they're Ink's.
#[test]
fn settings_in_paper_are_the_designs() {
    use color::settings as s;
    in_every_look(|t, dark, a| {
        if t != Theme::Paper || dark {
            return;
        }
        assert_eq!(s::mark(), hex(0x2a1d14), "{a:?}");
        assert_eq!((s::on_mark(), s::knob_off()), (hex(0xffffff), hex(0xffffff)));
        assert_eq!(s::track_off(), hex(0xb9ab99));
        assert_eq!((s::side(), s::page(), s::group()), (hex(0xefe5d3), hex(0xf7f0e4), hex(0xfbf7ef)));
        assert_eq!(s::selected(), hex(0xddcfb8));
        assert_eq!((s::track(), s::segment()), (hex(0xe9e1d5), hex(0xffffff)));
    });
}

/// In every theme, light and dark, whatever the accent: Settings' marks
/// are the text's colour, its three grounds step from the side up to the
/// boxes, the hover is weaker than the selected row, the chosen segment is
/// lighter than its track, and text reads at 4.5:1.
#[test]
fn settings_grounds_and_marks_step_and_read() {
    use color::settings as s;
    in_every_look(|t, dark, a| {
        let at = format!("{t:?} dark={dark} {a:?}");
        assert_eq!(s::mark(), color::foreground(), "{at}");
        let all = [
            ("mark", s::mark()),
            ("mark hover", s::mark_hover()),
            ("on mark", s::on_mark()),
            ("track off", s::track_off()),
            ("side", s::side()),
            ("page", s::page()),
            ("group", s::group()),
            ("field", s::field()),
            ("selected", s::selected()),
            ("hover", s::hover()),
            ("group hover", s::group_hover()),
            ("track", s::track()),
            ("segment", s::segment()),
            ("quiet", s::quiet()),
        ];
        for (name, c) in all {
            assert_eq!(c.a, 1., "{at}: {name} is opaque");
        }
        // The same with another accent.
        theme::set_accent(if a == Accent::Rose { Accent::Blue } else { Accent::Rose });
        let other = [s::mark(), s::mark_hover(), s::on_mark(), s::track_off(), s::side(), s::page(), s::group(), s::field(), s::selected(), s::hover(), s::group_hover(), s::track(), s::segment(), s::quiet()];
        theme::set_accent(a);
        assert_eq!(all.map(|(_, c)| c), other, "{at}: no accent in it");

        let c = |x: gpui::Hsla, y: gpui::Hsla| contrast(hex_of(x), hex_of(y));
        assert!(s::side().l < s::page().l && s::page().l < s::group().l, "{at}: the grounds step up");
        assert!(s::segment().l > s::track().l, "{at}: the chosen segment is lighter than its track");
        let (hover, selected) = (c(s::hover(), s::side()), c(s::selected(), s::side()));
        assert!(hover > 1.03 && hover < selected - 0.03, "{at}: hover {hover:.3}, selected {selected:.3}");
        let step = c(s::mark(), s::mark_hover());
        assert!(step > 1.15, "{at}: a filled button's hover shows: {step:.3}");
        let text = color::foreground();
        let muted = color::muted_foreground();
        for (what, fg, bg, min) in [
            ("text on the side", text, s::side(), 4.5),
            ("text on the page", text, s::page(), 4.5),
            ("text on a box", text, s::group(), 4.5),
            ("text on the selected", text, s::selected(), 4.5),
            ("text on a hovered row", text, s::hover(), 4.5),
            ("text on a hovered card", text, s::group_hover(), 4.5),
            ("the chosen segment's text", text, s::segment(), 4.5),
            ("quiet on the side", s::quiet(), s::side(), 4.5),
            ("quiet on a track", s::quiet(), s::track(), 4.5),
            ("muted on the page", muted, s::page(), 4.5),
            ("muted on a box", muted, s::group(), 4.5),
            ("selected text in a field", text, super::mix(s::field(), s::mark(), s::selection().a), 4.5),
            ("text in a field", text, s::field(), 4.5),
            ("a field's placeholder", muted, s::field(), 4.5),
            ("a field's focus ring", s::mark(), s::field(), 3.),
            ("the check on its disc", s::on_mark(), s::mark(), 4.5),
            ("a mark on a box", s::mark(), s::group(), 3.),
            ("a filled button's label under the pointer", s::on_mark(), s::mark_hover(), 4.5),
            ("a filled button under the pointer on the page", s::mark_hover(), s::page(), 3.),
            ("a switch on from off", s::mark(), s::track_off(), 3.),
        ] {
            assert!(c(fg, bg) >= min, "{at}: {what} is {:.2}", c(fg, bg));
        }
    });
}

/// Floating page: the table's colours, no accent but in links, the text
/// cursor, Send and Stop, and everything reads on what it stands on.
#[test]
fn floating_page_reads_its_table_and_passes_aa() {
    let _look = hold_look();
    let was = theme::dark();
    for (dark, accent) in [(false, Accent::Purpleheart), (true, Accent::Clay)] {
        theme::set_dark(dark);
        theme::set_theme(Theme::Floating);
        theme::set_accent(accent);
        let pick = |l: u32, d: u32| hex(if dark { d } else { l });
        assert_eq!(color::background(), pick(0xffffff, 0x232427));
        assert_eq!(theme::window_surface(), pick(0xe9eaed, 0x141517));
        assert_eq!(color::agent_surface(), color::background(), "a sheet as the note's");
        assert_eq!(color::said_surface(), theme::window_surface());
        assert_eq!((color::own_message(), color::ai_box()), (pick(0xe9eaed, 0x37393f), pick(0xf3f4f6, 0x1b1c1f)));
        assert!(theme::title_surface().is_none());
        assert_eq!(color::sidebar_row_selected(), pick(0xffffff, 0x303237));
        assert_eq!(color::sidebar_selected(), pick(0xdfe1e5, 0x232427));
        assert_eq!((color::link(), color::caret()), (pick(0x1f5fc4, 0x8fb8f5), pick(0x1f5fc4, 0x8fb8f5)));
        for c in [color::primary(), color::ring(), color::button_primary(), color::signature()] {
            assert!(c.s < 0.15, "{c:?}: no accent but in links, the cursor, Send and Stop");
        }
        let (page, side, menu) = (color::background(), theme::window_surface(), color::popover());
        let over = |c: gpui::Hsla, on: gpui::Hsla| contrast(hex_of(on.blend(c)), hex_of(on));
        for on in [page, side, menu, color::field(), color::code_fill(), color::accent(), color::sidebar_hover(), color::sidebar_row_selected()] {
            for (what, c) in [("text", color::foreground()), ("muted", color::muted_foreground()), ("sidebar", color::sidebar_text())] {
                assert!(over(c, on) >= 4.5, "dark {dark}: {what} on {:06x}: {:.2}", hex_of(on), over(c, on));
            }
        }
        // On the AI's sheet: its box and the chips on it, and your message.
        for on in [color::ai_box(), color::on_ai_box(), color::hover_on_ai(), color::muted()] {
            assert!(over(color::foreground(), on) >= 4.5 && over(color::muted_foreground(), on) >= 4.5, "dark {dark}: on {:06x}", hex_of(on));
        }
        for c in [color::foreground(), color::link()] {
            assert!(over(c, color::own_message()) >= 4.5, "dark {dark}: your message");
        }
        for on in [page, side, menu] {
            for (what, c) in [("link", color::link()), ("destructive", color::destructive()), ("warning", color::warning_foreground())] {
                assert!(over(c, on) >= 4.5, "dark {dark}: {what} on {:06x}: {:.2}", hex_of(on), over(c, on));
            }
            assert!(over(color::ring(), on) >= 3., "the focus ring");
        }
        assert!(over(color::warning_foreground(), color::warning_soft()) >= 4.5);
        assert!(over(color::tick_box(), page) >= 3., "a tick box");
        assert!(over(color::button_primary_foreground(), color::button_primary()) >= 4.5);
        assert!(over(color::tooltip_foreground(), color::tooltip()) >= 4.5);
        assert!(over(color::foreground(), page.blend(color::selection())) >= 4.5, "selected text");
        assert!(over(color::search_hit_quiet(), color::search_hit_selected()) >= 4.5);
    }
    theme::set_dark(was);
    theme::set_theme(Theme::Default);
    theme::set_accent(Accent::Purple);
}
