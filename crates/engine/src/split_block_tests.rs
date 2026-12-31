//! Return on the phone, as on the Mac (ios-rich-kinds.md): `split_block`
//! runs core's `split` on the stored note, one change, ids kept. Mirrors
//! core's `list_return_tests.rs`.

use super::*;
use crate::blocks_tests::engine;
use learning_skills_core::{BlockId, BlockKind};

const TODO: BlockKind = BlockKind::Todo { done: false };
const DONE: BlockKind = BlockKind::Todo { done: true };

fn block(id: u64, kind: BlockKind, text: &str, depth: u8) -> Block {
    let mut b = Block::new(BlockId(id), kind);
    b.text = RichText::plain(text);
    b.depth = depth;
    b
}

/// A note holding `bs` as stored; its uid.
fn note_of(e: &Engine, bs: Vec<Block>) -> String {
    let uid = e.create_note(None, "SYNC TEST split".into()).unwrap();
    e.with(|s| {
        let id = s.id(&uid)?;
        s.lib.get_mut(id).unwrap().blocks = bs;
        s.lib.mark_dirty(id);
        s.save()
    })
    .unwrap();
    uid
}

fn stored(e: &Engine, uid: &str) -> Vec<Block> {
    e.with(|s| Ok(s.lib.get(s.id(uid)?).unwrap().blocks.clone())).unwrap()
}

fn shape(bs: &[Block]) -> Vec<(BlockKind, u8, String)> {
    bs.iter().map(|b| (b.kind.clone(), b.depth, b.text.text.clone())).collect()
}

/// A short list: a paragraph, then `kind` at `depth` holding `text` (id 101).
fn list(e: &Engine, kind: &BlockKind, depth: u8, text: &str) -> String {
    let mut bs = vec![block(100, BlockKind::Text, "SYNC TEST above", 0)];
    for d in 0..depth {
        bs.push(block(90 + d as u64, kind.clone(), "SYNC TEST parent", d));
    }
    bs.push(block(101, kind.clone(), text, depth));
    note_of(e, bs)
}

fn body_changes(e: &Engine) -> i64 {
    e.with(|s| Ok(s.conn.query_row("SELECT count(*) FROM pending_changes WHERE kind = 'body' AND sent = 0", [], |r| r.get(0))?)).unwrap()
}

/// Return at the end of a list item, at every depth: a new empty item of
/// the same kind and depth after it, with a fresh id, the caret in it;
/// every other block keeps its id; one change.
#[test]
fn return_at_the_end_of_an_item_goes_on_at_its_depth() {
    let e = engine("split-end");
    // Paired, so edits are recorded for sync.
    e.with(|s| Ok(learning_skills_store::log::enable_sync(&s.conn, Some("lib-own"))?)).unwrap();
    for kind in [BlockKind::Bullet, BlockKind::Ordered, TODO] {
        for depth in 0..3u8 {
            let uid = list(&e, &kind, depth, "SYNC TEST item");
            e.with(|s| Ok(s.conn.execute("UPDATE pending_changes SET sent = 1, pushed = 1", []).map(drop)?)).unwrap();
            let before = stored(&e, &uid);
            let done = e.split_block(uid.clone(), 101, 14, 14).unwrap();
            let after = stored(&e, &uid);
            assert_eq!(after.len(), before.len() + 1);
            let new = after.last().unwrap();
            assert_eq!((new.kind.clone(), new.depth, new.text.text.as_str()), (kind.clone(), depth, ""), "{kind:?} at {depth}");
            assert!(before.iter().all(|b| b.id != new.id), "a fresh id");
            assert!(new.id.0 > 0 && new.id.0 < 1 << 63);
            assert_eq!(&after[..before.len()], &before[..], "the others as stored, ids kept");
            assert_eq!((done.caret_block, done.caret), (new.id.0, 0));
            assert_eq!(done.changed.first(), Some(&new.id.0), "the caret's block first");
            assert_eq!(body_changes(&e), 1, "one change");
        }
    }
}

