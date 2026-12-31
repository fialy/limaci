//! Text selected across blocks (`range.rs`).

use super::*;
use crate::blocks_tests::{block, blocks, body_changes, engine, ids, note, pair, put, sent_all, texts};
use learning_skills_core::BlockKind;

fn at(block: u64, offset: u32) -> TextPlace {
    TextPlace { block, offset }
}

/// The blocks from `a` to `b` as they are now, as the phone passes them.
fn seen(e: &Engine, uid: &str, a: u64, b: u64) -> Vec<SeenBlock> {
    let all = e.note_for_selecting(uid.into()).unwrap().seen;
    let i = |id| all.iter().position(|s| s.id == id).unwrap();
    all[i(a)..=i(b)].to_vec()
}

fn copy(e: &Engine, uid: &str, a: TextPlace, b: TextPlace) -> RangeCopy {
    let s = seen(e, uid, a.block, b.block);
    e.copy_range(uid.into(), a, b, s).unwrap()
}

/// Delete, after checking that the preview says the same and saves nothing.
fn delete(e: &Engine, uid: &str, a: TextPlace, b: TextPlace) {
    let s = seen(e, uid, a.block, b.block);
    let before = blocks(e, uid);
    let preview = e.preview_delete_range(uid.into(), a, b, s.clone()).unwrap();
    assert_eq!(preview.changed, Vec::<u64>::new());
    assert_eq!(blocks(e, uid), before, "a preview saves nothing");
    assert_eq!(e.delete_range(uid.into(), a, b, s).unwrap(), Vec::<u64>::new());
    // A new empty paragraph gets a random id each time; the rest is equal.
    let shown = |v: Vec<BlockView>| v.into_iter().map(|b| (b.kind, b.depth, b.runs)).collect::<Vec<_>>();
    assert_eq!(shown(preview.blocks), shown(e.note(uid.into()).unwrap().blocks), "the preview is what the delete does");
}

fn toggle(e: &Engine, uid: &str, a: TextPlace, b: TextPlace, mark: Mark) {
    let s = seen(e, uid, a.block, b.block);
    assert_eq!(e.toggle_mark_range(uid.into(), a, b, mark, s).unwrap(), Vec::<u64>::new());
}

fn bold_parts(e: &Engine, uid: &str, id: u64) -> Vec<(String, bool)> {
    e.block_runs(uid.into(), id).unwrap().into_iter().map(|r| (r.text, r.bold)).collect()
}

fn paired(e: &Engine) {
    e.with(|s| Ok(log::enable_sync(&s.conn, Some("lib-range"))?)).unwrap();
    sent_all(e);
}

// ---- copy ----

#[test]
fn copying_from_mid_block_to_mid_next_gives_the_three_forms() {
    let e = engine("range-copy-2");
    let uid = note(&e, "alpha **beta**\n\ngamma *delta*\n");
    let id = ids(&e, &uid);
    let c = copy(&e, &uid, at(id[0], 8), at(id[1], 7));
    assert_eq!(c.text, "ta\ngamma d");
    assert_eq!(c.markdown, "**ta**\n\ngamma *d*");
    let runs: Vec<Vec<(&str, bool, bool)>> = c.runs.iter().map(|l| l.iter().map(|r| (r.text.as_str(), r.bold, r.italic)).collect()).collect();
    assert_eq!(runs, [vec![("ta", true, false)], vec![("gamma ", false, false), ("d", false, true)]]);
}

#[test]
fn copying_from_a_heading_into_a_nested_list_keeps_kinds_and_depths() {
    let e = engine("range-copy-3");
    let uid = note(&e, "# Title\n\n- one\n  - two\n- three\n");
    let id = ids(&e, &uid);
    let c = copy(&e, &uid, at(id[0], 2), at(id[2], 2));
    assert_eq!(c.text, "tle\none\ntw");
    assert_eq!(c.markdown, "# tle\n\n- one\n  - tw");
    // From the nested item on: its depth is relative.
    let c = copy(&e, &uid, at(id[2], 0), at(id[3], 5));
    assert_eq!(c.markdown, "- two\n- three");
}

