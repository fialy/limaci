//! ⌘C, ⌘X and ⌘V over tables: a table's words are in its cells, not in its
//! block's text, and must reach the clipboard before Cut takes them out.

use crate::editor::Editor;
use gpui::{ClipboardItem, Entity, TestAppContext, VisualTestContext};
use learning_skills_core::{Align, Block, BlockId, BlockKind, Document, Pos, RichText, Sel, Table, TableCell};

const MD: &str = "| Shop | Owes |\n| :--- | ---: |\n| Bakery | 12 \\| 13 |";

fn text(id: u64, s: &str) -> Block {
    let mut b = Block::new(BlockId(id), BlockKind::Text);
    b.text = RichText::plain(s);
    b
}

fn table(id: u64, rows: &[&[&str]]) -> Block {
    let cell = |s: &&str| TableCell { text: RichText::plain(*s), ..Default::default() };
    let t = Table { col_aligns: vec![Align::Left, Align::Right], rows: rows.iter().map(|r| r.iter().map(cell).collect()).collect(), ..Table::default() };
    Block::new(BlockId(id), BlockKind::Table(t))
}

fn shops(id: u64) -> Block {
    table(id, &[&["Shop", "Owes"], &["Bakery", "12 | 13"]])
}

fn open(cx: &mut TestAppContext, blocks: Vec<Block>) -> (Entity<Editor>, &mut VisualTestContext) {
    cx.update(|cx| {
        crate::editor::init(cx);
        crate::design::text_field::init(cx);
    });
    let (ed, cx) = cx.add_window_view(|_, cx| Editor::with_doc(cx, Document { blocks, ..Document::default() }));
    cx.update(|window, cx| {
        let f = ed.read(cx).focus.clone();
        window.focus(&f, cx);
    });
    // The test app's own clipboard, never the Mac's.
    cx.write_to_clipboard(ClipboardItem::new_string("copied before".into()));
    cx.run_until_parked();
    (ed, cx)
}