/// In the middle: two items of the same kind and depth; the first half
/// keeps the id; the caret at the start of the second.
#[test]
fn return_in_the_middle_splits_at_the_same_depth() {
    let e = engine("split-middle");
    for kind in [BlockKind::Bullet, BlockKind::Ordered, TODO, BlockKind::Text] {
        let uid = list(&e, &kind, 1, "abcd");
        let done = e.split_block(uid.clone(), 101, 2, 2).unwrap();
        let after = stored(&e, &uid);
        assert_eq!(shape(&after)[2..], [(kind.clone(), 1, "ab".into()), (kind.clone(), 1, "cd".into())], "{kind:?}");
        assert_eq!(after[2].id, BlockId(101));
        assert_eq!((done.caret_block, done.caret), (after[3].id.0, 0));
        assert_eq!(done.changed, vec![after[3].id.0, 101], "the new one, then the first half");
    }
}

/// A ticked to-do: Return at its end makes an unticked item.
#[test]
fn return_at_the_end_of_a_ticked_todo_makes_an_unticked_one() {
    let e = engine("split-todo");
    let uid = list(&e, &DONE, 0, "SYNC TEST done");
    e.split_block(uid.clone(), 101, 14, 14).unwrap();
    assert_eq!(shape(&stored(&e, &uid))[1..], [(DONE, 0, "SYNC TEST done".into()), (TODO, 0, String::new())]);
}

/// An empty nested item moves up a level, keeping its kind and id; at the
/// top it leaves the list as a paragraph. No new block.
#[test]
fn return_on_an_empty_item_moves_it_up_then_out() {
    let e = engine("split-empty");
    for kind in [BlockKind::Bullet, BlockKind::Ordered, TODO] {
        let uid = list(&e, &kind, 2, "");
        let n = stored(&e, &uid).len();
        let done = e.split_block(uid.clone(), 101, 0, 0).unwrap();
        assert_eq!(shape(&stored(&e, &uid))[n - 1], (kind.clone(), 1, String::new()), "{kind:?}: up one");
        assert_eq!(stored(&e, &uid).len(), n, "no new block");
        assert_eq!((done.caret_block, done.caret, done.changed.clone()), (101, 0, vec![101]));
        e.split_block(uid.clone(), 101, 0, 0).unwrap();
        assert_eq!(shape(&stored(&e, &uid))[n - 1], (kind.clone(), 0, String::new()), "{kind:?}: to the top");
        e.split_block(uid.clone(), 101, 0, 0).unwrap();
        assert_eq!(shape(&stored(&e, &uid))[n - 1], (BlockKind::Text, 0, String::new()), "{kind:?}: out of the list");
        assert_eq!(stored(&e, &uid)[n - 1].id, BlockId(101));
    }
}

/// A heading or a quote goes on as a plain paragraph.
#[test]
fn a_heading_or_quote_goes_on_as_a_paragraph() {
    let e = engine("split-heading");
    for kind in [BlockKind::Heading { level: 2 }, BlockKind::Quote] {
        let uid = list(&e, &kind, 0, "SYNC TEST title");
        e.split_block(uid.clone(), 101, 15, 15).unwrap();
        let after = stored(&e, &uid);
        assert_eq!(shape(&after)[1..], [(kind.clone(), 0, "SYNC TEST title".into()), (BlockKind::Text, 0, String::new())], "{kind:?}");
    }
}