#[test]
fn copying_a_picture_or_divider_at_either_end_takes_it_whole_or_not_at_all() {
    let e = engine("range-copy-solid");
    let uid = note(&e, "above\n\n![a cat](cat.png)\n\nbelow\n\n---\n\nend\n");
    let id = ids(&e, &uid);
    assert_eq!(copy(&e, &uid, at(id[0], 2), at(id[1], 1)).text, "ove\n![a cat](cat.png)");
    assert_eq!(copy(&e, &uid, at(id[1], 0), at(id[2], 3)).markdown, "![a cat](cat.png)\n\nbel");
    // The far side of it: it's out.
    assert_eq!(copy(&e, &uid, at(id[1], 1), at(id[2], 3)).text, "bel");
    assert_eq!(copy(&e, &uid, at(id[0], 2), at(id[1], 0)).text, "ove");
    // Alone.
    let c = copy(&e, &uid, at(id[1], 0), at(id[1], 1));
    assert_eq!((c.text.as_str(), c.markdown.as_str()), ("![a cat](cat.png)", "![a cat](cat.png)"));
    assert_eq!(copy(&e, &uid, at(id[2], 3), at(id[3], 1)).markdown, "ow\n\n---");
    // One place: nothing.
    assert_eq!(copy(&e, &uid, at(id[0], 2), at(id[0], 2)), RangeCopy::default());
    assert_eq!(copy(&e, &uid, at(id[1], 1), at(id[1], 1)), RangeCopy::default());
}

/// Cut puts this on the clipboard, and a paste reads the plain text.
#[test]
fn copying_a_table_keeps_its_words_in_every_form() {
    let e = engine("range-copy-table");
    let uid = note(&e, "above\n\n| ann | bo |\n| --- | --- |\n| cy | dee |\n\nbelow\n");
    let id = ids(&e, &uid);
    for c in [copy(&e, &uid, at(id[0], 2), at(id[2], 3)), copy(&e, &uid, at(id[1], 0), at(id[1], 1))] {
        let runs: String = c.runs.iter().flatten().map(|r| r.text.as_str()).collect();
        for word in ["ann", "bo", "cy", "dee"] {
            assert!(c.text.contains(word) && c.markdown.contains(word) && runs.contains(word), "{word}: {c:?}");
        }
    }
}

// ---- delete ----

#[test]
fn deleting_across_two_and_three_blocks_joins_what_is_left_and_keeps_the_ids() {
    let e = engine("range-delete");
    let uid = note(&e, "alpha\n\nbeta\n\ngamma\n\ndelta\n");
    let id = ids(&e, &uid);
    delete(&e, &uid, at(id[0], 2), at(id[1], 3));
    assert_eq!(texts(&e, &uid), ["ala", "gamma", "delta"]);
    assert_eq!(ids(&e, &uid), [id[0], id[2], id[3]]);
    delete(&e, &uid, at(id[0], 1), at(id[3], 2));
    assert_eq!(texts(&e, &uid), ["alta"]);
    assert_eq!(ids(&e, &uid), [id[0]]);
    // Inside one block.
    delete(&e, &uid, at(id[0], 1), at(id[0], 3));
    assert_eq!(texts(&e, &uid), ["aa"]);
}

#[test]
fn deleting_from_a_heading_into_a_list_leaves_a_list_that_is_still_markdown() {
    let e = engine("range-delete-list");
    let uid = note(&e, "# Title\n\n- one\n  - two\n    - three\n- four\n");
    let id = ids(&e, &uid);
    delete(&e, &uid, at(id[0], 3), at(id[2], 1));
    let shape: Vec<(String, u8)> = blocks(&e, &uid).iter().map(|b| (b.text.text.clone(), b.depth)).collect();
    assert_eq!(shape[0], ("Titwo".into(), 0));
    assert_eq!(blocks(&e, &uid)[0].kind, BlockKind::Heading { level: 1 });
    // "three" was two under "one": nothing above it holds it that deep now.
    assert_eq!(shape[1..], [("three".to_string(), 1), ("four".to_string(), 0)]);
    assert_eq!(ids(&e, &uid), [id[0], id[3], id[4]]);
}

