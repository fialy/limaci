//! Undo in the phone's open block: core's own steps, words and formatting
//! together, never past another device's change.

use super::*;
use crate::Engine;
use crate::blocks_tests::{engine, ids, pair, texts};

fn open(e: &Engine, md: &str) -> (String, BlockEdit) {
    let uid = e.create_note(None, "SYNC TEST undo".into()).unwrap();
    e.set_markdown(uid.clone(), format!("{md}\n")).unwrap();
    let id = e.note(uid.clone()).unwrap().blocks[0].id;
    let x = e.open_block_edit(uid.clone(), id).unwrap();
    (uid, x)
}

/// The words, bold ones in `<>`.
fn shown(x: &BlockEdit) -> String {
    x.runs().iter().map(|r| if r.bold { format!("<{}>", r.text) } else { r.text.clone() }).collect()
}

/// A sync's edit to the note's first block.
fn from_the_mac(e: &Engine, uid: &str, text: &str, kind: BlockKind) {
    e.with(|s| {
        let d = s.id(uid)?;
        let b = &mut s.lib.get_mut(d).unwrap().blocks[0];
        b.text = RichText::plain(text);
        b.kind = kind;
        s.lib.mark_dirty(d);
        s.save()
    })
    .unwrap();
}

#[test]
fn a_mark_is_undone_and_redone_with_its_selection() {
    let e = engine("undo-mark");
    let (_, mut x) = open(&e, "a word b");
    assert!(!x.can_undo() && !x.undo() && !x.redo());
    x.select(2, 6);
    x.toggle(Mark::Bold);
    assert_eq!(shown(&x), "a <word> b");
    x.select(0, 0);
    assert!(x.undo());
    assert_eq!((shown(&x), x.caret()), ("a word b".into(), (2, 6)));
    assert!(!x.can_undo() && x.can_redo());
    assert!(x.redo());
    assert_eq!(shown(&x), "a <word> b");
}

#[test]
fn formatted_words_typed_over_come_back_formatted_in_one_step() {
    let e = engine("undo-over");
    let (_, mut x) = open(&e, "a **bold** b");
    x.replace(8, 8, "!");
    // Selected and typed over at once: still a step of its own.
    x.select(2, 6);
    x.replace(2, 6, "n");
    x.replace(3, 3, "e");
    x.replace(4, 4, "w");
    let over = shown(&x);
    assert!(over.contains("new") && !over.contains("bold"), "{over}");
    assert!(x.undo());
    assert_eq!((shown(&x), x.caret()), ("a <bold> b!".into(), (2, 6)));
    assert!(x.redo());
    assert_eq!(shown(&x), over);
    assert!(x.undo() && x.undo());
    assert_eq!(shown(&x), "a <bold> b");
}

#[test]
fn bold_typed_next_is_a_step_apart_from_the_words_before_it() {
    let e = engine("undo-typed-bold");
    let (_, mut x) = open(&e, "a");
    x.replace(1, 1, " b");
    x.toggle(Mark::Bold);
    x.replace(3, 3, "c");
    assert_eq!(shown(&x), "a b<c>");
    assert!(x.undo());
    assert_eq!(shown(&x), "a b");
    assert!(x.undo());
    assert_eq!(shown(&x), "a");
}

#[test]
fn a_typed_marker_is_undone_with_its_kind_and_saved_so() {
    let e = engine("undo-kind");
    let (uid, mut x) = open(&e, "words");
    x.replace(0, 0, "- ");
    x.after_typing();
    assert_eq!(x.kind(), crate::BlockKindView::Bullet);
    e.save_block_edit(&mut x).unwrap();
    assert_eq!(e.markdown(uid.clone()).unwrap().trim(), "- words");
    assert!(x.undo());
    assert_eq!((x.kind(), x.text()), (crate::BlockKindView::Paragraph, "words".into()));
    e.save_block_edit(&mut x).unwrap();
    assert_eq!(e.markdown(uid.clone()).unwrap().trim(), "words");
    assert!(x.redo());
    e.save_block_edit(&mut x).unwrap();
    assert_eq!(e.markdown(uid).unwrap().trim(), "- words");
}

/// A save in between isn't a change from elsewhere, and undo goes past it.
#[test]
fn the_edit_is_current_through_its_own_saves() {
    let e = engine("undo-own-saves");
    let (uid, mut x) = open(&e, "a");
    assert!(e.block_edit_current(&x).unwrap());
    // Saved mid-word: the store leaves the space at the end off.
    x.replace(1, 1, " b ");
    assert!(e.block_edit_current(&x).unwrap(), "not saved yet: the store is as opened");
    e.save_block_edit(&mut x).unwrap();
    assert!(e.block_edit_current(&x).unwrap());
    assert!(x.undo());
    e.save_block_edit(&mut x).unwrap();
    assert_eq!(texts(&e, &uid), ["a"], "undone and stored, no second version");
}