/// A selection is replaced first, in the same change; UTF-16 units, as
/// the phone's field counts them; a range past the text is clamped.
#[test]
fn a_selection_is_replaced_and_offsets_are_utf16() {
    let e = engine("split-sel");
    let uid = list(&e, &BlockKind::Bullet, 0, "abcdef");
    e.split_block(uid.clone(), 101, 3, 1).unwrap();
    assert_eq!(shape(&stored(&e, &uid))[1..].iter().map(|s| s.2.clone()).collect::<Vec<_>>(), ["a", "def"]);
    // "é😀x": é is 1 unit, 😀 is 2.
    let uid = list(&e, &BlockKind::Bullet, 0, "é😀x");
    let done = e.split_block(uid.clone(), 101, 3, 3).unwrap();
    assert_eq!(shape(&stored(&e, &uid))[1..].iter().map(|s| s.2.clone()).collect::<Vec<_>>(), ["é😀", "x"]);
    assert_eq!(done.caret, 0);
    let uid = list(&e, &BlockKind::Bullet, 0, "abc");
    e.split_block(uid.clone(), 101, 99, 120).unwrap();
    assert_eq!(shape(&stored(&e, &uid))[1..].iter().map(|s| s.2.clone()).collect::<Vec<_>>(), ["abc", ""]);
}

/// Code: Return is a new line in the block (the Mac's rule); a divider
/// gets a paragraph after it; a block that can't be edited as text
/// (columns, a picture, a table) is refused; a gone block is NotFound.
#[test]
fn code_gets_a_new_line_and_fixed_or_gone_blocks_are_refused() {
    let e = engine("split-code");
    let uid = list(&e, &BlockKind::Code { lang: None }, 0, "let a = 1;");
    let done = e.split_block(uid.clone(), 101, 10, 10).unwrap();
    let after = stored(&e, &uid);
    assert_eq!((after.len(), after[1].text.text.as_str()), (2, "let a = 1;\n"));
    assert_eq!((done.caret_block, done.caret), (101, 11));
    // The caret in UTF-16 units: after "😀\n" is 3 (5 bytes).
    let uid = list(&e, &BlockKind::Code { lang: None }, 0, "😀");
    assert_eq!(e.split_block(uid, 101, 2, 2).unwrap().caret, 3);
    let uid = note_of(&e, vec![block(100, BlockKind::Text, "SYNC TEST above", 0), block(101, BlockKind::Divider, "", 0)]);
    let done = e.split_block(uid.clone(), 101, 0, 0).unwrap();
    assert_eq!(shape(&stored(&e, &uid))[1..], [(BlockKind::Divider, 0, String::new()), (BlockKind::Text, 0, String::new())]);
    assert_eq!(done.changed, vec![done.caret_block]);
    let uid = note_of(&e, vec![block(100, BlockKind::Text, "SYNC TEST above", 0), block(101, BlockKind::Columns, "", 0)]);
    let before = stored(&e, &uid);
    assert!(matches!(e.split_block(uid.clone(), 101, 0, 0), Err(EngineError::NotEditable { .. })), "refused");
    assert_eq!(stored(&e, &uid), before, "nothing changed");
    assert!(matches!(e.split_block(uid.clone(), 999, 0, 0), Err(EngineError::NotFound)));
    let gone = "no-such-note".to_string();
    assert!(e.split_block(gone, 101, 0, 0).is_err());
}


/// Return at the start of a block with words (2026-12-23): an empty item
/// opens above, and a ticked to-do's words keep their block, its id, kind
/// and tick; the caret stays at their start.
#[test]
fn return_at_the_start_of_a_ticked_todo_keeps_the_tick_with_its_words() {
    let e = engine("split-todo-start");
    let uid = list(&e, &DONE, 1, "SYNC TEST done");
    let done = e.split_block(uid.clone(), 101, 0, 0).unwrap();
    let after = stored(&e, &uid);
    let i = after.iter().position(|b| b.id == BlockId(101)).unwrap();
    assert_eq!(shape(&after)[i], (DONE, 1, "SYNC TEST done".into()), "the words keep the tick and id");
    assert_eq!(shape(&after)[i - 1], (TODO, 1, String::new()), "the empty one above, unticked");
    assert_eq!((done.caret_block, done.caret), (101, 0));
    assert_eq!(done.changed, vec![101, after[i - 1].id.0], "the kept block, where the caret is, then the new one");
}