/// Rows that lost what they were under stay side by side: one doesn't
/// become the other's child.
#[test]
fn siblings_stay_siblings_when_the_row_above_them_goes() {
    let e = engine("range-delete-siblings");
    let uid = note(&e, "- x\n  - b\n    - c\n    - d\n      - e\n- y\n");
    let id = ids(&e, &uid);
    delete(&e, &uid, at(id[0], 1), at(id[1], 1));
    let shape: Vec<(String, u8)> = blocks(&e, &uid).iter().map(|b| (b.text.text.clone(), b.depth)).collect();
    assert_eq!(shape, [("x".to_string(), 0), ("c".to_string(), 1), ("d".to_string(), 1), ("e".to_string(), 2), ("y".to_string(), 0)]);
}

#[test]
fn deleting_with_a_solid_block_at_an_end_takes_it_whole_and_keeps_the_words_beside_it() {
    let e = engine("range-delete-solid");
    let uid = note(&e, "above\n\n![a cat](cat.png)\n\nbelow\n\n---\n\nend\n");
    let id = ids(&e, &uid);
    delete(&e, &uid, at(id[2], 3), at(id[3], 1));
    assert_eq!(texts(&e, &uid), ["above", "", "bel", "end"], "the divider went");
    delete(&e, &uid, at(id[1], 0), at(id[2], 1));
    assert_eq!(texts(&e, &uid), ["above", "el", "end"], "the picture went, the rest of its neighbour stayed");
    assert_eq!(ids(&e, &uid), [id[0], id[2], id[4]]);
    // Alone, as Delete on the picture.
    let uid = note(&e, "a\n\n![a cat](cat.png)\n\nb\n");
    let id = ids(&e, &uid);
    delete(&e, &uid, at(id[1], 0), at(id[1], 1));
    assert_eq!(ids(&e, &uid), [id[0], id[2]]);
}

/// Core joins text to any block but a picture, divider or recording; text
/// joined to a table would never be seen again.
#[test]
fn deleting_from_a_table_or_file_never_puts_words_inside_it() {
    let e = engine("range-delete-table");
    let file = BlockKind::File { path: "files/a.pdf".into(), name: "a.pdf".into() };
    let table = blocks(&e, &note(&e, "| a | b |\n| --- | --- |\n| c | d |\n"))[0].kind.clone();
    for kind in [file, table] {
        let uid = note(&e, "x\n");
        put(&e, &uid, vec![block(11, BlockKind::Text, "above", 0), block(12, kind.clone(), "", 0), block(13, BlockKind::Text, "keep these", 0)]);
        delete(&e, &uid, at(12, 0), at(13, 5));
        assert_eq!(texts(&e, &uid), ["above", "these"], "{kind:?}");
        assert!(blocks(&e, &uid).iter().all(|b| b.kind == BlockKind::Text));
    }
}

/// An end block's children show after it, so they aren't selected: they
/// never go with it. Marks and Copy still work there.
#[test]
fn a_range_ending_in_a_quote_with_blocks_inside_is_refused_not_half_deleted() {
    let e = engine("range-children");
    let uid = note(&e, "x\n");
    let mut quote = block(12, BlockKind::Quote, "quote", 0);
    quote.children = vec![block(13, BlockKind::Text, "inside", 0), block(14, BlockKind::Text, "inside too", 0)];
    put(&e, &uid, vec![block(11, BlockKind::Text, "above", 0), quote, block(15, BlockKind::Text, "below", 0)]);
    let before = blocks(&e, &uid);
    for (a, b) in [(at(11, 1), at(12, 2)), (at(11, 1), at(13, 2)), (at(13, 1), at(15, 2))] {
        let s = seen(&e, &uid, a.block, b.block);
        assert!(matches!(e.preview_delete_range(uid.clone(), a, b, s.clone()), Err(EngineError::NotEditable { .. })));
        assert!(matches!(e.delete_range(uid.clone(), a, b, s), Err(EngineError::NotEditable { .. })));
        assert_eq!(blocks(&e, &uid), before);
    }
    assert_eq!(copy(&e, &uid, at(11, 4), at(13, 2)).text, "e\nquote\nin");
    toggle(&e, &uid, at(12, 0), at(13, 2), Mark::Bold);
    assert_eq!(bold_parts(&e, &uid, 13), [("in".to_string(), true), ("side".to_string(), false)]);
    assert_eq!(blocks(&e, &uid)[1].children.len(), 2);
    // All of it inside the range, or both ends inside the quote: fine.
    delete(&e, &uid, at(13, 2), at(14, 6));
    assert_eq!(blocks(&e, &uid)[1].children[0].text.text, "in too");
    delete(&e, &uid, at(11, 2), at(15, 2));
    assert_eq!(texts(&e, &uid), ["ablow"]);
}

