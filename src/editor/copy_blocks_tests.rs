//! ⌘C, ⌘X and ⌘V, and Vim's keys, over every kind of block: what's pasted
//! here is the blocks themselves, and other apps get words.

use crate::editor::Editor;
use gpui::{ClipboardItem, Entity, TestAppContext, VisualTestContext};
use learning_skills_core::{Align, Block, BlockId, BlockKind, Color, Document, Pos, RichText, Sel, Table, TableCell};

/// A library folder of the test's own, gone after it.
struct Dir(std::path::PathBuf);

impl Dir {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("lsk-copy-blocks-{}-{:x}", std::process::id(), learning_skills_core::block::random_block_id()));
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn block(id: u64, kind: BlockKind, s: &str) -> Block {
    let mut b = Block::new(BlockId(id), kind);
    b.text = RichText::plain(s);
    b
}

fn text(id: u64, s: &str) -> Block {
    block(id, BlockKind::Text, s)
}

fn holding(id: u64, kind: BlockKind, s: &str, children: Vec<Block>) -> Block {
    Block { children, ..block(id, kind, s) }
}

fn file(id: u64) -> Block {
    block(id, BlockKind::File { path: "plan.pdf".into(), name: "The plan".into() }, "")
}

fn audio(id: u64, name: &str) -> Block {
    block(id, BlockKind::Audio { src: "clip.m4a".into(), duration_s: 3. }, name)
}

/// Each kind, and words of it that other apps must get.
fn kinds() -> Vec<(&'static str, Block, &'static str)> {
    let cell = |s: &str| TableCell { text: RichText::plain(s), ..Default::default() };
    // What Markdown doesn't hold: widths, and no header row.
    let table = Table { col_aligns: vec![Align::Left; 2], widths: Some(vec![90., 60.]), header: false, rows: vec![vec![cell("Bakery"), cell("12")]] };
    let nested = || vec![text(20, "inside"), holding(21, BlockKind::Quote, "deeper", vec![text(22, "deepest")])];
    let mut loud = block(2, BlockKind::Heading { level: 2 }, "loud");
    loud.bg = Some(Color(0xffee00));
    vec![
        ("file", file(2), "The plan"),
        ("recording", audio(2, "Talk"), "Talk"),
        ("recording without a name", audio(2, ""), ""),
        ("divider", block(2, BlockKind::Divider, ""), ""),
        ("picture", block(2, BlockKind::Image { src: "p.png".into(), alt: Some("A cat".into()), width: Some(80.) }, ""), "A cat"),
        ("quote", holding(2, BlockKind::Quote, "said", nested()), "said\ninside\ndeeper\ndeepest"),
        ("callout", holding(2, BlockKind::Callout, "note", nested()), "note\ninside\ndeeper\ndeepest"),
        ("columns", holding(2, BlockKind::Columns, "", nested()), "inside\ndeeper\ndeepest"),
        ("table", Block::new(BlockId(2), BlockKind::Table(table)), "| Bakery | 12 |"),
        ("heading", loud, "loud"),
        ("nested to-do", Block { depth: 2, ..block(2, BlockKind::Todo { done: true }, "done") }, "done"),
    ]
}

fn open<'a>(cx: &'a mut TestAppContext, blocks: Vec<Block>, dir: &std::path::Path) -> (Entity<Editor>, &'a mut VisualTestContext) {
    crate::persistence::use_test_dir(dir);
    cx.update(|cx| {
        crate::editor::init(cx);
        crate::design::text_field::init(cx);
    });
    let (ed, cx) = cx.add_window_view(|_, cx| Editor::with_doc(cx, Document { blocks, ..Document::default() }));
    cx.update(|window, cx| {
        let f = ed.read(cx).focus.clone();
        window.focus(&f, cx);
    });
    cx.run_until_parked();
    (ed, cx)
}