fn select(ed: &Entity<Editor>, cx: &mut VisualTestContext, from: (u64, usize), to: (u64, usize)) {
    let pos = |(id, offset)| Pos { block: BlockId(id), offset };
    ed.update(cx, |ed, cx| {
        ed.core.set_sel(Sel { anchor: pos(from), caret: pos(to) });
        cx.notify();
    });
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn copied(cx: &mut VisualTestContext) -> String {
    cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default()
}

/// What the note shows: each block's kind (a table with its cells) and words.
fn shown(ed: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<(BlockKind, String)> {
    ed.read_with(cx, |ed, _| ed.core.doc.blocks.iter().map(|b| (b.kind.clone(), b.text.text.clone())).collect())
}

fn as_shown(blocks: &[Block]) -> Vec<(BlockKind, String)> {
    blocks.iter().map(|b| (b.kind.clone(), b.text.text.clone())).collect()
}

#[gpui::test]
fn a_table_between_words_is_copied_and_cut_and_comes_back_whole(cx: &mut TestAppContext) {
    let note = vec![text(1, "one"), shops(2), text(3, "two")];
    let (ed, cx) = open(cx, note.clone());
    // Either way round.
    for (from, to) in [((1, 1), (3, 1)), ((3, 1), (1, 1))] {
        select(&ed, cx, from, to);
        press(cx, "cmd-c");
        assert_eq!(copied(cx), format!("ne\n\n{MD}\n\nt"), "readable in any app, the table apart from the words");
        assert_eq!(shown(&ed, cx), as_shown(&note), "Copy changes nothing");
    }
    cx.write_to_clipboard(ClipboardItem::new_string("copied before".into()));
    press(cx, "cmd-x");
    assert_eq!(copied(cx), format!("ne\n\n{MD}\n\nt"));
    assert_eq!(shown(&ed, cx), as_shown(&[text(1, "owo")]), "cut out");
    press(cx, "cmd-v");
    assert_eq!(shown(&ed, cx), as_shown(&note), "pasted back where it was: the same note");
    press(cx, "cmd-z");
    // The words alone, as after a quit or through another app.
    cx.write_to_clipboard(ClipboardItem::new_string(format!("ne\n\n{MD}\n\nt")));
    press(cx, "cmd-v");
    assert_eq!(shown(&ed, cx), as_shown(&note), "from the words: a table again");
    press(cx, "cmd-z");
    press(cx, "cmd-z");
    assert_eq!(shown(&ed, cx), as_shown(&note), "undo: the paste, then the cut");
}

#[gpui::test]
fn two_tables_are_both_cut_and_come_back(cx: &mut TestAppContext) {
    let other = table(3, &[&["Day", "Rain"], &["Monday", "yes"]]);
    let note = vec![text(1, "one"), shops(2), other, text(4, "two")];
    let (ed, cx) = open(cx, note.clone());
    select(&ed, cx, (1, 0), (4, 3));
    press(cx, "cmd-x");
    assert!(copied(cx).contains("Bakery") && copied(cx).contains("Monday"), "{:?}", copied(cx));
    assert_eq!(shown(&ed, cx), as_shown(&[text(1, "")]));
    press(cx, "cmd-v");
    assert_eq!(shown(&ed, cx), as_shown(&note));
}

/// ⌘A twice in a note that starts, ends, or both, with a table: the
/// selection's end is in a cell, and takes that table whole.
#[gpui::test]
fn a_selection_that_starts_or_ends_in_a_table_takes_it_whole(cx: &mut TestAppContext) {
    let (ed, cx) = open(cx, vec![text(1, "")]);
    let end = |id| table(id, &[&["Day", "Rain"], &["Monday", "yes"]]);
    for note in [
        vec![shops(1), text(2, "words")],
        vec![text(2, "words"), shops(1)],
        vec![shops(1), text(2, "words"), end(3)],
    ] {
        ed.update(cx, |ed, _| {
            ed.core.doc.blocks = note.clone();
            ed.core.ensure_cell_ids();
            ed.core.touch();
        });
        cx.write_to_clipboard(ClipboardItem::new_string("copied before".into()));
        select(&ed, cx, (2, 2), (2, 2));
        press(cx, "cmd-a");
        press(cx, "cmd-a");
        press(cx, "cmd-c");
        let text_copied = copied(cx);
        assert!(text_copied.contains("words") && text_copied.contains("Bakery"), "{text_copied:?}");
        assert_eq!(text_copied.contains("Monday"), note.len() == 3, "{text_copied:?}");
        assert_eq!(shown(&ed, cx), as_shown(&note), "Copy changes nothing");
        press(cx, "cmd-x");
        assert_eq!(copied(cx), text_copied);
        assert_eq!(shown(&ed, cx), as_shown(&[text(1, "")]), "all of it cut");
        press(cx, "cmd-v");
        assert_eq!(shown(&ed, cx), as_shown(&note), "and all of it back");
    }
}

/// ⌘A in a table: its cell, then its cells. They're cut empty, the table
/// stays, and the words come back into it, or as a table elsewhere.
#[gpui::test]
fn a_table_alone_is_cut_and_comes_back(cx: &mut TestAppContext) {
    let note = vec![shops(1), text(2, "")];
    let (ed, cx) = open(cx, note.clone());
    let cell = ed.update(cx, |ed, _| ed.core.cell_id(0, 0, 0).unwrap().0);
    select(&ed, cx, (cell, 0), (cell, 0));
    press(cx, "cmd-a");
    press(cx, "cmd-a");
    press(cx, "cmd-x");
    assert_eq!(copied(cx), "Shop\tOwes\nBakery\t12 | 13");
    assert_eq!(shown(&ed, cx), as_shown(&[table(1, &[&["", ""], &["", ""]]), text(2, "")]));
    press(cx, "cmd-v");
    assert_eq!(shown(&ed, cx), as_shown(&note), "back in its cells");
    select(&ed, cx, (2, 0), (2, 0));
    press(cx, "cmd-v");
    assert_eq!(shown(&ed, cx), as_shown(&[shops(1), shops(2)]), "a table outside one");
}

#[gpui::test]
fn words_without_a_table_are_copied_as_before(cx: &mut TestAppContext) {
    let (ed, cx) = open(cx, vec![text(1, "one"), text(2, ""), text(3, "a | b")]);
    select(&ed, cx, (1, 1), (3, 5));
    press(cx, "cmd-x");
    assert_eq!(copied(cx), "ne\n\na | b");
    assert_eq!(shown(&ed, cx), as_shown(&[text(1, "o")]));
}