// ---- places ----

#[test]
fn places_count_utf16_units_in_emoji_accents_and_arabic() {
    let e = engine("range-utf16");
    // 👍 is two units; é here is e and a combining accent, two units.
    let uid = note(&e, "a👍b cafe\u{301}\n\nمرحبا بك\n");
    let id = ids(&e, &uid);
    assert_eq!(copy(&e, &uid, at(id[0], 3), at(id[1], 5)).text, "b cafe\u{301}\nمرحبا");
    delete(&e, &uid, at(id[0], 3), at(id[1], 6));
    assert_eq!(texts(&e, &uid), ["a👍بك"]);
}

#[test]
fn bad_places_are_refused_and_change_nothing() {
    let e = engine("range-bad");
    let uid = note(&e, "a👍b\n\nsecond\n\n---\n");
    let id = ids(&e, &uid);
    let before = blocks(&e, &uid);
    let bad = [
        (at(id[0], 2), at(id[1], 1), "inside the emoji"),
        (at(id[0], 0), at(id[1], 7), "past the end"),
        (at(id[0], 5), at(id[1], 1), "past the end of the first"),
        (at(id[1], 0), at(id[2], 2), "past a divider"),
        (at(id[1], 3), at(id[1], 1), "reversed in a block"),
    ];
    for (a, b, why) in bad {
        let s = seen(&e, &uid, a.block, b.block);
        assert!(matches!(e.copy_range(uid.clone(), a, b, s.clone()), Err(EngineError::Other { .. })), "copy: {why}");
        assert!(matches!(e.delete_range(uid.clone(), a, b, s.clone()), Err(EngineError::Other { .. })), "delete: {why}");
        assert!(matches!(e.toggle_mark_range(uid.clone(), a, b, Mark::Bold, s), Err(EngineError::Other { .. })), "mark: {why}");
    }
    // Reversed across blocks.
    let s = seen(&e, &uid, id[0], id[1]);
    assert!(matches!(e.delete_range(uid.clone(), at(id[1], 1), at(id[0], 1), s.clone()), Err(EngineError::Other { .. })));
    // A block, or a note, that isn't there.
    assert!(matches!(e.delete_range(uid.clone(), at(id[0], 1), at(999, 0), s.clone()), Err(EngineError::NotFound)));
    assert!(matches!(e.delete_range("nope".into(), at(id[0], 1), at(id[1], 1), s), Err(EngineError::NotFound)));
    assert_eq!(blocks(&e, &uid), before);
}

// ---- what was seen ----