/// A block link (`[[note#^anchor]]`) to a block Return was pressed at the
/// start of still finds its words: the anchor stays with them.
#[test]
fn a_block_link_still_finds_the_words() {
    let e = engine("split-link");
    let mut linked = block(101, BlockKind::Bullet, "SYNC TEST linked words", 0);
    linked.anchor = Some("synctest".into());
    let uid = note_of(&e, vec![block(100, BlockKind::Text, "SYNC TEST above", 0), linked]);
    e.split_block(uid.clone(), 101, 0, 0).unwrap();
    let after = stored(&e, &uid);
    let found = after.iter().find(|b| b.anchor.as_deref() == Some("synctest")).unwrap();
    assert_eq!((found.id, found.text.text.as_str()), (BlockId(101), "SYNC TEST linked words"));
    assert_eq!(after.iter().filter(|b| b.anchor.is_some()).count(), 1, "the new block has none");
}

/// Return at the start on the phone while the Mac edits the same words:
/// the Mac's edit lands in the words' block, with no clash (before, the
/// words moved to a new block and the edit met the emptied one).
#[test]
fn a_synced_edit_to_the_words_merges_into_them_without_a_clash() {
    let (phone, mac, pt, uid) = crate::blocks_tests::pair();
    let b2 = crate::blocks_tests::ids(&phone, &uid)[1];
    phone.split_block(uid.clone(), b2, 0, 0).unwrap();
    mac.edit(&uid, 1, "p2 from the Mac");
    mac.sync();
    let r = phone.sync_via(&pt, true, 800).unwrap();
    assert_eq!(r.conflicts, 0);
    mac.sync();
    let after = stored(&phone, &uid);
    let words = after.iter().find(|b| b.id.0 == b2).unwrap();
    assert_eq!(words.text.text, "p2 from the Mac", "in the words' block");
    assert_eq!(crate::blocks_tests::texts(&phone, &uid), ["p1", "", "p2 from the Mac", "p3", "p4", "p5", "p6"]);
    assert_eq!(mac.texts(&uid), crate::blocks_tests::texts(&phone, &uid), "the same on both");
    assert!(crate::blocks_tests::texts(&phone, &uid).iter().all(|t| !t.contains("also edited")));
}

/// Return next to a space (iphone-app's finding, 2026-12-24): both halves
/// open for editing, and Backspace at the second half's start joins them
/// back into the words as typed. Today the join is refused: just before
/// the space, NotEditable ("Edit this on the Mac"); just after it,
/// `Nothing`. By reading: `editable()` needs own_markdown to read back
/// the same, and Markdown trims a block's leading or trailing space.
#[test]
fn return_next_to_a_space_leaves_both_halves_editable() {
    let e = engine("split-space");
    let words = "SYNC TEST one two";
    for (at, why) in [(13usize, "before the space"), (14, "after the space")] {
        let uid = list(&e, &BlockKind::Text, 0, words);
        let done = e.split_block(uid.clone(), 101, at as u32, at as u32).unwrap();
        let open: Vec<bool> = [101, done.caret_block].iter().map(|&id| e.open_block_edit(uid.clone(), id).is_ok()).collect();
        let joined = e.backspace_at_start(uid.clone(), done.caret_block, false);
        assert_eq!(open, [true, true], "{why}: a half isn't editable");
        assert!(matches!(joined, Ok(BackspaceDone::Joined { into: 101 })), "{why}: not joined: {joined:?}");
        assert_eq!(shape(&stored(&e, &uid))[1..], [(BlockKind::Text, 0, words.to_string())], "{why}");
    }
}

/// A block that ends in a space splits at its end and joins back, space
/// kept: a step that keeps the runs never goes through Markdown, so the
/// space Markdown would trim doesn't stop it.
#[test]
fn a_block_ending_in_a_space_splits_and_joins_back_space_kept() {
    let e = engine("split-trailing");
    let uid = list(&e, &BlockKind::Text, 0, "a b ");
    let done = e.split_block(uid.clone(), 101, 4, 4).unwrap();
    assert_ne!(done.caret_block, 101, "a new block after it");
    let joined = e.backspace_at_start(uid.clone(), done.caret_block, false);
    assert!(matches!(joined, Ok(BackspaceDone::Joined { into: 101 })), "not joined: {joined:?}");
    assert_eq!(shape(&stored(&e, &uid))[1..], [(BlockKind::Text, 0, "a b ".to_string())]);
}

