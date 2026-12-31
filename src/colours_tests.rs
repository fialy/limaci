//! The two sets of colours (Settings, Look: Colours): Grey as it was,
//! Paper as chosen (the owner, 2026-12-30), what's saved, and that nothing but
//! colours changes between them.

// Not `gpui::test`: it shadows `#[test]`.
use crate::app::Workspace;
use crate::design::theme_tests::{contrast, hold_look};
use crate::design::{chip, color, mix};
use crate::persistence;
use crate::settings::{COLOURS_KEY, Change, Colours, Layout, THEME_KEY, colours_from_meta};
use crate::settings_overlay::{Section, SettingsHost as _, open_settings};
use crate::theme::{self, Accent, Theme};
use gpui::{Bounds, Entity, Hsla, Pixels, TestAppContext, VisualTestContext, px, size};

fn hex(c: Hsla) -> u32 {
    let c = gpui::Rgba::from(c);
    let v = |x: f32| (x * 255.).round() as u32;
    (v(c.r) << 16) | (v(c.g) << 8) | v(c.b)
}

/// Runs `check` in each set, light and dark, and puts the look back.
fn in_both(check: impl Fn(Colours, bool)) {
    let _look = hold_look();
    let was = (theme::theme(), theme::accent(), theme::dark(), theme::palette());
    theme::set_theme(Theme::Floating);
    for set in [Colours::Grey, Colours::Paper] {
        for dark in [false, true] {
            // Whichever accent is saved: it isn't read.
            theme::set_accent(if dark { Accent::Clay } else { Accent::Purpleheart });
            theme::set_palette(set);
            theme::set_dark(dark);
            check(set, dark);
        }
    }
    theme::set_theme(was.0);
    theme::set_accent(was.1);
    theme::set_dark(was.2);
    theme::set_palette(was.3);
}