#[test]
fn a_block_changed_added_or_gone_since_it_was_seen_stops_everything() {
    let e = engine("range-seen");
    let start = || {
        let uid = note(&e, "one\n\ntwo\n\nthree\n");
        let id = ids(&e, &uid);
        let s = seen(&e, &uid, id[0], id[2]);
        (uid, id, s)
    };
    let refused = |uid: &str, id: &[u64], s: &[SeenBlock], want: Vec<u64>, why: &str| {
        let before = blocks(&e, uid);
        let (a, b) = (at(id[0], 1), at(id[2], 1));
        assert_eq!(e.delete_range(uid.into(), a, b, s.to_vec()).unwrap(), want, "delete: {why}");
        assert_eq!(e.preview_delete_range(uid.into(), a, b, s.to_vec()).unwrap(), RangePreview { blocks: vec![], changed: want.clone() }, "preview: {why}");
        assert_eq!(e.toggle_mark_range(uid.into(), a, b, Mark::Bold, s.to_vec()).unwrap(), want, "mark: {why}");
        assert_eq!(e.copy_range(uid.into(), a, b, s.to_vec()).unwrap(), RangeCopy { changed: want, ..Default::default() }, "copy: {why}");
        assert_eq!(blocks(&e, uid), before, "nothing changes: {why}");
    };
    let (uid, id, s) = start();
    e.set_block_markdown(uid.clone(), id[1], "two, edited".into(), None).unwrap();
    refused(&uid, &id, &s, vec![id[1]], "the middle one edited");

    let (uid, id, s) = start();
    let new = e.insert_block_after(uid.clone(), Some(id[1]), "new".into()).unwrap();
    refused(&uid, &id, &s, vec![new], "one added among them");

    let (uid, id, s) = start();
    e.delete_block(uid.clone(), id[1]).unwrap();
    refused(&uid, &id, &s, vec![id[1]], "one gone");

    let (uid, id, s) = start();
    e.delete_block(uid.clone(), id[2]).unwrap();
    refused(&uid, &id, &s, vec![id[2]], "the end gone");

    let (uid, id, s) = start();
    e.move_block(uid.clone(), id[2], Some(id[0])).unwrap();
    refused(&uid, &id, &s, vec![id[0], id[2]], "the ends the other way round");

    // Not among those seen at all: not taken on trust.
    let (uid, id, _) = start();
    refused(&uid, &id, &[], id.clone(), "nothing seen");

    // A change outside the range doesn't matter.
    let (uid, id, _) = start();
    let s = seen(&e, &uid, id[0], id[1]);
    e.set_block_markdown(uid.clone(), id[2], "three, edited".into(), None).unwrap();
    assert_eq!(e.delete_range(uid.clone(), at(id[0], 1), at(id[1], 1), s).unwrap(), Vec::<u64>::new());
    assert_eq!(texts(&e, &uid), ["owo", "three, edited"]);
}

#[test]
fn what_is_shown_and_what_was_seen_are_the_same_blocks_in_the_same_order() {
    let e = engine("range-shown");
    let uid = note(&e, "x\n");
    let mut quote = block(12, BlockKind::Quote, "quote", 0);
    quote.children = vec![block(13, BlockKind::Text, "inside", 0)];
    put(&e, &uid, vec![block(11, BlockKind::Text, "above", 0), quote, block(14, BlockKind::Divider, "", 0)]);
    let n = e.note_for_selecting(uid.clone()).unwrap();
    assert_eq!(n.blocks, e.note(uid.clone()).unwrap().blocks);
    assert_eq!(n.seen.iter().map(|s| s.id).collect::<Vec<_>>(), [11, 12, 13, 14]);
    assert_eq!(n.seen, e.block_fingerprints(uid, vec![11, 12, 13, 14]).unwrap());
}

// ---- marks ----

#[test]
fn a_mark_goes_on_across_blocks_and_comes_off_again() {
    let e = engine("range-mark");
    let uid = note(&e, "alpha\n\n```\ncode\n```\n\nbeta\n");
    let id = ids(&e, &uid);
    let before = blocks(&e, &uid);
    let (a, b) = (at(id[0], 2), at(id[2], 2));
    toggle(&e, &uid, a, b, Mark::Bold);
    assert_eq!(bold_parts(&e, &uid, id[0]), [("al".to_string(), false), ("pha".to_string(), true)]);
    assert_eq!(bold_parts(&e, &uid, id[1]), [(before[1].text.text.clone(), false)], "code stays plain");
    assert_eq!(bold_parts(&e, &uid, id[2]), [("be".to_string(), true), ("ta".to_string(), false)]);
    assert_eq!(ids(&e, &uid), id);
    // Part of it bold: all of it gets bold, then it comes off.
    toggle(&e, &uid, at(id[0], 0), b, Mark::Bold);
    assert_eq!(bold_parts(&e, &uid, id[0]), [("alpha".to_string(), true)]);
    toggle(&e, &uid, at(id[0], 0), b, Mark::Bold);
    assert_eq!(blocks(&e, &uid), before);
    for mark in [Mark::Italic, Mark::Code, Mark::Strike] {
        toggle(&e, &uid, a, b, mark);
        assert_ne!(blocks(&e, &uid), before, "{mark:?}");
        toggle(&e, &uid, a, b, mark);
        assert_eq!(blocks(&e, &uid), before, "{mark:?}");
    }
}