/// Still refused: Backspace into a block above that's underlined (the
/// Mac's mark, which runs can't hold). Nothing is joined or stored.
#[test]
fn backspace_into_an_underlined_block_above_is_still_refused() {
    let e = engine("split-underline");
    let mut above = block(100, BlockKind::Text, "SYNC TEST above", 0);
    above.text.runs[0].marks.underline = true;
    let uid = note_of(&e, vec![above, block(101, BlockKind::Text, "SYNC TEST below", 0)]);
    let before = stored(&e, &uid);
    let done = e.backspace_at_start(uid.clone(), 101, false);
    assert!(matches!(done, Ok(BackspaceDone::Nothing) | Err(EngineError::NotEditable { .. })), "{done:?}");
    assert!(e.join_with_previous(uid.clone(), 101).is_err(), "join_with_previous too");
    assert_eq!(stored(&e, &uid), before, "nothing stored");
}

/// Still refused: a rewrite from Markdown of a block that starts with a
/// space, since the Markdown would drop the space.
#[test]
fn a_markdown_rewrite_of_a_block_starting_with_a_space_is_still_refused() {
    let e = engine("split-md");
    let uid = list(&e, &BlockKind::Text, 0, " two");
    let before = stored(&e, &uid);
    let done = e.set_block_markdown(uid.clone(), 101, "two, typed".into(), None);
    assert!(matches!(done, Err(EngineError::NotEditable { .. })), "{done:?}");
    assert_eq!(stored(&e, &uid), before, "nothing stored");
}

/// A kind change on the half that starts with a space works, runs kept.
#[test]
fn a_kind_change_on_a_half_starting_with_a_space_keeps_its_runs() {
    let e = engine("split-kind");
    let uid = list(&e, &BlockKind::Text, 0, "SYNC TEST one two");
    let done = e.split_block(uid.clone(), 101, 13, 13).unwrap();
    let half = done.caret_block;
    let runs = stored(&e, &uid).iter().find(|b| b.id.0 == half).unwrap().text.clone();
    assert_eq!(runs.text, " two");
    e.set_block_kind(uid.clone(), half, BlockKindChoice::Bullet).unwrap();
    let now = stored(&e, &uid).into_iter().find(|b| b.id.0 == half).unwrap();
    assert_eq!(now.kind, BlockKind::Bullet);
    assert_eq!(now.text, runs, "runs kept, the space too");
}

/// A paste's lines typed one by one through the phone's calls: Return,
/// open, type, save.
fn typed_one_by_one(e: &Engine, uid: &str, id: u64, at: (u32, u32), lines: &[&str]) -> SplitDone {
    let mut done = e.split_block(uid.into(), id, at.0, at.1).unwrap();
    for (n, line) in lines.iter().enumerate() {
        if !line.is_empty() {
            let mut edit = e.open_block_edit(uid.into(), done.caret_block).unwrap();
            edit.select(done.caret, done.caret);
            edit.replace(done.caret, done.caret, line);
            edit.after_typing();
            e.save_block_edit(&mut edit).unwrap();
            done.caret = edit.caret().1;
        }
        if n + 1 < lines.len() {
            done = e.split_block(uid.into(), done.caret_block, done.caret, done.caret).unwrap();
        }
    }
    done
}

fn owned(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|l| l.to_string()).collect()
}

