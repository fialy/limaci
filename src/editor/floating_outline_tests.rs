//! The floating outline: its headings are the right panel's, the bright
//! line follows the scroll to the note's very end, and the pointer on it
//! opens the card without taking anything from the note's text.

use super::*;
use crate::editor::wikilink::Outline;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext, size};
use learning_skills_core::{Document, Pos, RichText, Sel};
// `super::*` brings GPUI's own `test` with it.
use core::prelude::v1::test;

fn block(id: u64, kind: BlockKind, text: &str) -> Block {
    let mut b = Block::new(BlockId(id), kind);
    b.text = RichText::plain(text);
    b
}

fn h(id: u64, level: u8, text: &str) -> Block {
    block(id, BlockKind::Heading { level }, text)
}

fn lines(from: u64, n: u64) -> Vec<Block> {
    (from..from + n).map(|i| block(i, BlockKind::Text, &format!("Made-up line {i}."))).collect()
}

/// Four headings far apart, then two right at the end: 1, 101, 201, 301,
/// 401, 402 (the block ids).
fn long() -> Vec<Block> {
    let mut all = Vec::new();
    for (i, level) in [2, 3, 2, 4].into_iter().enumerate() {
        let id = i as u64 * 100 + 1;
        all.push(h(id, level, &format!("Made-up heading {id}")));
        all.extend(lines(id + 1, 40));
    }
    all.push(h(401, 2, "Near the end"));
    all.push(h(402, 3, "The end"));
    all.push(block(403, BlockKind::Text, "The last line."));
    all
}

fn open(blocks: Vec<Block>, cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::editor::init(cx);
        crate::editor::vim::init(cx);
    });
    let (ed, cx) = cx.add_window_view(|_, cx| {
        let mut ed = Editor::with_doc(cx, Document { blocks, ..Document::default() });
        ed.note_view = true;
        ed
    });
    cx.simulate_resize(size(px(1000.), px(600.)));
    frame(cx);
    (ed, cx)
}