// ---- sync ----

#[test]
fn each_call_is_one_change_and_one_that_does_nothing_is_none() {
    let e = engine("range-one-change");
    let uid = note(&e, "alpha\n\nbeta\n\ngamma\n");
    let id = ids(&e, &uid);
    paired(&e);
    toggle(&e, &uid, at(id[0], 1), at(id[2], 1), Mark::Bold);
    assert_eq!(body_changes(&e), 1);
    sent_all(&e);
    delete(&e, &uid, at(id[0], 1), at(id[2], 1));
    assert_eq!(body_changes(&e), 1);
    sent_all(&e);
    copy(&e, &uid, at(id[0], 0), at(id[0], 2));
    delete(&e, &uid, at(id[0], 1), at(id[0], 1));
    assert_eq!(e.delete_range(uid.clone(), at(id[0], 0), at(id[0], 1), vec![]).unwrap(), vec![id[0]]);
    assert_eq!(body_changes(&e), 0);
}

#[test]
fn a_range_delete_refused_after_a_sync_loses_nothing_on_either_device() {
    let (phone, mac, pt, uid) = pair();
    let id = ids(&phone, &uid);
    let s = seen(&phone, &uid, id[1], id[3]);
    mac.edit(&uid, 2, "p3 edited on the Mac");
    mac.sync();
    phone.sync_via(&pt, true, 800).unwrap();
    assert_eq!(phone.delete_range(uid.clone(), at(id[1], 1), at(id[3], 1), s).unwrap(), vec![id[2]]);
    phone.sync_via(&pt, true, 800).unwrap();
    mac.sync();
    let want = ["p1", "p2", "p3 edited on the Mac", "p4", "p5", "p6"];
    assert_eq!(texts(&phone, &uid), want);
    assert_eq!(mac.texts(&uid), want);
}

/// The delete goes through on the phone before it hears of the Mac's edit
/// to a block it took: the edit comes back, as for any delete.
#[test]
fn a_mac_edit_the_phone_had_not_heard_of_survives_a_range_delete() {
    let (phone, mac, pt, uid) = pair();
    let id = ids(&phone, &uid);
    mac.edit(&uid, 2, "p3 edited on the Mac");
    mac.edit(&uid, 5, "p6 edited on the Mac");
    mac.sync();
    let s = seen(&phone, &uid, id[1], id[3]);
    assert_eq!(phone.delete_range(uid.clone(), at(id[1], 1), at(id[3], 1), s).unwrap(), Vec::<u64>::new());
    assert_eq!(texts(&phone, &uid), ["p1", "p4", "p5", "p6"]);
    phone.sync_via(&pt, true, 800).unwrap();
    mac.sync();
    phone.sync_via(&pt, true, 800).unwrap();
    let got = texts(&phone, &uid);
    assert_eq!(mac.texts(&uid), got, "the same on both");
    for words in ["p1", "p3 edited on the Mac", "p5", "p6 edited on the Mac"] {
        assert!(got.iter().any(|t| t.contains(words)), "{words} was lost: {got:?}");
    }
}

/// The words of every table in the note, a table each.
fn tables(blocks: &[Block]) -> Vec<Vec<Vec<String>>> {
    let rows = |t: &learning_skills_core::Table| t.rows.iter().map(|r| r.iter().map(|c| c.text.text.clone()).collect()).collect();
    blocks.iter().filter_map(|b| if let BlockKind::Table(t) = &b.kind { Some(rows(t)) } else { None }).collect()
}

fn mac_blocks(mac: &crate::blocks_tests::Mac, uid: &str) -> Vec<Block> {
    let n: i64 = mac.conn.query_row("SELECT id FROM cards WHERE uid = ?", [uid], |r| r.get(0)).unwrap();
    read_library(&mac.conn).unwrap().get(DocId(n as u64)).unwrap().blocks.clone()
}