/// Another note in the editor, with nothing to undo.
fn show(ed: &Entity<Editor>, cx: &mut VisualTestContext, blocks: Vec<Block>) {
    ed.update(cx, |ed, cx| {
        ed.core = learning_skills_core::Core::new(Document { blocks, ..Document::default() });
        ed.core.ensure_cell_ids();
        cx.notify();
    });
    cx.run_until_parked();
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

fn blocks(ed: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<Block> {
    ed.read_with(cx, |ed, _| ed.core.doc.blocks.clone())
}

/// `blocks` without their ids and cells' ids: everything a note shows.
fn bare(blocks: &[Block]) -> Vec<Block> {
    blocks
        .iter()
        .map(|b| {
            let mut b = Block { id: BlockId(0), children: bare(&b.children), ..b.clone() };
            if let BlockKind::Table(t) = &mut b.kind {
                t.rows.iter_mut().flatten().for_each(|c| c.id = BlockId(0));
            }
            b
        })
        .collect()
}

fn ids(blocks: &[Block], out: &mut Vec<u64>) {
    for b in blocks {
        out.push(b.id.0);
        if let BlockKind::Table(t) = &b.kind {
            out.extend(t.rows.iter().flatten().map(|c| c.id.0));
        }
        ids(&b.children, out);
    }
}

fn assert_ids_differ(blocks: &[Block], what: &str) {
    let mut all = Vec::new();
    ids(blocks, &mut all);
    let n = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), n, "{what}: no two ids the same");
}

#[gpui::test]
fn every_kind_is_cut_and_comes_back_whole_and_undo_brings_it_back(cx: &mut TestAppContext) {
    let dir = Dir::new();
    let (ed, cx) = open(cx, vec![text(1, "")], &dir.0);
    for (what, b, words) in kinds() {
        let note = vec![text(1, "one"), b, text(3, "two")];
        // Partway in the words around it, and all of them.
        for (from, to, left) in [((1, 1), (3, 1), "owo"), ((1, 0), (3, 3), "")] {
            show(&ed, cx, note.clone());
            select(&ed, cx, from, to);
            press(cx, "cmd-x");
            assert!(copied(cx).contains(words), "{what}: {:?}", copied(cx));
            assert_eq!(bare(&blocks(&ed, cx)), bare(&[text(1, left)]), "{what}: cut");
            press(cx, "cmd-z");
            assert_eq!(bare(&blocks(&ed, cx)), bare(&note), "{what}: undone");
            press(cx, "cmd-shift-z");
            press(cx, "cmd-v");
            assert_eq!(bare(&blocks(&ed, cx)), bare(&note), "{what}: pasted back");
            assert_ids_differ(&blocks(&ed, cx), what);
            press(cx, "cmd-z");
            press(cx, "cmd-z");
            assert_eq!(bare(&blocks(&ed, cx)), bare(&note), "{what}: the paste undone, then the cut");
        }
    }
}

/// Starting or ending on the block itself: it goes whole, and no words are
/// left hidden in it.
#[gpui::test]
fn a_selection_from_or_to_a_block_without_words_takes_it_whole(cx: &mut TestAppContext) {
    let dir = Dir::new();
    let (ed, cx) = open(cx, vec![text(1, "")], &dir.0);
    for (what, b, _) in kinds().into_iter().filter(|(_, b, _)| b.text.is_empty()) {
        let note = vec![text(1, "one"), b.clone(), text(3, "two")];
        for (from, to, left) in [((2, 0), (3, 1), vec![text(1, "one"), text(3, "wo")]), ((1, 1), (2, 0), vec![text(1, "o"), text(3, "two")])] {
            show(&ed, cx, note.clone());
            select(&ed, cx, from, to);
            press(cx, "cmd-x");
            assert_eq!(bare(&blocks(&ed, cx)), bare(&left), "{what}");
            press(cx, "cmd-v");
            assert_eq!(bare(&blocks(&ed, cx)), bare(&note), "{what}: back");
            // Backspace alone hides nothing either.
            show(&ed, cx, note.clone());
            select(&ed, cx, from, to);
            press(cx, "backspace");
            assert_eq!(bare(&blocks(&ed, cx)), bare(&left), "{what}: deleted");
        }
    }
}