/// What an undo is asked about first.
#[test]
fn another_devices_change_makes_the_edit_stale() {
    let e = engine("undo-stale");
    let (uid, mut x) = open(&e, "a");
    x.replace(1, 1, "b");
    e.save_block_edit(&mut x).unwrap();
    from_the_mac(&e, &uid, "from the Mac", BlockKind::Text);
    assert!(!e.block_edit_current(&x).unwrap(), "its words");
    let (uid, x) = open(&e, "a");
    from_the_mac(&e, &uid, "a", BlockKind::Quote);
    assert!(!e.block_edit_current(&x).unwrap(), "its kind");
    let (uid, x) = open(&e, "**a**");
    from_the_mac(&e, &uid, "a", BlockKind::Text);
    assert!(!e.block_edit_current(&x).unwrap(), "its marks");
}

/// The open to-do ticked beside its field: undo goes on, the tick stays.
#[test]
fn a_tick_doesnt_end_the_undo_and_isnt_undone() {
    let e = engine("undo-tick");
    let (uid, mut x) = open(&e, "- [ ] a");
    x.replace(1, 1, "b");
    e.save_block_edit(&mut x).unwrap();
    e.set_todo_done(uid.clone(), x.id.0, true).unwrap();
    assert!(e.block_edit_current(&x).unwrap());
    assert!(x.undo());
    e.save_block_edit(&mut x).unwrap();
    assert_eq!(e.markdown(uid).unwrap().trim(), "- [x] a");
}

/// A to-do made by typing `[ ] `, then ticked: undoing the marker would
/// clash with the tick, so the undo stops there and nothing is doubled.
#[test]
fn a_typed_to_do_that_was_ticked_is_stale() {
    let e = engine("undo-typed-tick");
    let (uid, mut x) = open(&e, "words");
    x.replace(0, 0, "[ ] ");
    x.after_typing();
    e.save_block_edit(&mut x).unwrap();
    assert!(e.block_edit_current(&x).unwrap());
    e.set_todo_done(uid.clone(), x.id.0, true).unwrap();
    assert!(!e.block_edit_current(&x).unwrap());
    assert_eq!(e.markdown(uid).unwrap().trim(), "- [x] words");
}

/// Deleted meanwhile: an error, never "current".
#[test]
fn a_deleted_block_isnt_current() {
    let e = engine("undo-deleted");
    let (uid, x) = open(&e, "a\n\nb");
    e.delete_block(uid, x.id.0).unwrap();
    assert!(e.block_edit_current(&x).is_err());
}

/// Real syncs beside the open block: its own words going out and another
/// block's coming in leave the steps alone; a change to this block ends
/// them, and typing on keeps both versions.
#[test]
fn undo_goes_on_after_a_sync_that_left_the_block_alone() {
    let (phone, mac, pt, uid) = pair();
    let id = ids(&phone, &uid)[0];
    let mut x = phone.open_block_edit(uid.clone(), id).unwrap();
    x.replace(2, 2, " more");
    phone.save_block_edit(&mut x).unwrap();
    phone.sync_via(&pt, true, 800).unwrap();
    mac.sync();
    mac.edit(&uid, 3, "p4 from the Mac");
    mac.sync();
    phone.sync_via(&pt, true, 800).unwrap();
    assert!(phone.block_edit_current(&x).unwrap(), "its own words coming round are no change");
    assert!(x.undo());
    phone.save_block_edit(&mut x).unwrap();
    phone.sync_via(&pt, true, 800).unwrap();
    mac.sync();
    let want = ["p1", "p2", "p3", "p4 from the Mac", "p5", "p6"];
    assert_eq!(texts(&phone, &uid), want);
    assert_eq!(mac.texts(&uid), want);

    mac.edit(&uid, 0, "p1 from the Mac");
    mac.sync();
    phone.sync_via(&pt, true, 800).unwrap();
    assert!(!phone.block_edit_current(&x).unwrap(), "undo would put older words over the Mac's");
    x.replace(2, 2, "!");
    phone.save_block_edit(&mut x).unwrap();
    assert_eq!(texts(&phone, &uid)[..2], ["p1!", "\u{21b3} also edited on Mac: p1 from the Mac"]);
}