type Row = (&'static str, fn() -> Hsla, (u32, u32), (u32, u32));

/// Every colour of the look: Grey's as it was before there were two
/// (804d3c12), Paper's as chosen. Each (light, dark).
const ALL: &[Row] = &[
    ("page", color::background, (0xffffff, 0x232427), (0xf7f0e4, 0x252320)),
    ("panel", color::agent_surface, (0xffffff, 0x232427), (0xf7f0e4, 0x252320)),
    ("surface", theme::window_surface, (0xe9eaed, 0x141517), (0xefe5d3, 0x171614)),
    ("beside a recording", color::said_surface, (0xe9eaed, 0x141517), (0xefe5d3, 0x171614)),
    ("field", color::field, (0xffffff, 0x232427), (0xfbf7ef, 0x252320)),
    ("popover", color::popover, (0xffffff, 0x292a2e), (0xfbf7ef, 0x2b2925)),
    ("card", color::card, (0xffffff, 0x292a2e), (0xfbf7ef, 0x2b2925)),
    ("toast", color::toast_surface, (0xffffff, 0x292a2e), (0xfbf7ef, 0x2b2925)),
    ("text", color::foreground, (0x1b1c1f, 0xececee), (0x2a1d14, 0xedeae4)),
    ("a note's text", color::page_text, (0x1b1c1f, 0xececee), (0x2a1d14, 0xedeae4)),
    ("secondary", color::sidebar_text, (0x43454b, 0xc1c3c8), (0x4a3a2e, 0xc6c1b8)),
    ("muted", color::muted_foreground, (0x585b62, 0x9a9da5), (0x685a4e, 0xa09b91)),
    ("border", color::border, (0xe3e4e8, 0x35373c), (0xded7cb, 0x383530)),
    ("input", color::input, (0xc9cbd1, 0x4a4c53), (0xcbbfad, 0x4e4a43)),
    ("hover", color::sidebar_hover, (0xdfe1e5, 0x232427), (0xe6dac6, 0x252320)),
    ("chosen in the sidebar", color::sidebar_selected, (0xdfe1e5, 0x232427), (0xe6dac6, 0x252320)),
    ("the sidebar's search", color::sidebar_search, (0xdcdee2, 0x232427), (0xe6dac6, 0x252320)),
    ("selected", color::muted, (0xeeeff2, 0x33353a), (0xefe7da, 0x36332e)),
    ("on a menu", color::accent, (0xeeeff2, 0x33353a), (0xefe7da, 0x36332e)),
    ("chosen on a menu", color::menu_selected, (0xeeeff2, 0x33353a), (0xefe7da, 0x36332e)),
    ("a chosen result", color::search_hit_selected, (0xeeeff2, 0x33353a), (0xefe7da, 0x36332e)),
    ("open", color::sidebar_row_selected, (0xffffff, 0x303237), (0xfbf7ef, 0x34312c)),
    ("link", color::link, (0x1f5fc4, 0x8fb8f5), (0x923ba0, 0xe0a98c)),
    ("caret", color::caret, (0x1f5fc4, 0x8fb8f5), (0x923ba0, 0xe0a98c)),
    ("a broken link", color::link_broken, (0x73767e, 0x8b8e96), (0x7b6b5d, 0x938e84)),
    ("tick", color::tick_box, (0x8a8d95, 0x777a82), (0x8f7d6c, 0x7f7a71)),
    ("quiet line", color::quiet_line, (0x8a8d95, 0x777a82), (0x8f7d6c, 0x7f7a71)),
    ("your message", color::own_message, (0xe9eaed, 0x37393f), (0xe9e1d5, 0x3a3732)),
    ("the AI's box", color::ai_box, (0xf3f4f6, 0x1b1c1f), (0xfbf7ef, 0x1b1a17)),
    ("its edge", color::ai_box_edge, (0xd3d5da, 0x3d3f45), (0xd3c8b8, 0x423f39)),
    ("a waiting question's", color::waiting_edge, (0xd3d5da, 0x3d3f45), (0xd3c8b8, 0x423f39)),
    ("the ask card", color::ask_card, (0xf3f4f6, 0x1b1c1f), (0xfbf7ef, 0x1b1a17)),
    ("the ask card's edge", color::ask_edge, (0xd3d5da, 0x3d3f45), (0xd3c8b8, 0x423f39)),
    ("on the AI's box", color::on_ai_box, (0xdfe1e5, 0x33353a), (0xe9e1d5, 0x36332e)),
    ("on a chip", color::on_ai_chip, (0xd3d5da, 0x232427), (0xd3c8b8, 0x252320)),
    ("hover on the AI", color::hover_on_ai, (0xdfe1e5, 0x303237), (0xe9e1d5, 0x34312c)),
    ("hover on the page", color::hover_on_page, (0xeeeff2, 0x303237), (0xebe3d5, 0x34312c)),
    ("code", color::code_fill, (0xf3f4f6, 0x1b1c1f), (0xede4d4, 0x1b1a17)),
    ("code's words are read on", color::code_words_on, (0xeeeff2, 0x33353a), (0xede4d4, 0x1b1a17)),
    ("a mark that's on", || color::mark_on().0, (0xd3d5da, 0x505259), (0xd9cdba, 0x57534b)),
    ("its icon", || color::mark_on().1, (0x1b1c1f, 0xffffff), (0x2a1d14, 0xffffff)),
    ("button", color::button_primary, (0x1b1c1f, 0xececee), (0x2a1d14, 0xedeae4)),
    ("button's label", color::button_primary_foreground, (0xffffff, 0x141517), (0xf7f0e4, 0x252320)),
    ("button's hover", color::button_primary_hover, (0x3a3c42, 0xd4d5d9), (0x46382d, 0xd4d0c8)),
    ("a Send that can't be pressed", color::signature, (0x1b1c1f, 0xececee), (0x2a1d14, 0xedeae4)),
    ("that one's arrow", color::signature_foreground, (0xffffff, 0x141517), (0xf7f0e4, 0x252320)),
    ("Send and Stop", color::send, (0x953ea3, 0xe19feb), (0x953ea3, 0xe19feb)),
    ("their arrow and square", color::send_foreground, (0xffffff, 0x1a120d), (0xffffff, 0x1a120d)),
    ("their hover", color::send_hover, (0xa248b1, 0xebb8f3), (0xa248b1, 0xebb8f3)),
    ("primary", color::primary, (0x444a52, 0xc2c6cc), (0x4f4238, 0xc9c4ba)),
    ("ring", color::ring, (0x444a52, 0xc2c6cc), (0x4f4238, 0xc9c4ba)),
    ("brand", color::brand, (0x444a52, 0xc2c6cc), (0x4f4238, 0xc9c4ba)),
    ("on the accent", color::primary_foreground, (0xffffff, 0x15171a), (0xfbf7ef, 0x1b1a17)),
    ("tooltip", color::tooltip, (0x1b1c1f, 0x3b3d43), (0x2a1d14, 0x3e3b35)),
    ("tooltip's text", color::tooltip_foreground, (0xffffff, 0xececee), (0xfbf7ef, 0xedeae4)),
    ("destructive", color::destructive, (0xb8202f, 0xff8a75), (0xb8202f, 0xff8a75)),
    ("on destructive", color::destructive_fg, (0xffffff, 0x1a120d), (0xfbf7ef, 0x1b1a17)),
    ("warning", color::warning_soft, (0xfff3dc, 0x33291a), (0xf6e5cc, 0x332a1b)),
    ("flat line", color::flat_line, (0xd5d7dc, 0x3a3c42), (0xd8cebd, 0x3d3a34)),
    ("divider pointed at", color::divider_pointed, (0xc3c5cb, 0x42454b), (0xc9bca8, 0x46423b)),
    ("divider dragged", color::divider_dragged, (0x8f929a, 0x73767e), (0x8e7f6d, 0x79746a)),
    ("on secondary", color::secondary_foreground, (0x171717, 0xfafafa), (0x2a1d14, 0xedeae4)),
    ("on a lit row", color::accent_foreground, (0x171717, 0xfafafa), (0x2a1d14, 0xedeae4)),
    ("a plain chip", || chip::neutral().0, (0xeeeff2, 0x33353a), (0xefe7da, 0x36332e)),
    ("a plain chip's words", || chip::neutral().1, (0x6b6b6b, 0x9a9da5), (0x685a4e, 0xa09b91)),
    ("Settings' page", color::settings::page, (0xffffff, 0x232427), (0xf7f0e4, 0x252320)),
    ("Settings' side", color::settings::side, (0xe9eaed, 0x141517), (0xefe5d3, 0x171614)),
    ("Settings' boxes", color::settings::group, (0xffffff, 0x232427), (0xf7f0e4, 0x252320)),
    ("Settings' selected", color::settings::selected, (0xffffff, 0x303237), (0xfbf7ef, 0x34312c)),
    ("Settings' hover in a box", color::settings::group_hover, (0xeeeff2, 0x33353a), (0xefe7da, 0x36332e)),
    ("Settings' on a mark", color::settings::on_mark, (0xffffff, 0x232427), (0xf7f0e4, 0x252320)),
    ("a switch's knob, off", color::settings::knob_off, (0xffffff, 0xffffff), (0xfbf7ef, 0xedeae4)),
];

#[test]
fn grey_is_as_it_was_and_paper_is_as_chosen() {
    in_both(|set, dark| {
        for (what, colour, grey, paper) in ALL {
            let want = if set == Colours::Paper { paper } else { grey };
            let want = if dark { want.1 } else { want.0 };
            let c = colour();
            assert_eq!((hex(c), c.a), (want, 1.), "{set:?} dark={dark}: {what} is #{:06x}, not #{want:06x}", hex(c));
        }
        let segment = if dark { mix(color::settings::group(), color::foreground(), 0.16) } else { color::popover() };
        assert_eq!(color::settings::segment(), segment);
        assert!(theme::title_surface().is_none());
        // Delete's own red, with white: the same in both.
        assert_eq!(hex(color::delete_fill_foreground()), 0xffffff);
    });
}

/// Nothing in Paper is a cool grey or pure white: red is never under blue.
/// (But a chosen mark's white icon in dark, Send's white arrow and Stop's square
/// in light, and
/// a delete's white label.)
#[test]
fn paper_is_warm_all_through() {
    in_both(|set, dark| {
        if set != Colours::Paper {
            return;
        }
        use color::settings as s;
        let more: [(&str, Hsla); 9] = [
            ("track", s::track()),
            ("track off", s::track_off()),
            ("segment", s::segment()),
            ("quiet", s::quiet()),
            ("hover", s::hover()),
            ("mark hover", s::mark_hover()),
            ("hint", color::hint()),
            ("quote's rule", color::quote_rule()),
            ("a found line", color::search_hit_quiet()),
        ];
        for (what, c) in ALL.iter().map(|(n, f, ..)| (*n, f())).chain(more) {
            if (what, dark) == ("its icon", true) || (what, dark) == ("their arrow and square", false) {
                continue;
            }
            let v = hex(c);
            // The brand's plum and what's made of it: violet, and no grey.
            if [color::PLUM.0, color::PLUM.1, hex(color::send_hover()), 0x923ba0].contains(&v) {
                continue;
            }
            assert!(v >> 16 > v & 0xff, "dark={dark}: {what} is #{v:06x}");
        }
    });
}

#[test]
fn everything_reads_on_what_it_stands_on() {
    in_both(|set, dark| {
        let at = format!("{set:?} dark={dark}");
        let on = |ground: Hsla, c: Hsla| contrast(hex(ground.blend(c)), hex(ground));
        let page = color::background();
        let side = theme::window_surface();
        let menu = color::popover();
        let grounds = [
            ("page", page),
            ("side", side),
            ("menu", menu),
            ("field", color::field()),
            ("code", color::code_fill()),
            ("lit row", color::accent()),
            ("sidebar's hover", color::sidebar_hover()),
            ("open row", color::sidebar_row_selected()),
            ("sidebar's search", color::sidebar_search()),
            ("the AI's box", color::ai_box()),
            ("on the AI's box", color::on_ai_box()),
            ("hover on the AI", color::hover_on_ai()),
            ("hover on the page", color::hover_on_page()),
            ("warning", color::warning_soft()),
        ];
        for (ground, g) in grounds {
            for (what, c) in [("text", color::foreground()), ("secondary", color::sidebar_text()), ("muted", color::muted_foreground()), ("link", color::link())] {
                // No link stands in the search field.
                if (ground, what) == ("sidebar's search", "link") {
                    continue;
                }
                assert!(on(g, c) >= 4.5, "{at}: {what} on {ground} is {:.2}", on(g, c));
            }
        }
        for (what, c, ground, min) in [
            ("a link in your message", color::link(), color::own_message(), 4.5),
            ("your message", color::foreground(), color::own_message(), 4.5),
            ("a broken link", color::link_broken(), page, 4.5),
            ("tick", color::tick_box(), page, 3.),
            ("the quiet line", color::quiet_line(), color::ai_box(), 3.),
            ("focus on the page", color::ring(), page, 3.),
            ("focus on the side", color::ring(), side, 3.),
            ("focus on a menu", color::ring(), menu, 3.),
            ("focus on the AI's box", color::ring(), color::ai_box(), 3.),
            ("Settings' focus", color::settings::mark(), color::settings::page(), 3.),
            ("a button", color::button_primary_foreground(), color::button_primary(), 4.5),
            ("a button, pointed at", color::button_primary_foreground(), color::button_primary_hover(), 4.5),
            ("on the accent", color::primary_foreground(), color::primary(), 4.5),
            ("tooltip", color::tooltip_foreground(), color::tooltip(), 4.5),
            ("on red", color::destructive_fg(), color::destructive(), 4.5),
            ("red on the page", color::destructive(), page, 4.5),
            ("red on a menu", color::destructive(), menu, 4.5),
            ("a warning's words", color::warning_foreground(), color::warning_soft(), 4.5),
            ("a warning on the page", color::warning_foreground(), page, 4.5),
            ("a chosen mark", color::mark_on().1, color::mark_on().0, 4.5),
            ("a plain chip", chip::neutral().1, chip::neutral().0, 4.5),
            ("a found line", color::search_hit_quiet(), color::search_hit_selected(), 4.5),
            ("selected text", color::foreground(), page.blend(color::selection()), 4.5),
            ("quiet on a track", color::settings::quiet(), color::settings::track(), 4.5),
            ("quiet on Settings' side", color::settings::quiet(), color::settings::side(), 4.5),
            ("the chosen segment", color::foreground(), color::settings::segment(), 4.5),
            ("a switch on from off", color::settings::mark(), color::settings::track_off(), 3.),
        ] {
            assert!(on(ground, c) >= min, "{at}: {what} is {:.2}", on(ground, c));
        }
        assert!(color::settings::segment().l > color::settings::track().l, "{at}: the chosen segment is lighter");
    });
}

/// Only a Send that can be pressed, and the Stop it turns into, have the
/// icon's colour, the same in both layouts and with every saved accent; the
/// main buttons don't. (What Stop is painted in: `look_pixels_tests`.)
#[test]
fn only_send_and_stop_have_the_icons_colour() {
    use crate::agent_panel::send_colours;
    use crate::design::button::{Kind, colors};
    in_both(|set, dark| {
        let was = theme::layout();
        let pair = if dark { (0xe19feb, 0x1a120d) } else { (0x953ea3, 0xffffff) };
        for layout in [Layout::Floating, Layout::Flat] {
            theme::set_layout(layout);
            for accent in Accent::ALL {
                theme::set_accent(accent);
                let at = format!("{set:?} dark={dark} {layout:?} {accent:?}");
                let (ground, arrow) = send_colours(true);
                assert_eq!((hex(ground), hex(arrow)), pair, "{at}");
                let plain = (color::button_primary(), color::button_primary_foreground());
                assert_eq!(send_colours(false), plain, "{at}: one that can't be pressed");
                for other in [plain.0, colors(Kind::Primary).0.unwrap(), colors(Kind::Settings).0.unwrap(), color::primary(), color::ring()] {
                    assert_ne!(hex(other), pair.0, "{at}");
                }
            }
        }
        theme::set_layout(was);
        let on = |a: Hsla, b: Hsla| contrast(hex(a), hex(b));
        for ground in [color::send(), color::send_hover()] {
            assert!(on(color::send_foreground(), ground) >= 4.5, "{set:?} dark={dark}: the arrow");
            assert!(on(ground, color::ai_box()) >= 3., "{set:?} dark={dark}: on the message box");
        }
    });
}

/// The message box with the keys: one line in its own colour, no ring;
/// without them the resting edge; something held over it still 2pt.
#[test]
fn the_message_box_has_one_thin_line() {
    use crate::agent_panel::composer_edge;
    in_both(|set, dark| {
        let at = format!("{set:?} dark={dark}");
        let want = match (set, dark) {
            (Colours::Grey, false) => 0xa9acb3,
            (Colours::Grey, true) => 0x5d6068,
            (Colours::Paper, false) => 0xb3a390,
            (Colours::Paper, true) => 0x635e55,
        };
        let (edge, around) = composer_edge(false, true);
        assert_eq!((hex(edge), around.len()), (want, 0), "{at}: with the keys");
        assert_eq!(composer_edge(false, false), (color::ai_box_edge(), vec![]), "{at}: at rest");
        for keys in [false, true] {
            assert_eq!(composer_edge(true, keys), (color::ring(), vec![crate::design::shadow::ring(color::ring(), 1.)]), "{at}: held over it");
        }
    });
}

/// Code's words read on code's own ground, whatever the language.
#[test]
fn papers_code_reads_on_its_ground() {
    in_both(|set, dark| {
        if set != Colours::Paper {
            return;
        }
        for (lang, text) in [
            ("rust", "// a comment\n#[test]\nfn main() {\n    let x: u32 = 1 + 2;\n    println!(\"{x}\");\n}"),
            ("python", "# a comment\nclass A(B):\n    def f(self, x=None):\n        return \"words\" + str(1.5)"),
            ("html", "<!-- a comment --><a href=\"x\">words</a>"),
            ("sh", "# a comment\nfor f in *.txt; do echo \"$f\" | wc -l; done"),
            ("json", "{\"a\": [1, true, null, \"b\"]}"),
        ] {
            let words = crate::highlight::highlight(text, Some(lang), dark, color::code_words_on()).expect("coloured");
            assert!(words.len() > 2, "{lang}");
            for (r, c) in words {
                let n = crate::highlight::contrast(c, color::code_fill());
                assert!(n >= 4.49, "dark={dark} {lang} {:?}: {n:.2}", &text[r]);
            }
        }
    });
}

#[test]
fn only_the_word_paper_is_paper() {
    assert_eq!([None, Some(""), Some("grey"), Some("Paper"), Some("later")].map(colours_from_meta), [Colours::Grey; 5]);
    assert_eq!(colours_from_meta(Some("paper")), Colours::Paper);
}

fn init(cx: &mut TestAppContext) {
    persistence::write_meta(crate::update_check::CHECKED_KEY, &persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
}

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.simulate_resize(size(px(1400.), px(860.)));
    cx.run_until_parked();
    (ws, cx)
}

fn change(ws: &Entity<Workspace>, c: Change, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| {
        ws.write_setting(&c).unwrap();
        ws.apply_setting(&c, window, cx);
    });
    cx.run_until_parked();
}

