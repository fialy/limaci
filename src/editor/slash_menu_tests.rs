//! The "/" menu floats over the note (desktop-polish-1.md #0).

use crate::editor::{Editor, SlashState};
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::{Block, BlockId, BlockKind, Document, RichText};

fn note() -> Document {
    let mut a = Block::new(BlockId(1), BlockKind::Text);
    a.text = RichText::plain("/");
    let mut b = Block::new(BlockId(2), BlockKind::Text);
    b.text = RichText::plain("The block after.");
    Document { blocks: vec![a, b], ..Document::default() }
}

fn open(cx: &mut TestAppContext, h: f32) -> (Entity<Editor>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::editor::init(cx);
        crate::design::text_field::init(cx);
    });
    let (ed, cx) = cx.add_window_view(|_, cx| Editor::with_doc(cx, note()));
    cx.simulate_resize(gpui::size(gpui::px(700.), gpui::px(h)));
    cx.run_until_parked();
    (ed, cx)
}

fn show_menu(ed: &Entity<Editor>, cx: &mut VisualTestContext) {
    ed.update(cx, |ed, cx| {
        ed.slash = Some(SlashState { block_id: BlockId(1), query: String::new(), cursor: 0, max_h: crate::editor::slash::MAX_H, at: None, scroll: Default::default(), followed: Default::default() });
        cx.notify();
    });
    cx.run_until_parked();
}

fn bounds(cx: &mut VisualTestContext, s: &'static str) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} is drawn"))
}

/// Opening the menu moves nothing: the next block stays where it was.
#[gpui::test]
fn the_menu_doesnt_push_the_note_down(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = open(cx, 700.);
    let before = bounds(cx, "editor-row-2").top();
    show_menu(&ed, cx);
    let menu = bounds(cx, "slash-menu");
    assert_eq!(bounds(cx, "editor-row-2").top(), before, "the block after stays put");
    assert!(menu.bottom() > bounds(cx, "editor-row-1").bottom(), "the menu is below the line, over the note");
}

/// In a short window the menu stays inside it, and scrolls.
#[gpui::test]
fn the_menu_stays_in_a_short_window(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = open(cx, 260.);
    show_menu(&ed, cx);
    let menu = bounds(cx, "slash-menu");
    let window = cx.update(|window, _| window.viewport_size());
    assert!(menu.top() >= gpui::px(0.) && menu.bottom() <= window.height, "inside the window: {menu:?} in {window:?}");
}

/// Near the window's bottom the menu opens above the line, not over it.
#[gpui::test]
fn near_the_bottom_the_menu_opens_above(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let mut doc = note();
    // Lines before it, so the "/" block sits low in a 500pt window.
    let fill: Vec<Block> = (10..22)
        .map(|i| {
            let mut b = Block::new(BlockId(i), BlockKind::Text);
            b.text = RichText::plain("A line before.");
            b
        })
        .collect();
    doc.blocks.splice(0..0, fill);
    cx.update(|cx| {
        crate::editor::init(cx);
        crate::design::text_field::init(cx);
    });
    let (ed, cx) = cx.add_window_view(|_, cx| Editor::with_doc(cx, doc));
    cx.simulate_resize(gpui::size(gpui::px(700.), gpui::px(500.)));
    cx.run_until_parked();
    let line = bounds(cx, "editor-row-13");
    assert!(line.bottom() > gpui::px(330.), "the \"/\" line is low: {line:?}");
    show_menu(&ed, cx);
    let menu = bounds(cx, "slash-menu");
    let window = cx.update(|window, _| window.viewport_size());
    // Above the text (the row's bounds start at the block's top margin).
    let text_top = ed.read_with(cx, |ed, _| ed.text_cache.borrow().get(&BlockId(1)).expect("the line is laid out").bounds.top());
    assert!(menu.bottom() <= text_top, "above the line: menu {menu:?}, text from {text_top:?}");
    assert!(menu.top() >= gpui::px(0.) && menu.bottom() <= window.height, "inside the window: {menu:?}");
}

/// Moving down a menu that scrolls keeps the lit row in view.
#[gpui::test]
fn the_lit_row_stays_in_view(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = open(cx, 180.);
    show_menu(&ed, cx);
    let last = crate::editor::slash::filter("").len() - 1;
    ed.update(cx, |ed, cx| {
        ed.slash.as_mut().unwrap().cursor = last;
        cx.notify();
    });
    cx.run_until_parked();
    let menu = bounds(cx, "slash-menu");
    let row = cx.debug_bounds(Box::leak(format!("slash-item-{last}").into_boxed_str())).expect("the lit row is drawn");
    assert!(row.top() >= menu.top() && row.bottom() <= menu.bottom(), "the lit row {row:?} is inside the menu {menu:?}");
}

/// A click on a row picks it, as Return does: the block becomes a quote
/// and the menu closes. The pointer over a row lights it.
#[gpui::test]
fn clicking_a_row_picks_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = open(cx, 700.);
    show_menu(&ed, cx);
    let quote = crate::editor::slash::filter("").iter().position(|i| i.label == "Quote").unwrap();
    let at = cx.debug_bounds(Box::leak(format!("slash-item-{quote}").into_boxed_str())).expect("the row is drawn").center();
    cx.simulate_mouse_move(at, None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(ed.read_with(cx, |ed, _| ed.slash.as_ref().map(|s| s.cursor)), Some(quote), "the pointer lights the row");
    cx.simulate_click(at, gpui::Modifiers::none());
    cx.run_until_parked();
    ed.read_with(cx, |ed, _| {
        assert!(ed.slash.is_none(), "the menu closes");
        assert_eq!(ed.core.doc.blocks[0].kind, BlockKind::Quote, "the block is a quote");
    });
}