/// The Mac writes `text` in the last cell of block `i`, a table of two
/// rows and columns.
fn mac_edits_cell(mac: &crate::blocks_tests::Mac, uid: &str, i: usize, text: &str) {
    let n: i64 = mac.conn.query_row("SELECT id FROM cards WHERE uid = ?", [uid], |r| r.get(0)).unwrap();
    let mut lib = read_library(&mac.conn).unwrap();
    let BlockKind::Table(t) = &mut lib.get_mut(DocId(n as u64)).unwrap().blocks[i].kind else { panic!("not the table") };
    t.rows[1][1].text = RichText::plain(text);
    lib.mark_dirty(DocId(n as u64));
    learning_skills_store::save_changes_in(&mac.conn, &mut lib, learning_skills_store::now()).unwrap();
}

/// A table in the middle of a deleted range, or at its end, while the Mac
/// changed one of its cells: the table comes back, whole and once, with
/// the Mac's words, on both. What only the phone deleted stays deleted.
#[test]
fn a_table_the_mac_edited_survives_a_range_delete_over_it() {
    // From inside "above" to inside "below", or to the table's far side.
    for (last, kept) in [((2, 3), vec!["abow", "end"]), ((1, 1), vec!["ab", "below", "end"])] {
        let (phone, mac, pt, _) = pair();
        let uid = note(&phone, "above\n\n| ann | bo |\n| --- | --- |\n| cy | dee |\n\nbelow\n\nend\n");
        phone.sync_via(&pt, true, 800).unwrap();
        mac.sync();
        let id = ids(&phone, &uid);
        mac_edits_cell(&mac, &uid, 1, "dee from the Mac");
        mac.sync();

        let (a, b) = (at(id[0], 2), at(id[last.0], last.1));
        let s = seen(&phone, &uid, a.block, b.block);
        assert_eq!(phone.delete_range(uid.clone(), a, b, s).unwrap(), Vec::<u64>::new());
        assert_eq!(texts(&phone, &uid), kept, "deleted here");
        for _ in 0..2 {
            phone.sync_via(&pt, true, 800).unwrap();
            mac.sync();
        }
        let want = [[["ann", "bo"], ["cy", "dee from the Mac"]]];
        assert_eq!(tables(&blocks(&phone, &uid)), want, "on the phone, to {last:?}");
        assert_eq!(tables(&mac_blocks(&mac, &uid)), want, "on the Mac, to {last:?}");
        assert_eq!(mac.texts(&uid), texts(&phone, &uid), "the same on both");
        let words: Vec<String> = texts(&phone, &uid).into_iter().filter(|t| !t.is_empty()).collect();
        assert_eq!(words, kept, "the rest as the phone left it");
        assert!(matches!(blocks(&phone, &uid)[1].kind, BlockKind::Table(_)), "back under the text above it");
    }
}

/// A note that is only a table: deleting it leaves the empty paragraph a
/// note needs, with the table's id. The Mac's change of a cell isn't lost
/// to that: its table is kept below, marked, on both.
#[test]
fn the_only_block_a_table_the_mac_edited_is_kept_when_deleted() {
    let (phone, mac, pt, _) = pair();
    let uid = note(&phone, "| ann | bo |\n| --- | --- |\n| cy | dee |\n");
    phone.sync_via(&pt, true, 800).unwrap();
    mac.sync();
    let id = ids(&phone, &uid);
    assert_eq!(id.len(), 1);
    mac_edits_cell(&mac, &uid, 0, "dee from the Mac");
    mac.sync();
    let s = seen(&phone, &uid, id[0], id[0]);
    assert_eq!(phone.delete_range(uid.clone(), at(id[0], 0), at(id[0], 1), s).unwrap(), Vec::<u64>::new());
    assert!(tables(&blocks(&phone, &uid)).is_empty(), "deleted here");
    for _ in 0..2 {
        phone.sync_via(&pt, true, 800).unwrap();
        mac.sync();
    }
    let want = [[["↳ also edited on Mac: ann", "bo"], ["cy", "dee from the Mac"]]];
    for (on, bs) in [("phone", blocks(&phone, &uid)), ("Mac", mac_blocks(&mac, &uid))] {
        assert_eq!(tables(&bs), want, "on the {on}");
        assert_eq!(bs.len(), 2, "on the {on}");
        assert!(bs[0].kind == BlockKind::Text && bs[0].text.text.is_empty(), "on the {on}");
    }
}