/// Every kind of line, in one step and one by one: the same note, the
/// caret at the same place in it.
#[test]
fn a_pastes_lines_are_the_lines_typed_one_by_one() {
    let lines = [
        "one", "", "two 😀 ends in spaces  ", "- a dash", "- ", "## ", "a **bold", "bold**", "**all bold**", "`code` in it", "see [x](https://example.com)",
        "[[SYNC TEST split]]", "[ ] ", "> ", "1. ", "", "", "---", "عربي", "last",
    ];
    for (n, kind) in [BlockKind::Text, BlockKind::Bullet, BlockKind::Ordered, TODO, DONE, BlockKind::Quote, BlockKind::Heading { level: 2 }].iter().enumerate() {
        let list_kind = matches!(kind, BlockKind::Bullet | BlockKind::Ordered | BlockKind::Todo { .. });
        for depth in 0..=(if list_kind { 2 } else { 0 }) {
            for at in [(0, 0), (3, 3), (2, 6), (9, 9)] {
                let (a, b) = (engine(&format!("lines-a-{n}-{depth}-{}", at.0)), engine(&format!("lines-b-{n}-{depth}-{}", at.0)));
                let (ua, ub) = (list(&a, kind, depth, "some text"), list(&b, kind, depth, "some text"));
                let one = a.paste_lines(ua.clone(), 101, at.0, at.1, owned(&lines)).unwrap();
                let each = typed_one_by_one(&b, &ub, 101, at, &lines);
                let (sa, sb) = (stored(&a, &ua), stored(&b, &ub));
                let whole = |bs: &[Block]| bs.iter().map(|b| (b.kind.clone(), b.depth, b.text.clone())).collect::<Vec<_>>();
                assert_eq!(whole(&sa), whole(&sb), "{kind:?} at depth {depth}, {at:?}");
                let place = |bs: &[Block], d: &SplitDone| (bs.iter().position(|b| b.id.0 == d.caret_block), d.caret);
                assert_eq!(place(&sa, &one), place(&sb, &each), "the caret, {kind:?} at depth {depth}, {at:?}");
                assert_eq!(one.changed[0], one.caret_block);
                let ids: std::collections::HashSet<_> = sa.iter().map(|b| b.id).collect();
                assert_eq!(ids.len(), sa.len(), "an id twice");
            }
        }
    }
}

/// A pasted code block is one, its empty lines and markers as they are,
/// closed by its fence; what follows it is text again. (The phone lost
/// every line after the opening fence.)
#[test]
fn a_pasted_code_block_keeps_its_lines_and_ends_at_its_fence() {
    let e = engine("lines-code");
    let uid = list(&e, &BlockKind::Text, 0, "some text");
    let done = e.paste_lines(uid.clone(), 101, 9, 9, owned(&["```rust", "let a = 1;", "", "- not a list", "```", "after", "end"])).unwrap();
    let bs = stored(&e, &uid);
    let code = BlockKind::Code { lang: Some("rust".into()) };
    assert_eq!(
        shape(&bs)[1..],
        [
            (BlockKind::Text, 0, "some text".into()),
            (code, 0, "let a = 1;\n\n- not a list".into()),
            (BlockKind::Text, 0, "after".into()),
            (BlockKind::Text, 0, "end".into()),
        ]
    );
    assert_eq!((done.caret_block, done.caret), (bs[4].id.0, 3));
    // Its fence last, and none at all: the caret after it, and in it.
    let uid = list(&e, &BlockKind::Text, 0, "");
    let done = e.paste_lines(uid.clone(), 101, 0, 0, owned(&["```", "x", "```"])).unwrap();
    let bs = stored(&e, &uid);
    assert_eq!((bs[bs.len() - 2].text.text.as_str(), bs.last().unwrap().id.0), ("x", done.caret_block));
    let uid = list(&e, &BlockKind::Text, 0, "a");
    let done = e.paste_lines(uid.clone(), 101, 1, 1, owned(&["```", "x", "y"])).unwrap();
    let bs = stored(&e, &uid);
    assert_eq!((bs.last().unwrap().text.text.as_str(), done.caret_block, done.caret), ("x\ny", bs.last().unwrap().id.0, 3));
}