/// Partway through a block with others in it: what's past the end stays.
#[gpui::test]
fn what_is_nested_past_the_end_stays_in_the_note(cx: &mut TestAppContext) {
    let dir = Dir::new();
    let quote = |id, s: &str| holding(id, BlockKind::Quote, s, vec![text(id * 10, "inside")]);
    let (ed, cx) = open(cx, vec![text(1, "")], &dir.0);
    show(&ed, cx, vec![quote(1, "first"), text(2, "mid"), quote(3, "last")]);
    select(&ed, cx, (1, 2), (3, 2));
    press(cx, "cmd-x");
    assert_eq!(copied(cx), "rst\nmid\nla", "only what was selected");
    assert_eq!(bare(&blocks(&ed, cx)), bare(&[quote(1, "fi"), quote(3, "st")]));
    // To the end of its words: all of it.
    show(&ed, cx, vec![text(1, "one"), quote(3, "last")]);
    select(&ed, cx, (1, 0), (3, 4));
    press(cx, "cmd-x");
    assert_eq!(bare(&blocks(&ed, cx)), bare(&[text(1, "")]));
    press(cx, "cmd-v");
    assert_eq!(bare(&blocks(&ed, cx)), bare(&[text(1, "one"), quote(3, "last")]));
}

#[gpui::test]
fn pasted_twice_and_in_another_note_they_are_new_blocks_whose_files_open(cx: &mut TestAppContext) {
    let dir = Dir::new();
    std::fs::create_dir_all(dir.0.join("assets/files")).unwrap();
    std::fs::write(dir.0.join("assets/files/plan.pdf"), b"pdf").unwrap();
    let (ed, cx) = open(cx, vec![text(1, "")], &dir.0);
    let assets = crate::persistence::assets_dir();
    for (what, b, _) in kinds() {
        let note = vec![text(1, "one"), b.clone(), text(3, "two")];
        show(&ed, cx, note.clone());
        select(&ed, cx, (1, 0), (3, 3));
        press(cx, "cmd-c");
        assert_eq!(bare(&blocks(&ed, cx)), bare(&note), "Copy changes nothing");
        let mut before = Vec::new();
        ids(&blocks(&ed, cx), &mut before);
        // Another note, twice.
        show(&ed, cx, vec![text(50, "")]);
        select(&ed, cx, (50, 0), (50, 0));
        press(cx, "cmd-v");
        press(cx, "enter");
        press(cx, "cmd-v");
        let now = blocks(&ed, cx);
        assert_eq!(bare(&now), bare(&[note.clone(), note.clone()].concat()), "{what}");
        assert_ids_differ(&now, what);
        let mut after = Vec::new();
        ids(&now, &mut after);
        assert!(after.iter().all(|id| *id != 0 && !before.contains(id)), "{what}: ids of their own");
        for b in &now {
            match &b.kind {
                BlockKind::File { path, .. } => assert!(learning_skills_store::files::path_in(&assets, path).is_some_and(|p| p.is_file()), "the file opens"),
                BlockKind::Audio { src, .. } => assert_eq!(src, "clip.m4a", "the same recording's file"),
                _ => {}
            }
        }
    }
}

#[gpui::test]
fn what_another_app_copied_since_is_pasted_even_the_same_words(cx: &mut TestAppContext) {
    let dir = Dir::new();
    let note = vec![text(1, "one"), file(2), text(3, "two")];
    let (ed, cx) = open(cx, note.clone(), &dir.0);
    select(&ed, cx, (1, 0), (3, 3));
    press(cx, "cmd-c");
    assert_eq!(copied(cx), "one\nThe plan\ntwo");
    for words in ["from elsewhere", "one\nThe plan\ntwo"] {
        cx.write_to_clipboard(ClipboardItem::new_string(words.into()));
        for (vim, keys) in [(false, "cmd-v"), (true, "p")] {
            show(&ed, cx, vec![text(50, "")]);
            ed.update(cx, |ed, cx| ed.set_vim(vim, false, cx));
            select(&ed, cx, (50, 0), (50, 0));
            press(cx, keys);
            let want: Vec<Block> = words.split('\n').map(|l| text(0, l)).collect();
            assert_eq!(bare(&blocks(&ed, cx)), bare(&want), "{keys}");
        }
    }
}