/// The Mac's change of a cell heard of after the text was selected: the
/// delete is refused, saying which block, and nothing goes.
#[test]
fn a_table_changed_since_it_was_selected_stops_the_delete() {
    let e = engine("range-table-changed");
    let uid = note(&e, "above\n\n| ann | bo |\n| --- | --- |\n| cy | dee |\n\nbelow\n");
    let id = ids(&e, &uid);
    let s = seen(&e, &uid, id[0], id[2]);
    let mut bs = blocks(&e, &uid);
    let BlockKind::Table(t) = &mut bs[1].kind else { panic!("not the table") };
    t.rows[1][1].text = RichText::plain("dee from the Mac");
    put(&e, &uid, bs.clone());
    assert_eq!(e.delete_range(uid.clone(), at(id[0], 2), at(id[2], 3), s).unwrap(), vec![id[1]]);
    assert_eq!(blocks(&e, &uid), bs);
}

/// `seen` can't be left out of any call that uses places.
#[test]
#[allow(clippy::type_complexity)]
fn every_range_call_says_what_it_saw() {
    let _: fn(&Engine, String, TextPlace, TextPlace, Vec<SeenBlock>) -> Result<Vec<u64>, EngineError> = Engine::delete_range;
    let _: fn(&Engine, String, TextPlace, TextPlace, Vec<SeenBlock>) -> Result<RangeCopy, EngineError> = Engine::copy_range;
    let _: fn(&Engine, String, TextPlace, TextPlace, Mark, Vec<SeenBlock>) -> Result<Vec<u64>, EngineError> = Engine::toggle_mark_range;
}

// ---- a full disk ----

/// Refused by the disk, a delete or a bold is said to be, isn't in memory
/// either, and tried again it's stored, once.
#[test]
fn a_range_changed_again_after_a_failed_save_is_stored_once() {
    use crate::failed_save_tests::{full, stored};
    type Change = fn(&Engine, &str, TextPlace, TextPlace, Vec<SeenBlock>) -> Result<Vec<u64>, EngineError>;
    let changes: [(&str, Change, &[&str], bool); 3] = [
        ("delete", |e, u, a, b, s| e.delete_range(u.into(), a, b, s), &["alma", "end"], false),
        ("bold", |e, u, a, b, s| e.toggle_mark_range(u.into(), a, b, Mark::Bold, s), &["alpha", "gamma", "end"], true),
        ("italic", |e, u, a, b, s| e.toggle_mark_range(u.into(), a, b, Mark::Italic, s), &["alpha", "gamma", "end"], false),
    ];
    for (name, change, want, bold) in changes {
        let e = engine("range-full");
        let uid = note(&e, "alpha\n\ngamma\n\nend\n");
        let id = ids(&e, &uid);
        let (a, b) = (at(id[0], 2), at(id[1], 3));
        let s = seen(&e, &uid, id[0], id[1]);
        let before = blocks(&e, &uid);
        full(&e, true);
        for _ in 0..2 {
            assert!(change(&e, &uid, a, b, s.clone()).is_err(), "{name}: said to be saved");
            assert_eq!(blocks(&e, &uid), before, "{name}: in memory, not stored");
        }
        full(&e, false);
        assert_eq!(change(&e, &uid, a, b, s).unwrap(), Vec::<u64>::new(), "{name}: the text was taken for changed");
        assert_eq!(stored(&e, &uid), want, "{name}");
        assert_eq!(texts(&e, &uid), want, "{name}");
        assert_eq!(bold_parts(&e, &uid, id[0]).iter().any(|p| p.1), bold, "{name}");
    }
}