fn frame(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

fn now(ed: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
    ed.read_with(cx, |ed, _| ed.floating_shown().unwrap().1)
}

fn scroll_to(ed: &Entity<Editor>, row: usize, cx: &mut VisualTestContext) {
    ed.update(cx, |ed, cx| {
        ed.list.scroll_to(ListOffset { item_ix: row, offset_in_item: px(0.) });
        cx.notify();
    });
    frame(cx);
}

fn move_to(at: Point<Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.run_until_parked();
}

fn rest(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(SUBMENU_DELAY + std::time::Duration::from_millis(10));
    frame(cx);
}

fn card(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("floating-outline-card").is_some()
}

#[test]
fn the_headings_are_the_other_outlines_and_levels_count_from_the_biggest() {
    let mut blocks = long();
    blocks.push(h(500, 3, ""));
    let all = headings(&blocks);
    let ids: Vec<BlockId> = all.iter().map(|h| h.id).collect();
    assert_eq!(ids, Outline::of(&blocks).headings.into_iter().map(|h| h.0).collect::<Vec<_>>(), "an empty one too");
    assert_eq!(all.iter().map(|h| h.depth).collect::<Vec<_>>(), [0, 1, 0, 2, 0, 1, 1], "no heading 1: a heading 2 is the biggest");
    assert!(all.iter().all(|h| blocks[h.at].id == h.id));
    assert!(headings(&lines(1, 3)).is_empty());
}

#[test]
fn the_reading_line_moves_down_only_over_the_last_screen() {
    assert_eq!(read_line(600., 0., 0.), None, "nothing to scroll");
    assert_eq!(read_line(600., 0., 5000.), Some(READ_AT));
    assert_eq!(read_line(600., 4400., 5000.), Some(READ_AT), "a screen before the end");
    assert_eq!(read_line(600., 5000., 5000.), Some(600.), "at the end: the view's foot");
    assert_eq!(read_line(600., 0., 100.), Some(READ_AT), "a note a little too long starts at the top too");
}

#[test]
fn many_headings_come_closer_and_then_only_those_around() {
    assert_eq!(fit(1, 0, 300.), (PITCH, 0..1));
    assert_eq!(fit(5, 4, 300.), (PITCH, 0..5));
    let (pitch, shown) = fit(30, 0, 300.);
    assert_eq!((pitch, shown), (10., 0..30), "all of them, closer");
    for current in [0, 100, 199] {
        let (pitch, shown) = fit(200, current, 300.);
        assert_eq!((pitch, shown.len()), (MIN_PITCH, 50));
        assert!(shown.contains(&current) && shown.end <= 200, "{shown:?} around {current}");
    }
}

#[gpui::test]
fn lines_stand_in_the_margin_and_only_with_headings(cx: &mut TestAppContext) {
    let (ed, cx) = open(long(), cx);
    let view = ed.read_with(cx, |ed, _| ed.list.viewport_bounds());
    let first = cx.debug_bounds("floating-outline-line-0").expect("a line per heading");
    let second = cx.debug_bounds("floating-outline-line-1").unwrap();
    assert!(cx.debug_bounds("floating-outline-line-5").is_some());
    assert_eq!((first.size.width, second.size.width, first.size.height), (px(12.), px(9.), px(1.5)));
    assert_eq!(first.right(), second.right(), "right-aligned");
    assert_eq!(second.top() - first.top(), px(12.));
    assert_eq!(first.right(), view.right() - px(14.));
    let sharp = |p: Pixels| (f32::from(p) * 2.).fract() == 0.;
    assert!(sharp(first.top()) && sharp(second.bottom()), "on whole Retina pixels: {first:?}");
    let all = cx.debug_bounds("floating-outline").unwrap();
    assert!(all.left() >= view.right() - px(32.) && all.right() <= view.right() - px(12.), "between the text and the scrollbar: {all:?}");
    assert!((all.center().y - view.center().y).abs() <= px(0.5), "halfway down: {all:?} in {view:?}");
    assert!(all.size.width >= px(20.), "room to point at: {all:?}");
    // They stay where they are while the note scrolls.
    scroll_to(&ed, 60, cx);
    assert_eq!(cx.debug_bounds("floating-outline-line-0").unwrap(), first);
    // The headings taken out: nothing. One typed: its line, at once.
    ed.update(cx, |ed, cx| {
        ed.core.doc.blocks.retain(|b| !matches!(b.kind, BlockKind::Heading { .. }));
        ed.core.touch();
        cx.notify();
    });
    frame(cx);
    assert!(cx.debug_bounds("floating-outline").is_none());
    ed.update(cx, |ed, cx| {
        ed.core.doc.blocks.insert(3, h(900, 1, "Typed"));
        ed.core.touch();
        cx.notify();
    });
    frame(cx);
    assert!(cx.debug_bounds("floating-outline-line-0").is_some());
}

#[gpui::test]
fn the_bright_line_follows_the_scroll(cx: &mut TestAppContext) {
    let (ed, cx) = open(long(), cx);
    assert_eq!(now(&ed, cx), 0);
    // Row 42 is heading 101 (the title is row 0).
    scroll_to(&ed, 36, cx);
    assert_eq!(now(&ed, cx), 0, "101 is in view, not reached yet");
    scroll_to(&ed, 42, cx);
    assert_eq!(now(&ed, cx), 1);
    scroll_to(&ed, 60, cx);
    assert_eq!(now(&ed, cx), 1, "under it");
    scroll_to(&ed, 83, cx);
    assert_eq!(now(&ed, cx), 2);
    ed.update(cx, |ed, cx| {
        ed.list.scroll_to_end();
        cx.notify();
    });
    frame(cx);
    assert_eq!(now(&ed, cx), 5, "the last one, which can't come to the top");
    scroll_to(&ed, 0, cx);
    assert_eq!(now(&ed, cx), 0);
}

fn caret_in(ed: &Entity<Editor>, id: u64, cx: &mut VisualTestContext) {
    ed.update(cx, |ed, cx| {
        ed.core.sel = Some(Sel::caret(Pos { block: BlockId(id), offset: 0 }));
        cx.notify();
    });
    frame(cx);
}

fn table() -> Block {
    block(700, BlockKind::Table(learning_skills_core::Table::empty(3, 3)), "")
}

/// Nothing to scroll: the heading the caret is under, a table's cell too,
/// and after a click on another as well.
#[gpui::test]
fn a_short_note_goes_by_the_caret(cx: &mut TestAppContext) {
    let (ed, cx) = open(vec![h(1, 1, "One"), block(2, BlockKind::Text, "a"), h(3, 2, "Two"), table()], cx);
    let cell = ed.read_with(cx, |ed, _| match &ed.core.doc.blocks[3].kind {
        BlockKind::Table(t) => t.rows[1][0].id.0,
        _ => unreachable!(),
    });
    assert_ne!(cell, 0, "the editor gave the cells ids");
    caret_in(&ed, 2, cx);
    assert_eq!(now(&ed, cx), 0);
    caret_in(&ed, cell, cx);
    assert_eq!(now(&ed, cx), 1, "in the table under Two");
    ed.update_in(cx, |ed, window, cx| ed.floating_go(BlockId(3), window, cx));
    frame(cx);
    caret_in(&ed, 2, cx);
    assert_eq!(now(&ed, cx), 0, "the click doesn't hold it");
}

/// The heading at the top, typed in: its row has no place until it's laid
/// out again, and it stays the bright one in that very frame.
#[gpui::test]
fn typing_in_the_heading_keeps_it_bright(cx: &mut TestAppContext) {
    let (ed, cx) = open(long(), cx);
    scroll_to(&ed, 42, cx);
    assert_eq!(now(&ed, cx), 1);
    for word in ["Longer", "Longer still"] {
        ed.update(cx, |ed, cx| {
            ed.core.doc.blocks[41].text = RichText::plain(word);
            ed.core.touch();
            cx.notify();
        });
        // One frame: no second to put it right.
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(now(&ed, cx), 1, "{word}");
    }
}

/// As wide as the note goes, a table's "+" bar is where the lines are:
/// the press is the table's.
#[gpui::test]
fn a_wide_table_behind_the_lines_keeps_its_bar(cx: &mut TestAppContext) {
    // Tall enough to be behind the middle of the note.
    let mut blocks = vec![block(700, BlockKind::Table(learning_skills_core::Table::empty(20, 3)), "")];
    blocks.extend(long());
    let (ed, cx) = open(blocks, cx);
    let on = cx.debug_bounds("floating-outline").unwrap().center();
    ed.update(cx, |ed, cx| ed.set_full_width(true, cx));
    frame(cx);
    move_to(on, cx);
    rest(cx);
    assert!(!card(cx), "the table's");
    ed.update(cx, |ed, cx| ed.set_full_width(false, cx));
    frame(cx);
    move_to(on + point(px(1.), px(0.)), cx);
    rest(cx);
    assert!(card(cx), "the reading width: the bar is far from it");
}

#[gpui::test]
fn resting_on_it_opens_the_card_and_leaving_closes_it(cx: &mut TestAppContext) {
    let (_ed, cx) = open(long(), cx);
    let on = cx.debug_bounds("floating-outline").unwrap().center();
    let away = point(px(300.), px(150.));
    // Just passing over: nothing.
    move_to(on, cx);
    move_to(away, cx);
    rest(cx);
    assert!(!card(cx), "passed over");
    // A selection dragged over it: nothing.
    cx.simulate_mouse_move(on, MouseButton::Left, Modifiers::none());
    rest(cx);
    assert!(!card(cx), "a drag");
    move_to(on, cx);
    rest(cx);
    assert!(card(cx));
    let (lines, bounds) = (cx.debug_bounds("floating-outline").unwrap(), cx.debug_bounds("floating-outline-card").unwrap());
    assert!(bounds.contains(&lines.origin) && bounds.contains(&lines.bottom_right()), "the card covers the lines");
    // Along the card: it stays.
    move_to(cx.debug_bounds("floating-outline-row-5").unwrap().center(), cx);
    rest(cx);
    assert!(card(cx));
    move_to(away, cx);
    rest(cx);
    assert!(!card(cx));
}

#[gpui::test]
fn a_click_goes_there_and_it_stays_the_current_one(cx: &mut TestAppContext) {
    let (ed, cx) = open(long(), cx);
    move_to(cx.debug_bounds("floating-outline").unwrap().center(), cx);
    rest(cx);
    // The last but one: the note's end keeps it from the top.
    for (row, id) in [(4, 401), (2, 201), (5, 402)] {
        let at = cx.debug_bounds(Box::leak(format!("floating-outline-row-{row}").into_boxed_str())).unwrap().center();
        cx.simulate_click(at, Modifiers::none());
        frame(cx);
        assert_eq!(ed.read_with(cx, |ed, _| ed.core.sel.unwrap().caret), Pos { block: BlockId(id), offset: 0 });
        assert_eq!(now(&ed, cx), row, "the one clicked is current");
        assert!(card(cx), "open while the pointer is on it");
    }
    assert!(cx.update(|window, cx| ed.read(cx).focus.is_focused(window)), "the note has the keys");
    scroll_to(&ed, 60, cx);
    assert_eq!(now(&ed, cx), 1, "scrolled since: by the scroll again");
    // One gone to at the end, away and back to the same place: the scroll's.
    ed.update_in(cx, |ed, window, cx| ed.floating_go(BlockId(401), window, cx));
    frame(cx);
    assert_eq!(now(&ed, cx), 4);
    scroll_to(&ed, 60, cx);
    ed.update(cx, |ed, cx| {
        ed.list.scroll_to_end();
        cx.notify();
    });
    frame(cx);
    assert_eq!(now(&ed, cx), 5);
}

/// More headings than fit, in a small and a very tall window: the card
/// still covers every line.
#[gpui::test]
fn the_card_covers_the_lines_of_a_note_full_of_headings(cx: &mut TestAppContext) {
    let blocks = (0..200).map(|i| h(i + 1, 1 + (i % 3) as u8, "Part")).collect();
    let (_ed, cx) = open(blocks, cx);
    for height in [200., 600., 1600.] {
        cx.simulate_resize(size(px(1000.), px(height)));
        frame(cx);
        let lines = cx.debug_bounds("floating-outline").unwrap();
        cx.simulate_click(lines.center(), Modifiers::none());
        frame(cx);
        let bounds = cx.debug_bounds("floating-outline-card").unwrap();
        assert!(bounds.contains(&lines.origin) && bounds.contains(&lines.bottom_right()), "{height}: {lines:?} in {bounds:?}");
        assert!(bounds.bottom() < px(height), "{height}: {bounds:?} in the note");
        cx.simulate_click(point(px(300.), px(100.)), Modifiers::none());
        frame(cx);
        assert!(!card(cx));
    }
}

/// The card opens around the lines' middle, all of it in the note, and
/// both stay clear of the find box, in a short pane too.
#[gpui::test]
fn the_card_is_around_the_lines_and_under_the_find_box(cx: &mut TestAppContext) {
    let (ed, cx) = open(long(), cx);
    let look = |cx: &mut VisualTestContext| {
        let lines = cx.debug_bounds("floating-outline").unwrap();
        cx.simulate_click(lines.center(), Modifiers::none());
        frame(cx);
        let bounds = cx.debug_bounds("floating-outline-card").unwrap();
        assert!(bounds.contains(&lines.origin) && bounds.contains(&lines.bottom_right()), "{lines:?} in {bounds:?}");
        cx.simulate_click(point(px(300.), px(150.)), Modifiers::none());
        frame(cx);
        assert!(!card(cx));
        (lines, bounds)
    };
    let (lines, bounds) = look(cx);
    assert!((bounds.center().y - lines.center().y).abs() <= px(0.5), "{bounds:?} around {lines:?}");
    ed.update_in(cx, |ed, window, cx| ed.open_find(window, cx));
    frame(cx);
    assert_eq!(look(cx).0, lines, "far under the find box: they stay");
    for height in [160., 220.] {
        cx.simulate_resize(size(px(1000.), px(height)));
        frame(cx);
        let find = cx.debug_bounds("find-box").expect("the find box");
        let (lines, bounds) = look(cx);
        assert!(lines.top() >= find.bottom() && bounds.top() >= find.bottom(), "{height}: {lines:?} and {bounds:?} under {find:?}");
        assert!(bounds.bottom() < px(height), "{height}: {bounds:?} in the note");
    }
}

/// A press on the lines opens the card and leaves the caret; the wheel
/// over them is the note's; a press beside them is the note's too.
#[gpui::test]
fn it_takes_only_its_own_presses(cx: &mut TestAppContext) {
    let (ed, cx) = open(long(), cx);
    let caret = |ed: &Entity<Editor>, cx: &mut VisualTestContext| ed.read_with(cx, |ed, _| ed.core.sel.map(|s| s.caret));
    let lines = cx.debug_bounds("floating-outline").unwrap();
    let before = caret(&ed, cx);
    cx.simulate_event(ScrollEvent { position: lines.center(), delta: ScrollDelta::Pixels(point(px(0.), px(-200.))), ..Default::default() });
    frame(cx);
    assert!(ed.read_with(cx, |ed, _| ed.list.scroll_px_offset_for_scrollbar().y) < px(0.), "the note scrolled");
    cx.simulate_click(lines.center(), Modifiers::none());
    frame(cx);
    assert!(card(cx), "at once");
    assert_eq!(caret(&ed, cx), before);
    // A press in the text, the pointer not seen moving there first: the
    // card goes at once, and the caret is there.
    cx.simulate_click(point(px(300.), px(150.)), Modifiers::none());
    frame(cx);
    assert!(!card(cx));
    let before = {
        let now = caret(&ed, cx);
        assert_ne!(now, before);
        now
    };
    cx.simulate_click(point(lines.left() - px(4.), lines.center().y), Modifiers::none());
    frame(cx);
    assert!(!card(cx));
    assert!(caret(&ed, cx).is_some_and(|c| Some(c) != before), "the caret on that line");
}