#[gpui::test]
fn vim_keys_take_every_kind_along(cx: &mut TestAppContext) {
    let dir = Dir::new();
    let (ed, cx) = open(cx, vec![text(1, "")], &dir.0);
    ed.update(cx, |ed, cx| ed.set_vim(true, false, cx));
    for (what, b, words) in kinds() {
        let note = vec![text(1, "one"), b, text(3, "two")];
        // By characters, from the start: `d`, then `P` where it was.
        show(&ed, cx, note.clone());
        select(&ed, cx, (1, 0), (1, 0));
        press(cx, "v j j d");
        assert!(copied(cx).contains(words), "{what}: {:?}", copied(cx));
        assert_eq!(bare(&blocks(&ed, cx)), bare(&[text(1, "wo")]), "{what}: cut");
        press(cx, "shift-p");
        assert_eq!(bare(&blocks(&ed, cx)), bare(&note), "{what}: put back");
        assert_ids_differ(&blocks(&ed, cx), what);
        press(cx, "u");
        press(cx, "u");
        assert_eq!(bare(&blocks(&ed, cx)), bare(&note), "{what}: undone");
        // `y`, then ⌘V in another note.
        select(&ed, cx, (1, 0), (1, 0));
        press(cx, "v j j y");
        assert_eq!(bare(&blocks(&ed, cx)), bare(&note), "{what}: `y` changes nothing");
        show(&ed, cx, vec![text(50, "")]);
        select(&ed, cx, (50, 0), (50, 0));
        press(cx, "cmd-v");
        assert_eq!(bare(&blocks(&ed, cx)), bare(&[&note[..2], &[text(3, "t")]].concat()), "{what}: ⌘V after `y`");
        // Lines, and their words for other apps.
        show(&ed, cx, note.clone());
        select(&ed, cx, (1, 0), (1, 0));
        press(cx, "shift-v j d");
        assert!(copied(cx).contains(words), "{what}: {:?}", copied(cx));
        assert_eq!(bare(&blocks(&ed, cx)), bare(&note[2..]), "{what}: lines cut");
        press(cx, "shift-p");
        assert_eq!(bare(&blocks(&ed, cx)), bare(&note), "{what}: lines put back");
        // ⌘C, then `p`.
        select(&ed, cx, (1, 0), (3, 3));
        press(cx, "cmd-c");
        show(&ed, cx, vec![text(50, "")]);
        select(&ed, cx, (50, 0), (50, 0));
        press(cx, "p");
        assert_eq!(bare(&blocks(&ed, cx)), bare(&note), "{what}: `p` after ⌘C");
    }
}

#[gpui::test]
fn a_recording_that_is_not_finished_is_not_cut(cx: &mut TestAppContext) {
    let dir = Dir::new();
    let note = vec![text(1, "one"), block(2, BlockKind::Audio { src: String::new(), duration_s: 0. }, ""), text(3, "two")];
    let (ed, cx) = open(cx, note.clone(), &dir.0);
    cx.write_to_clipboard(ClipboardItem::new_string("copied before".into()));
    select(&ed, cx, (1, 0), (3, 3));
    press(cx, "cmd-x");
    assert_eq!(bare(&blocks(&ed, cx)), bare(&note));
    assert_eq!(copied(cx), "copied before");
}

/// Into a line of words, a list, code and a cell.
#[gpui::test]
fn pasted_among_other_words_nothing_is_lost(cx: &mut TestAppContext) {
    let dir = Dir::new();
    let (ed, cx) = open(cx, vec![text(1, "one"), file(2), text(3, "two")], &dir.0);
    select(&ed, cx, (1, 1), (3, 1));
    press(cx, "cmd-c");
    for kind in [BlockKind::Text, BlockKind::Bullet, BlockKind::Code { lang: None }] {
        show(&ed, cx, vec![Block { depth: 1, ..block(50, kind.clone(), "ab") }]);
        select(&ed, cx, (50, 1), (50, 1));
        press(cx, "cmd-v");
        let deep = |b: Block| Block { depth: 1, ..b };
        assert_eq!(bare(&blocks(&ed, cx)), bare(&[deep(block(50, kind.clone(), "ane")), deep(file(2)), deep(text(3, "tb"))]), "{kind:?}");
    }
    // Words alone go into code as they are.
    show(&ed, cx, vec![text(1, "one"), text(2, "two"), block(3, BlockKind::Code { lang: None }, "ab")]);
    select(&ed, cx, (1, 0), (2, 3));
    press(cx, "cmd-c");
    select(&ed, cx, (3, 1), (3, 1));
    press(cx, "cmd-v");
    assert_eq!(blocks(&ed, cx)[2].text.text, "aone\ntwob");
}