/// A fence pasted beside words: they're parted, the code between them.
/// Its own lines stay as they are (`__name__` isn't bold).
#[test]
fn code_pasted_beside_words_gets_its_own_block() {
    let e = engine("lines-code-beside");
    let texts = |uid: &str| shape(&stored(&e, uid)[1..]).into_iter().map(|(k, _, t)| (matches!(k, BlockKind::Code { .. }), t)).collect::<Vec<_>>();
    let line = |code, t: &str| (code, t.to_string());
    // "before |after": "one" is typed by the field, the rest is here.
    let uid = list(&e, &BlockKind::Text, 0, "before oneafter");
    let done = e.paste_lines(uid.clone(), 101, 10, 10, owned(&["```", "x = __name__", "", "    ```", "```", "two"])).unwrap();
    assert_eq!(texts(&uid), [line(false, "before one"), line(true, "x = __name__\n\n    ```"), line(false, "twoafter")]);
    assert_eq!((done.caret_block, done.caret), (stored(&e, &uid).last().unwrap().id.0, 3));
    // Never closed: the words after the caret stay below the code.
    let uid = list(&e, &BlockKind::Text, 0, "before after");
    e.paste_lines(uid.clone(), 101, 7, 7, owned(&["```", "x"])).unwrap();
    assert_eq!(texts(&uid), [line(false, "before "), line(true, "x"), line(false, "after")]);
    // At the end of "see:", prose after the closing fence.
    let uid = list(&e, &BlockKind::Text, 0, "see:");
    e.paste_lines(uid.clone(), 101, 4, 4, owned(&["```rust", "code", "````", "more words"])).unwrap();
    assert_eq!(texts(&uid), [line(false, "see:"), line(true, "code"), line(false, "more words")]);
    // Before all the words: no empty block above it.
    let uid = list(&e, &BlockKind::Text, 0, "hello");
    e.paste_lines(uid.clone(), 101, 0, 0, owned(&["```", "x", "```", ""])).unwrap();
    assert_eq!(texts(&uid), [line(true, "x"), line(false, "hello")]);
    // Two blocks.
    let uid = list(&e, &BlockKind::Text, 0, "a");
    e.paste_lines(uid.clone(), 101, 1, 1, owned(&["```", "one", "```", "between", "```", "two", "```", "b"])).unwrap();
    assert_eq!(texts(&uid), [line(false, "a"), line(true, "one"), line(false, "between"), line(true, "two"), line(false, "b")]);
}

/// A Return at the end of a table's row makes the table: an empty
/// paragraph below only when the row was the last block.
#[test]
fn return_on_a_tables_row_adds_a_paragraph_only_at_the_end() {
    let e = engine("split-pipe-row");
    for (below, want) in [(true, 2), (false, 2)] {
        let mut bs = vec![block(101, BlockKind::Text, "| a | b |", 0)];
        if below {
            bs.push(block(102, BlockKind::Text, "below", 0));
        }
        let uid = note_of(&e, bs);
        e.split_block(uid.clone(), 101, 9, 9).unwrap();
        let after = stored(&e, &uid);
        assert!(matches!(after[0].kind, BlockKind::Table(_)));
        assert_eq!(after.len(), want, "a block below: {below}");
        assert_eq!(after[1].text.text, if below { "below" } else { "" });
    }
}

/// Code and rows pasted into an item with nested items: every line stays
/// together, above them, as Return's lines do.
#[test]
fn a_paste_into_a_parent_item_stays_together() {
    let e = engine("lines-parent");
    for lines in [vec!["```", "code", "```", "more words"], vec!["| a | b |", "more words"]] {
        let uid = note_of(&e, vec![block(101, BlockKind::Bullet, "see:", 0), block(102, BlockKind::Bullet, "child", 1)]);
        e.paste_lines(uid.clone(), 101, 4, 4, owned(&lines)).unwrap();
        let texts: Vec<_> = stored(&e, &uid).iter().map(|b| b.text.text.clone()).collect();
        assert_eq!(texts, ["see:", if lines.len() == 4 { "code" } else { "| a | b |" }, "more words", "child"]);
    }
}

