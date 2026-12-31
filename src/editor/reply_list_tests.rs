//! Lists in a reply (`render::reply_places`): a narrow marker column, a
//! list in a list under its parent's text, numbers that always fit. A
//! note's lists stay as they are.

use super::{Editor, render};
use gpui::{Entity, HeadlessAppContext, Modifiers, MouseButton, Pixels, TestAppContext, TextRun, VisualTestContext, WindowTextSystem, black, font, point, px};
use learning_skills_core::list::ordered_numbers;
use learning_skills_core::{Block, BlockId, BlockKind, Document, RichText};

const LONG: &str = "An item whose words go on and on, past the end of the line and on to the next one, and then on again to one more, so that it wraps wherever it stands in a window of any usual width at all, and once more to be sure.";

/// As long as wraps in the tests' window, 1920 wide.
fn long() -> String {
    LONG.repeat(3)
}

fn blocks(items: &[(BlockKind, u8, &str)]) -> Vec<Block> {
    items
        .iter()
        .enumerate()
        .map(|(i, (kind, depth, text))| {
            let mut b = Block::new(BlockId(i as u64 + 1), kind.clone());
            b.depth = *depth;
            b.text = RichText::plain(*text);
            b
        })
        .collect()
}

fn reply(blocks: Vec<Block>, cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
    let (ed, cx) = cx.add_window_view(|_, cx| Editor::read_only(blocks, cx));
    cx.run_until_parked();
    (ed, cx)
}

/// Block `id`'s text: its left and right edge.
fn edges(ed: &Entity<Editor>, id: u64, cx: &mut VisualTestContext) -> (Pixels, Pixels) {
    ed.read_with(cx, |ed, _| {
        let c = ed.text_cache.borrow();
        let b = c.get(&BlockId(id)).expect("the block is drawn").bounds;
        (b.left(), b.right())
    })
}

fn marker(id: u64, cx: &mut VisualTestContext) -> gpui::Bounds<Pixels> {
    cx.debug_bounds(Box::leak(format!("list-marker-{id}").into_boxed_str())).expect("the marker is drawn")
}

fn nested() -> Vec<Block> {
    use BlockKind::{Bullet, Text};
    let long = long();
    let l = long.as_str();
    blocks(&[(Text, 0, "Before."), (Bullet, 0, l), (Bullet, 1, l), (Text, 1, l), (Bullet, 2, l), (BlockKind::Todo { done: false }, 0, "To do")])
}

#[gpui::test]
fn a_replys_list_in_a_list_starts_under_its_parents_text(cx: &mut TestAppContext) {
    let (ed, cx) = reply(nested(), cx);
    let (left, right) = edges(&ed, 1, cx);
    for (id, x) in [(2, 22.), (3, 44.), (4, 22.), (5, 66.), (6, 22.)] {
        assert_eq!(edges(&ed, id, cx).0 - left, px(x), "block {id}");
    }
    for id in 2..=5 {
        assert!(edges(&ed, id, cx).1 <= right, "block {id} ends inside the reply");
    }
    // The bullets, by depth: their size, and their middle 10 in.
    for (id, x, size) in [(2, 0., 5.), (3, 22., 5.), (5, 44., 4.5)] {
        let m = marker(id, cx);
        assert_eq!(m.size.width, px(size), "block {id}");
        assert!((m.center().x - left - px(x + 10.)).abs() < px(0.6), "block {id}: {:?}", m.center().x - left);
        let line = ed.read_with(cx, |ed, _| ed.text_cache.borrow()[&BlockId(id)].bounds.top());
        assert!((m.center().y - line - px(12.)).abs() < px(0.6), "block {id}: {:?} down", m.center().y - line);
    }
}