/// Every Vim key that deletes text deletes nothing over one, and says so.
#[gpui::test]
fn vim_keys_do_not_delete_a_recording_that_is_not_finished(cx: &mut TestAppContext) {
    let dir = Dir::new();
    let note = vec![text(1, "one"), block(2, BlockKind::Audio { src: String::new(), duration_s: 0. }, ""), text(3, "two")];
    let (ed, cx) = open(cx, note.clone(), &dir.0);
    ed.update(cx, |ed, cx| ed.set_vim(true, false, cx));
    for keys in [
        "v j j d", "v j j x", "v j j c", "v j j s", "v j j p", "v j j shift-p", "v j j shift-d", "v j j shift-x", "v j j shift-c", "v j j shift-s",
        "shift-v j d", "shift-v j x", "shift-v j c", "shift-v j s", "shift-v j p", "d j", "c j", "2 d d", "2 c c", "2 shift-s", "d shift-g",
    ] {
        show(&ed, cx, note.clone());
        cx.write_to_clipboard(ClipboardItem::new_string("copied before".into()));
        ed.update(cx, |ed, _| ed.notice = None);
        select(&ed, cx, (1, 0), (1, 0));
        press(cx, keys);
        assert_eq!(bare(&blocks(&ed, cx)), bare(&note), "{keys}: nothing deleted");
        assert_eq!(copied(cx), "copied before", "{keys}");
        let (said, insert) = ed.read_with(cx, |ed, _| (ed.notice.clone(), ed.vim.mode == learning_skills_core::editor::vim::Mode::Insert));
        assert_eq!(said.as_deref(), Some(super::kept::UNFINISHED), "{keys}");
        assert!(!insert, "{keys}: still in Normal");
        // Nothing half done: the next key works as ever.
        press(cx, "x");
        assert_eq!(blocks(&ed, cx)[0].text.text, "ne", "{keys}: then `x`");
    }
}

/// A selection from "one" to "two", over a recording with this file.
fn around_a_recording(src: &str) -> Vec<Block> {
    vec![text(1, "one"), block(2, BlockKind::Audio { src: src.into(), duration_s: 3. }, ""), text(3, "two")]
}

/// Every key that deletes or replaces a selection, typing, an accent and a
/// paste change nothing over a recording that isn't finished; the
/// selection stays, and it says so.
#[gpui::test]
fn no_key_replaces_a_recording_that_is_not_finished(cx: &mut TestAppContext) {
    use gpui::EntityInputHandler;
    let dir = Dir::new();
    let note = around_a_recording("");
    let (ed, cx) = open(cx, note.clone(), &dir.0);
    let keys = ["backspace", "delete", "alt-backspace", "alt-delete", "cmd-backspace", "ctrl-k", "enter", "shift-enter", "cmd-v", "cmd-shift-v"];
    let typed = ["x", "/", " ", "[["];
    for (from, to) in [((1, 1), (3, 1)), ((3, 1), (1, 1)), ((1, 3), (2, 0)), ((2, 0), (3, 0))] {
        for what in keys.iter().chain(&typed).chain(&["\u{b4}"]).copied() {
            show(&ed, cx, note.clone());
            cx.write_to_clipboard(ClipboardItem::new_string("copied before".into()));
            ed.update(cx, |ed, _| ed.notice = None);
            select(&ed, cx, from, to);
            let sel = ed.read_with(cx, |ed, _| ed.core.sel);
            if keys.contains(&what) {
                press(cx, what);
            } else if typed.contains(&what) {
                cx.simulate_input(what);
                cx.run_until_parked();
            } else {
                ed.update_in(cx, |ed, window, cx| ed.replace_and_mark_text_in_range(None, what, None, window, cx));
            }
            assert_eq!(blocks(&ed, cx), note, "{what} {from:?}");
            ed.read_with(cx, |ed, _| {
                assert_eq!(ed.core.sel, sel, "{what}: still selected");
                assert!(!ed.core.can_undo(), "{what}: nothing to undo");
                assert!(ed.slash.is_none() && ed.wiki.is_none() && ed.marked.is_none(), "{what}: nothing opened");
                assert_eq!(ed.notice.as_deref(), Some(super::kept::UNFINISHED), "{what}");
            });
        }
    }
}