/// A library with the old theme "paper" saved (every new one has it) opens
/// in Grey, and the old keys stay as they were; only the new key counts.
#[gpui::test]
fn an_old_saved_paper_opens_in_grey(cx: &mut TestAppContext) {
    let _look = hold_look();
    let _dir = persistence::TestDir::new("colours-old");
    init(cx);
    for (saved, want) in [(None, Colours::Grey), (Some("paper"), Colours::Paper), (Some("later"), Colours::Grey), (Some("grey"), Colours::Grey)] {
        persistence::write_meta(THEME_KEY, "paper");
        persistence::write_meta(crate::settings::ACCENT_KEY, "purpleheart");
        if let Some(v) = saved {
            persistence::write_meta(COLOURS_KEY, v);
        }
        theme::set_palette(if want == Colours::Grey { Colours::Paper } else { Colours::Grey });
        let mut own = cx.clone();
        let _app = open(&mut own);
        assert_eq!((theme::theme(), theme::palette()), (Theme::Floating, want), "{saved:?}");
        let read = |k| persistence::read_meta(k);
        assert_eq!((read(THEME_KEY).as_deref(), read(crate::settings::ACCENT_KEY).as_deref()), (Some("paper"), Some("purpleheart")));
        assert_eq!(read(COLOURS_KEY).as_deref(), saved, "opening writes nothing");
    }
    theme::set_palette(Colours::Grey);
    theme::set_theme(Theme::Default);
}