/// A fence that says more than its language keeps the words, and its code
/// and the prose after it stay what they are.
#[test]
fn a_fence_with_more_words_keeps_them_above_its_code() {
    let e = engine("lines-fence-more");
    let uid = list(&e, &BlockKind::Text, 0, "a");
    e.paste_lines(uid.clone(), 101, 1, 1, owned(&["```rust ignore", "x = __name__", "```", "prose", "more"])).unwrap();
    let bs = shape(&stored(&e, &uid)[1..]);
    assert_eq!(bs.iter().map(|b| b.2.as_str()).collect::<Vec<_>>(), ["a", "```rust ignore", "x = __name__", "prose", "more"]);
    assert_eq!(bs[2].0, BlockKind::Code { lang: Some("rust".into()) });
}

/// Thousands of lines don't take the square of their number.
#[test]
fn five_thousand_lines_stay_quick() {
    let e = engine("lines-many");
    let uid = list(&e, &BlockKind::Text, 0, "some text");
    let t = std::time::Instant::now();
    e.paste_lines(uid.clone(), 101, 9, 9, (0..5000).map(|i| format!("line {i}")).collect()).unwrap();
    assert_eq!(stored(&e, &uid).len(), 5002);
    println!("5,000 lines: {:?}", t.elapsed());
}

/// A table's rows stay the text they are: every one, in its place.
#[test]
fn a_pasted_tables_rows_stay_text() {
    let e = engine("lines-table");
    let uid = list(&e, &BlockKind::Text, 0, "some text");
    let rows = ["intro", "| a | b |", "| --- | --- |", "| 1 | 2 |", "outro"];
    let done = e.paste_lines(uid.clone(), 101, 9, 9, owned(&rows)).unwrap();
    let bs = stored(&e, &uid);
    assert_eq!(bs[2..].iter().map(|b| b.text.text.as_str()).collect::<Vec<_>>(), rows);
    assert!(bs[2..].iter().all(|b| b.kind == BlockKind::Text));
    assert_eq!(done.caret_block, bs.last().unwrap().id.0);
    // The first line of the paste, which the field already holds, too.
    let uid = list(&e, &BlockKind::Text, 0, "| a | b |");
    e.paste_lines(uid.clone(), 101, 9, 9, owned(&["end"])).unwrap();
    assert_eq!(stored(&e, &uid)[1..].iter().map(|b| b.text.text.as_str()).collect::<Vec<_>>(), ["| a | b |", "end"]);
}

/// One change for sync, however many lines; refused at any line, none,
/// and nothing touched.
#[test]
fn a_paste_is_one_change_or_none() {
    let e = engine("lines-one-change");
    e.with(|s| Ok(learning_skills_store::log::enable_sync(&s.conn, Some("lib-own"))?)).unwrap();
    let uid = list(&e, &BlockKind::Text, 0, "some text");
    e.with(|s| Ok(s.conn.execute("UPDATE pending_changes SET sent = 1, pushed = 1", []).map(drop)?)).unwrap();
    let before = stored(&e, &uid);
    assert!(matches!(e.paste_lines(uid.clone(), 999, 0, 0, owned(&["a"])), Err(EngineError::NotFound)));
    let huge = "x".repeat(17 * 1024 * 1024);
    assert!(e.paste_lines(uid.clone(), 101, 4, 4, vec!["kept?".into(), huge]).is_err());
    // Refused half way, after lines that went in.
    let nested = e.edit_blocks(&uid, |s, blocks| {
        crate::blocks::split_one(blocks, 101, 9, 9, true)?;
        crate::blocks::type_one(&s.assets, blocks, 999, 0, "b")
    });
    assert!(nested.is_err());
    assert_eq!(stored(&e, &uid), before, "a refused paste left something");
    assert_eq!(body_changes(&e), 0);
    e.paste_lines(uid.clone(), 101, 9, 9, (0..600).map(|i| format!("line {i}")).collect()).unwrap();
    assert_eq!(stored(&e, &uid).len(), before.len() + 600);
    assert_eq!(body_changes(&e), 1, "one change");
}
