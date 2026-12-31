//! ⌘G / ⇧⌘G, ⌥⌘4 and ⌃K in a note (shortcuts-rework.md, step 8).

use crate::editor::{DeleteToLineEnd, Editor, FindNext, FindPrevious, TurnTodo, Undo};
use crate::test_keys::press;
use gpui::{Entity, Focusable, TestAppContext, VisualTestContext};
use learning_skills_core::{Block, BlockId, BlockKind, Document, Pos, RichText, Sel};

fn block(id: u64, kind: BlockKind, text: &str) -> Block {
    let mut b = Block::new(BlockId(id), kind);
    b.text = RichText::plain(text);
    b
}

fn open(blocks: Vec<Block>, cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::editor::init(cx);
        crate::design::text_field::init(cx);
    });
    let doc = Document { blocks, ..Document::default() };
    let (ed, cx) = cx.add_window_view(|_, cx| Editor::with_doc(cx, doc));
    cx.update(|window, _| window.activate_window());
    to_note(&ed, cx);
    (ed, cx)
}

/// The keys in the note itself.
fn to_note(ed: &Entity<Editor>, cx: &mut VisualTestContext) {
    ed.update_in(cx, |ed, window, cx| window.focus(&ed.focus, cx));
    cx.run_until_parked();
}

fn caret(ed: &Entity<Editor>, cx: &mut VisualTestContext, block: u64, offset: usize) {
    ed.update(cx, |ed, cx| {
        ed.core.set_sel(Sel::caret(Pos { block: BlockId(block), offset }));
        cx.notify();
    });
    cx.run_until_parked();
}

fn sel(ed: &Entity<Editor>, cx: &mut VisualTestContext) -> (u64, usize, usize) {
    ed.read_with(cx, |ed, _| {
        let s = ed.core.sel.unwrap();
        (s.caret.block.0, s.anchor.offset, s.caret.offset)
    })
}

fn text(ed: &Entity<Editor>, cx: &mut VisualTestContext, i: usize) -> String {
    ed.read_with(cx, |ed, _| ed.core.doc.blocks[i].text.text.clone())
}