/// Chosen in one window: saved, drawn there and in the other at once, and
/// the next window opens in it.
#[gpui::test]
fn paper_is_saved_and_shows_in_every_window(cx: &mut TestAppContext) {
    let _look = hold_look();
    let _dir = persistence::TestDir::new("colours-windows");
    init(cx);
    let mut second = cx.clone();
    let (a, acx) = open(cx);
    let (b, bcx) = second.add_window_view(|window, cx| Workspace::new_window_in(None, window, cx));
    bcx.run_until_parked();
    let drawn = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = drawn.clone();
    let _seen = bcx.update(|_, cx| cx.observe(&b.read(cx).editor.clone(), move |_, _| count.set(count.get() + 1)));
    change(&a, Change::Colours(Colours::Paper), acx);
    assert_eq!(persistence::read_meta(COLOURS_KEY).as_deref(), Some("paper"));
    assert_eq!(hex(color::link()), if theme::dark() { 0xe0a98c } else { 0x923ba0 });
    assert!(drawn.get() > 0, "the other window draws again");
    assert_eq!(a.read_with(acx, |ws, cx| ws.load_settings(cx).colours), Colours::Paper);
    theme::set_palette(Colours::Grey);
    let mut third = second.clone();
    let _c = open(&mut third);
    assert_eq!(theme::palette(), Colours::Paper, "read back");
    change(&a, Change::Colours(Colours::Grey), acx);
    assert_eq!((persistence::read_meta(COLOURS_KEY).as_deref(), theme::palette()), (Some("grey"), Colours::Grey));
    theme::set_theme(Theme::Default);
}

