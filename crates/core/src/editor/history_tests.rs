//! Undo kept while another note is shown (`history`).

use super::*;
use crate::RichText;

fn note(text: &str) -> Document {
    let mut b = Block::new(BlockId(1), BlockKind::Text);
    b.text = RichText::plain(text);
    Document { title: RichText::plain("SYNC TEST"), blocks: vec![b], ..Document::default() }
}

/// `words` typed at the end, each a step of its own.
fn typed(core: &mut Core, words: &[&str]) {
    for w in words {
        let offset = core.doc.blocks[0].text.text.len();
        core.set_sel(Sel::caret(Pos { block: BlockId(1), offset }));
        core.insert(w);
        core.reset_coalesce();
    }
}

fn text(core: &Core) -> &str {
    &core.doc.blocks[0].text.text
}

#[test]
fn a_history_put_back_undoes_and_redoes_with_the_caret() {
    let mut a = Core::new(note("one"));
    typed(&mut a, &[" two", " three"]);
    a.undo();
    let h = a.take_history(UNDO_BYTES).unwrap();
    assert!(!a.can_undo() && !a.can_redo(), "taken, not copied");
    // Saved meanwhile: only its times differ.
    let mut b = Core::new(Document { modified_at: 9, created_at: 9, ..note("one two") });
    let rev = b.revision();
    assert!(b.put_history(h));
    assert_eq!(b.revision(), rev, "nothing to save");
    assert!(b.redo());
    assert_eq!(text(&b), "one two three");
    assert!(b.undo() && b.undo());
    assert_eq!(text(&b), "one");
    assert_eq!(b.sel, Some(Sel::caret(Pos { block: BlockId(1), offset: 3 })));
    assert!(!b.undo());
}

#[test]
fn a_history_never_goes_into_other_text() {
    let left = || {
        let mut a = Core::new(note("one"));
        typed(&mut a, &[" two"]);
        a.take_history(UNDO_BYTES).unwrap()
    };
    let same = note("one two");
    let mut retitled = same.clone();
    retitled.title = RichText::plain("Another");
    let mut bold = same.clone();
    bold.blocks[0].text.runs[0].marks.bold = true;
    let mut id = same.clone();
    id.blocks[0].id = BlockId(2);
    for doc in [note("one two!"), retitled, bold, id] {
        let mut b = Core::new(doc.clone());
        assert!(!b.put_history(left()));
        assert!(!b.can_undo() && !b.can_redo() && b.doc == doc);
    }
    assert!(Core::new(same).put_history(left()));
}

#[test]
fn a_rename_before_leaving_stays_through_undo_and_redo() {
    let mut a = Core::new(note("one"));
    typed(&mut a, &[" two", " three"]);
    a.undo();
    a.rename("Renamed");
    let h = a.take_history(UNDO_BYTES).unwrap();
    let mut b = Core::new(a.doc.clone());
    assert!(b.put_history(h) && b.redo());
    assert_eq!((text(&b), b.doc.title.text.as_str()), ("one two three", "Renamed"));
    assert!(b.undo() && b.undo());
    assert_eq!((text(&b), b.doc.title.text.as_str()), ("one", "Renamed"));
}

#[test]
fn a_title_changed_as_a_step_is_still_undone_after_coming_back() {
    let mut a = Core::new(note("one"));
    a.replace_in_title(0..4, "Sync");
    a.rename("Renamed");
    let h = a.take_history(UNDO_BYTES).unwrap();
    let mut b = Core::new(a.doc.clone());
    assert!(b.put_history(h) && b.undo());
    assert_eq!(b.doc.title.text, "SYNC TEST", "the spelling's own step");
    assert!(b.redo());
    assert_eq!(b.doc.title.text, "Renamed");
}

#[test]
fn nothing_typed_is_nothing_to_keep() {
    assert!(Core::new(note("one")).take_history(UNDO_BYTES).is_none());
}

#[test]
fn a_vim_insert_still_open_is_one_step() {
    let mut a = Core::new(note("one"));
    a.begin_group();
    typed(&mut a, &[" two", " three"]);
    let h = a.take_history(UNDO_BYTES).unwrap();
    let mut b = Core::new(a.doc.clone());
    assert!(b.put_history(h) && b.undo());
    assert_eq!(text(&b), "one");
    assert!(!b.can_undo());
}

#[test]
fn over_the_limit_the_furthest_steps_go() {
    let mut a = Core::new(note(&"x".repeat(10_000)));
    typed(&mut a, &["1", "2", "3", "4"]);
    // The text itself and two steps.
    let h = a.take_history(35_000).unwrap();
    assert!(h.bytes() <= 35_000, "{}", h.bytes());
    let mut b = Core::new(a.doc.clone());
    assert!(b.put_history(h) && b.undo() && b.undo());
    assert!(text(&b).ends_with("x12"), "the newest two");
    assert!(!b.can_undo());
    // A note over the limit by itself keeps none.
    typed(&mut b, &["5"]);
    assert!(b.take_history(9_000).is_none());
}

#[test]
fn a_recording_ended_meanwhile_is_ended_in_every_step() {
    let mut d = note("one");
    d.blocks.push(Block::new(BlockId(7), BlockKind::Audio { src: String::new(), duration_s: 0. }));
    assert!(d.blocks[1].kind.is_recording());
    let mut a = Core::new(d);
    typed(&mut a, &[" two"]);
    a.undo();
    let mut h = a.take_history(UNDO_BYTES).unwrap();
    let kind = BlockKind::Audio { src: "audio/t.m4a".into(), duration_s: 2. };
    h.end_recording(BlockId(7), &kind, "Talk");
    let mut now = a.doc.clone();
    end_recording(&mut now.blocks, BlockId(7), &kind, "Talk");
    let mut b = Core::new(now);
    assert!(b.put_history(h) && b.redo());
    assert_eq!(b.doc.blocks[1].kind, kind);
    b.undo();
    assert_eq!(b.doc.blocks[1].kind, kind);
}