#[gpui::test]
fn a_drag_in_a_replys_nested_item_selects_the_words_under_it(cx: &mut TestAppContext) {
    let (ed, cx) = reply(nested(), cx);
    let at = |i: usize, cx: &mut VisualTestContext| {
        ed.read_with(cx, |ed, _| {
            let c = ed.text_cache.borrow();
            let l = &c[&BlockId(5)];
            l.position_for(i) + point(px(1.), l.line_height / 2.)
        })
    };
    // On its second row, too.
    let second = ed.read_with(cx, |ed, _| ed.text_cache.borrow()[&BlockId(5)].rows[1].range.start) + 4;
    for (from, to) in [(3, 7), (second, second + 5)] {
        let (a, b) = (at(from, cx), at(to, cx));
        cx.simulate_mouse_down(a, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(b, MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(b, MouseButton::Left, Modifiers::none());
        let sel = ed.read_with(cx, |ed, _| ed.core.sel).expect("words are selected");
        assert_eq!((sel.anchor.block, sel.anchor.offset, sel.caret.block, sel.caret.offset), (BlockId(5), from, BlockId(5), to));
    }
}

#[gpui::test]
fn a_notes_lists_keep_their_column_gap_and_step(cx: &mut TestAppContext) {
    let (ed, cx) = cx.add_window_view(|_, cx| Editor::with_doc(cx, Document { blocks: nested(), ..Document::default() }));
    cx.run_until_parked();
    let left = edges(&ed, 1, cx).0;
    for (id, x) in [(2, 30.), (3, 50.), (4, 20.), (5, 70.), (6, 30.)] {
        assert_eq!(edges(&ed, id, cx).0 - left, px(x), "block {id}");
    }
    assert!(cx.debug_bounds("list-marker-2").is_none(), "its bullet is still a letter");
}

#[gpui::test]
fn a_run_of_ten_lines_up_and_its_markers_fit(cx: &mut TestAppContext) {
    use BlockKind::{Bullet, Ordered};
    let mut items = vec![(BlockKind::Text, 0, "Before.")];
    items.extend((0..10).map(|_| (Ordered, 0, "Step")));
    items.push((Bullet, 1, "In the tenth"));
    let (ed, cx) = reply(blocks(&items), cx);
    let left = edges(&ed, 1, cx).0;
    let text = edges(&ed, 2, cx).0;
    for id in 2..=11 {
        assert_eq!(edges(&ed, id, cx).0, text, "item {}", id - 1);
        let m = marker(id, cx);
        assert_eq!((m.left(), m.right()), (left, text - px(6.)), "item {}: in its column, clear of the text", id - 1);
    }
    assert_eq!(edges(&ed, 12, cx).0 - text, px(22.), "the list in the tenth starts under its text");
}

#[cfg(target_os = "macos")]
/// With the Mac's own letters: a short run has the usual column, one that
/// reaches 10 a wider one, all of it, and the next run starts again.
#[test]
fn only_a_run_with_a_wide_number_has_a_wider_column() {
    use BlockKind::{Ordered, Text};
    let mut items = vec![(Ordered, 0, ""); 9];
    items.push((Text, 0, ""));
    items.extend(vec![(Ordered, 0, ""); 10]);
    items.push((Ordered, 1, ""));
    items.extend(vec![(Ordered, 2, ""); 8]);
    let b = blocks(&items);
    let mut cx = HeadlessAppContext::with_platform(std::sync::Arc::new(gpui_platform_apple::AppleTextSystem::new()), std::sync::Arc::new(()), || Ok(None));
    let p = cx.update(|cx| render::reply_places(&b, &ordered_numbers(&b), cx.text_system()));
    assert!(p[..10].iter().all(|p| p.marker_w == 16.), "1. to 9.: {p:?}");
    let ten = p[10].marker_w;
    assert!(ten > 16. && ten < 28., "10.: {ten}");
    assert!(p[10..20].iter().all(|p| p.marker_w == ten && p.indent == 0.));
    assert_eq!((p[20].indent, p[20].marker_w), (ten + 6., 16.), "a. in the tenth");
    assert!(p[21..].iter().all(|q| q.marker_w == p[21].marker_w && q.marker_w > 16. && q.indent == ten + 6. + 22.), "viii.: {p:?}");
    // As the Mac draws them, the widest numbers fit their columns.
    cx.update(|cx| {
        for (marker, column) in [("9.", 16.), ("10.", ten), ("viii.", p[21].marker_w)] {
            let run = TextRun { len: marker.len(), font: font(crate::fonts::BODY), color: black(), background_color: None, underline: None, strikethrough: None };
            let w = WindowTextSystem::new(cx.text_system().clone()).shape_line(marker.into(), px(14.), &[run], None).width;
            assert!(w <= px(column), "{marker} is {w:?} wide, its column {column}");
        }
    });
}