/// The thumb of the menu's scroll bar, as last drawn (none: no bar).
fn bar() -> Option<gpui::Bounds<gpui::Pixels>> {
    crate::design::scroll::painted_thumb("slash-bar")
}

/// The wheel over `at`, down the list by `y` points.
fn wheel(cx: &mut VisualTestContext, at: gpui::Point<gpui::Pixels>, y: f32) {
    cx.simulate_event(gpui::ScrollEvent { position: at, delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-y))), ..Default::default() });
    cx.run_until_parked();
}

/// More tools than fit: the bar shows as the menu opens, before any
/// scrolling, inside the menu.
#[gpui::test]
fn the_scroll_bar_shows_as_the_menu_opens(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = open(cx, 700.);
    show_menu(&ed, cx);
    let (menu, thumb) = (bounds(cx, "slash-menu"), bar().expect("shown without scrolling"));
    assert!(menu.contains(&thumb.origin) && menu.contains(&thumb.bottom_right()), "in the menu: {thumb:?} {menu:?}");
}

/// Everything fits: no bar.
#[gpui::test]
fn a_menu_that_fits_has_no_scroll_bar(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = open(cx, 700.);
    show_menu(&ed, cx);
    ed.update(cx, |ed, cx| {
        ed.slash.as_mut().unwrap().query = "head".into();
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("slash-menu").is_some(), "still open, on the headings");
    assert_eq!(bar(), None);
}

/// The wheel over the menu goes to its last tool; the note under it
/// doesn't move, also with the note's own wheel pacing on.
#[gpui::test]
fn the_wheel_scrolls_the_menu_not_the_note(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let mut doc = note();
    doc.blocks.extend((10..60).map(|i| {
        let mut b = Block::new(BlockId(i), BlockKind::Text);
        b.text = RichText::plain("A line after.");
        b
    }));
    cx.update(|cx| {
        crate::editor::init(cx);
        crate::design::text_field::init(cx);
    });
    let (ed, cx) = cx.add_window_view(|_, cx| Editor::with_doc(cx, doc));
    cx.simulate_resize(gpui::size(gpui::px(700.), gpui::px(700.)));
    cx.run_until_parked();
    show_menu(&ed, cx);
    let (menu, first) = (bounds(cx, "slash-menu"), bar().expect("a bar"));
    let last: &'static str = Box::leak(format!("slash-item-{}", crate::editor::slash::filter("").len() - 1).into_boxed_str());
    assert!(bounds(cx, last).bottom() > menu.bottom(), "the last tool is out of view");
    let note_top = |cx: &mut VisualTestContext| ed.read_with(cx, |ed, _| ed.list.scroll_px_offset_for_scrollbar().y);
    let before = note_top(cx);
    // Two fingers on the trackpad, which the note's pacing takes.
    crate::design::pace::set_on(true);
    crate::design::pace::TEST_PHASES.set(Some((4, 0)));
    for _ in 0..3 {
        wheel(cx, menu.center(), 100.);
    }
    crate::design::pace::TEST_PHASES.set(None);
    crate::design::pace::set_on(false);
    // Another frame, as the caret's blink draws one.
    ed.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(note_top(cx), before, "the note stays");
    assert_eq!(bounds(cx, "slash-menu"), menu, "so does the menu");
    let row = bounds(cx, last);
    assert!(row.top() >= menu.top() && row.bottom() <= menu.bottom(), "the last tool is in view: {row:?} {menu:?}");
    assert!(bar().expect("a bar").top() > first.top(), "the thumb follows");
}

/// Dragging the thumb scrolls the menu: nothing is picked, and the menu
/// stays open.
#[gpui::test]
fn dragging_the_thumb_scrolls_the_menu(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = open(cx, 700.);
    show_menu(&ed, cx);
    let thumb = bar().expect("a bar");
    let to = thumb.center() + gpui::point(gpui::px(0.), gpui::px(200.));
    cx.simulate_mouse_move(thumb.center(), None, gpui::Modifiers::none());
    cx.simulate_mouse_down(thumb.center(), gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_move(to, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, gpui::Modifiers::none());
    cx.run_until_parked();
    ed.read_with(cx, |ed, _| {
        assert!(ed.slash.is_some(), "still open");
        assert_eq!(ed.core.doc.blocks[0].kind, BlockKind::Text, "nothing picked");
    });
    assert!(bar().expect("a bar").top() > thumb.top(), "the list scrolled");
}

/// Small steps of the wheel with the pointer on the menu's bottom row:
/// the list leaves its end, not pulled back to the lit row it half hides.
/// A key then brings the lit row back whole.
#[gpui::test]
fn slow_scrolling_isnt_pulled_back_to_the_lit_row(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = open(cx, 700.);
    ed.update_in(cx, |ed, window, cx| window.focus(&ed.focus, cx));
    show_menu(&ed, cx);
    let menu = bounds(cx, "slash-menu");
    let at = gpui::point(menu.center().x, menu.bottom() - gpui::px(8.));
    cx.simulate_mouse_move(at, None, gpui::Modifiers::none());
    wheel(cx, at, 1000.);
    let end = bar().expect("a bar").top();
    for _ in 0..3 {
        wheel(cx, at, -5.);
    }
    assert!(bar().expect("a bar").top() < end - gpui::px(5.), "it scrolls back up");
    cx.simulate_keystrokes("down");
    cx.run_until_parked();
    let lit = ed.read_with(cx, |ed, _| ed.slash.as_ref().expect("open").cursor);
    let row = bounds(cx, Box::leak(format!("slash-item-{lit}").into_boxed_str()));
    assert!(row.top() >= menu.top() && row.bottom() <= menu.bottom(), "the lit row is whole again: {row:?} {menu:?}");
}