/// Blocks copied here, and a link to a note, are pastes too.
#[gpui::test]
fn no_paste_of_blocks_replaces_a_recording_that_is_not_finished(cx: &mut TestAppContext) {
    let dir = Dir::new();
    let note = around_a_recording("");
    let (ed, cx) = open(cx, vec![text(1, "one"), file(2), text(3, "two")], &dir.0);
    select(&ed, cx, (1, 1), (3, 1));
    press(cx, "cmd-c");
    for link in [false, true] {
        if link {
            cx.write_to_clipboard(ClipboardItem::new_string("[[Plan]]".into()));
        }
        show(&ed, cx, note.clone());
        select(&ed, cx, (1, 1), (3, 1));
        press(cx, "cmd-v");
        assert_eq!(blocks(&ed, cx), note, "link {link}");
    }
}

/// Dictated words are never lost: they go in at the caret, and the
/// recording stays.
#[gpui::test]
fn dictated_words_do_not_replace_a_recording_that_is_not_finished(cx: &mut TestAppContext) {
    let dir = Dir::new();
    let (ed, cx) = open(cx, around_a_recording(""), &dir.0);
    select(&ed, cx, (1, 0), (3, 3));
    assert!(ed.update(cx, |ed, cx| ed.insert_dictated("three", cx)));
    let after = blocks(&ed, cx);
    assert_eq!(after.iter().map(|b| b.text.text.as_str()).collect::<Vec<_>>(), ["one", "", "two three"]);
    assert!(after[1].kind.is_recording());
    // The caret on the recording: into a paragraph below it.
    show(&ed, cx, around_a_recording(""));
    select(&ed, cx, (1, 0), (2, 0));
    ed.update(cx, |ed, cx| ed.insert_dictated("three", cx));
    assert_eq!(blocks(&ed, cx).iter().map(|b| b.text.text.as_str()).collect::<Vec<_>>(), ["one", "", "three", "two"]);
    // Over a finished one they replace the selection, as typing does.
    show(&ed, cx, around_a_recording("a.m4a"));
    select(&ed, cx, (1, 0), (3, 3));
    ed.update(cx, |ed, cx| ed.insert_dictated("three", cx));
    assert_eq!(blocks(&ed, cx).len(), 1);
}

/// A finished recording goes with the selection, as ever, and ⌘Z brings
/// it back.
#[gpui::test]
fn a_finished_recording_is_still_deleted_and_undone(cx: &mut TestAppContext) {
    let dir = Dir::new();
    let note = around_a_recording("a.m4a");
    let (ed, cx) = open(cx, note.clone(), &dir.0);
    for what in ["backspace", "delete", "enter", "cmd-v", "x"] {
        show(&ed, cx, note.clone());
        cx.write_to_clipboard(ClipboardItem::new_string("new".into()));
        ed.update(cx, |ed, _| ed.notice = None);
        select(&ed, cx, (1, 1), (3, 1));
        if what == "x" {
            cx.simulate_input("x");
            cx.run_until_parked();
        } else {
            press(cx, what);
        }
        assert!(blocks(&ed, cx).iter().all(|b| !matches!(b.kind, BlockKind::Audio { .. })), "{what}");
        assert_eq!(ed.read_with(cx, |ed, _| ed.notice.clone()), None, "{what}");
        press(cx, "cmd-z");
        assert_eq!(blocks(&ed, cx), note, "{what}: back");
    }
}