fn kinds(ed: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<BlockKind> {
    ed.read_with(cx, |ed, _| ed.core.doc.blocks.iter().map(|b| b.kind.clone()).collect())
}

/// Three hits, looked for and left at the first; the keys in the field.
fn three_hits(cx: &mut TestAppContext) -> (Entity<Editor>, &mut VisualTestContext) {
    let (ed, cx) = open(vec![block(1, BlockKind::Text, "a scale, a scale"), block(2, BlockKind::Text, "one more scale")], cx);
    caret(&ed, cx, 1, 0);
    cx.simulate_keystrokes("cmd-f");
    cx.simulate_input("scale");
    cx.run_until_parked();
    assert_eq!(sel(&ed, cx), (1, 2, 7), "the first");
    (ed, cx)
}

#[gpui::test]
fn cmd_g_goes_to_the_next_hit_and_shift_back_from_the_note_and_the_field(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = three_hits(cx);
    for from in ["the field", "the note"] {
        if from == "the note" {
            to_note(&ed, cx);
        }
        press(cx, &FindNext);
        assert_eq!(sel(&ed, cx), (1, 11, 16), "{from}: the second");
        press(cx, &FindNext);
        assert_eq!(sel(&ed, cx), (2, 9, 14), "{from}: the third");
        press(cx, &FindPrevious);
        assert_eq!(sel(&ed, cx), (1, 11, 16), "{from}: back to the second");
        press(cx, &FindNext);
        press(cx, &FindNext);
        assert_eq!(sel(&ed, cx), (1, 2, 7), "{from}: round to the first");
        assert_eq!(ed.read_with(cx, |ed, _| ed.find.as_ref().unwrap().cursor), 0, "{from}: and the box counts it");
    }
}

/// Typing in the note between two ⌘G moves the words the box found: the
/// next one is where it is now.
#[gpui::test]
fn cmd_g_after_typing_finds_the_words_where_they_are_now(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = three_hits(cx);
    to_note(&ed, cx);
    // The first two hits go, and the third moves on.
    ed.update(cx, |ed, cx| {
        ed.core.doc.blocks[0].text = RichText::plain("a");
        ed.core.doc.blocks[1].text = RichText::plain("and one more scale");
        ed.core.set_sel(Sel::caret(Pos { block: BlockId(1), offset: 1 }));
        cx.notify();
    });
    cx.run_until_parked();
    press(cx, &FindNext);
    assert_eq!(sel(&ed, cx), (2, 13, 18));
    assert_eq!(ed.read_with(cx, |ed, _| ed.find.as_ref().unwrap().hits.len()), 1);
}

#[gpui::test]
fn cmd_g_with_the_box_closed_opens_it_and_types_nothing(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = open(vec![block(1, BlockKind::Text, "words")], cx);
    caret(&ed, cx, 1, 5);
    press(cx, &FindNext);
    let open = ed.read_with(cx, |ed, _| ed.find_field.clone()).expect("open");
    assert!(cx.update(|window, cx| open.read(cx).focus_handle(cx).is_focused(window)), "the keys in its field");
    assert_eq!((text(&ed, cx, 0).as_str(), open.read_with(cx, |f, _| f.text().to_string()).as_str()), ("words", ""));
}

#[gpui::test]
fn alt_cmd_4_makes_a_to_do_and_leaves_a_tick(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (done, open_) = (BlockKind::Todo { done: true }, BlockKind::Todo { done: false });
    let (ed, cx) = open(vec![block(1, done.clone(), "ticked"), block(2, BlockKind::Text, "plain"), block(3, open_.clone(), "not ticked")], cx);
    caret(&ed, cx, 1, 0);
    press(cx, &TurnTodo);
    assert_eq!(kinds(&ed, cx)[0], done, "its tick stays");
    assert!(!ed.update(cx, |ed, _| ed.core.undo()), "nothing changed: nothing to undo");
    caret(&ed, cx, 2, 0);
    press(cx, &TurnTodo);
    assert_eq!(kinds(&ed, cx), [done.clone(), open_.clone(), open_.clone()]);
    press(cx, &Undo);
    assert_eq!(kinds(&ed, cx)[1], BlockKind::Text, "one step back");
    // All three selected: only the paragraph changes.
    ed.update(cx, |ed, cx| {
        ed.core.set_sel(Sel { anchor: Pos { block: BlockId(1), offset: 0 }, caret: Pos { block: BlockId(3), offset: 2 } });
        cx.notify();
    });
    cx.run_until_parked();
    press(cx, &TurnTodo);
    assert_eq!(kinds(&ed, cx), [done, open_.clone(), open_]);
}

#[gpui::test]
fn ctrl_k_deletes_the_rest_of_the_line(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = open(vec![block(1, BlockKind::Text, "one two\nthree"), block(2, BlockKind::Text, "next")], cx);
    caret(&ed, cx, 1, 3);
    press(cx, &DeleteToLineEnd);
    assert_eq!((text(&ed, cx, 0).as_str(), sel(&ed, cx)), ("one\nthree", (1, 3, 3)), "this line only");
    press(cx, &DeleteToLineEnd);
    assert_eq!(text(&ed, cx, 0), "one\nthree", "at the line's end: nothing");
    press(cx, &Undo);
    assert_eq!((text(&ed, cx, 0).as_str(), sel(&ed, cx)), ("one two\nthree", (1, 7, 3)), "one step back, the caret where it was");
    // At a block's end the next block stays where it is.
    caret(&ed, cx, 1, 13);
    press(cx, &DeleteToLineEnd);
    assert_eq!((text(&ed, cx, 0).as_str(), text(&ed, cx, 1).as_str()), ("one two\nthree", "next"));
}

/// A long line shown as several: only to the end of the row the caret is
/// on, as ⌘→ goes.
#[gpui::test]
fn ctrl_k_in_a_wrapped_line_stops_at_the_rows_end(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let long = "word ".repeat(200);
    let (ed, cx) = open(vec![block(1, BlockKind::Text, long.trim_end())], cx);
    let rows = ed.read_with(cx, |ed, _| ed.text_cache.borrow().get(&BlockId(1)).unwrap().rows.iter().map(|r| r.range.clone()).collect::<Vec<_>>());
    assert!(rows.len() > 2, "it wraps: {rows:?}");
    let (at, end) = (rows[1].start + 5, rows[1].end);
    caret(&ed, cx, 1, at);
    press(cx, &DeleteToLineEnd);
    let all = long.trim_end();
    assert_eq!(text(&ed, cx, 0), format!("{}{}", &all[..at], &all[end..]));
}

/// ⌃K on a picture or a divider removes nothing.
#[gpui::test]
fn ctrl_k_on_a_divider_does_nothing(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (ed, cx) = open(vec![block(1, BlockKind::Text, "a"), block(2, BlockKind::Divider, ""), block(3, BlockKind::Text, "b")], cx);
    caret(&ed, cx, 2, 0);
    press(cx, &DeleteToLineEnd);
    assert_eq!(kinds(&ed, cx).len(), 3);
}