/// A window that isn't a note's (a saved page, a video) is drawn again too.
#[gpui::test]
fn other_kinds_of_windows_change_at_once(cx: &mut TestAppContext) {
    struct Other(std::rc::Rc<std::cell::Cell<Colours>>);
    impl gpui::Render for Other {
        fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            self.0.set(theme::palette());
            gpui::div()
        }
    }
    let _look = hold_look();
    let _dir = persistence::TestDir::new("colours-others");
    init(cx);
    let mut second = cx.clone();
    let (ws, cx) = open(cx);
    let drawn = std::rc::Rc::new(std::cell::Cell::new(Colours::Grey));
    let seen = drawn.clone();
    let (_other, ocx) = second.add_window_view(move |_, _| Other(seen));
    ocx.run_until_parked();
    assert_eq!(drawn.get(), Colours::Grey);
    change(&ws, Change::Colours(Colours::Paper), cx);
    assert_eq!(drawn.get(), Colours::Paper);
    theme::set_palette(Colours::Grey);
    theme::set_theme(Theme::Default);
}

/// Everything is as big and in the same place in both sets, in both
/// layouts; Settings too.
#[gpui::test]
fn only_the_colours_change(cx: &mut TestAppContext) {
    let _look = hold_look();
    let _dir = persistence::TestDir::new("colours-sizes");
    init(cx);
    let (ws, cx) = open(cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.agent_open = true;
        ws.subtree_open = true;
        ws.set_agent_text("A question", cx);
        ws.chat.update(cx, |c, _| c.agent_log = vec![crate::agent_panel::Line::User("SYNC TEST".into()), crate::agent_panel::Line::Assistant("An answer.".into())]);
        window.refresh();
    });
    const PARTS: [&str; 9] = ["note-sheet", "agent-panel", "right-column", "tab-open", "ai-header", "agent-mic", "agent-send", "toggle-subtree", "toggle-phone"];
    // (Not "menu-colours": it's as wide as its word.)
    const CARD: [&str; 4] = ["settings-card", "settings-sheet", "settings-group-0", "menu-layout"];
    let places = |parts: &[&'static str], cx: &mut VisualTestContext| -> Vec<Bounds<Pixels>> {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        parts.iter().map(|p| cx.debug_bounds(p).unwrap_or_else(|| panic!("{p} isn't drawn"))).collect()
    };
    let shadows = || {
        use crate::design::shadow as s;
        [s::page(), s::open(), s::popover(), s::dialog(), s::sm(), s::xs()].map(|v| format!("{v:?}"))
    };
    for layout in [Layout::Floating, Layout::Flat] {
        change(&ws, Change::Layout(layout), cx);
        let mut seen = Vec::new();
        for set in [Colours::Grey, Colours::Paper] {
            change(&ws, Change::Colours(set), cx);
            let mut all = places(&PARTS, cx);
            ws.update_in(cx, |ws, window, cx| open_settings(ws, Some(Section::Appearance), window, cx));
            cx.run_until_parked();
            all.extend(places(&CARD, cx));
            ws.update_in(cx, crate::settings_overlay::close_settings);
            cx.run_until_parked();
            seen.push((all, shadows()));
        }
        assert_eq!(seen[0], seen[1], "{layout:?}");
    }
    theme::set_palette(Colours::Grey);
    theme::set_layout(Layout::Floating);
    theme::set_theme(Theme::Default);
}
