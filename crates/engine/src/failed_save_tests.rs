//! A write to the disk that fails, once: memory never holds what isn't
//! stored, so the next try writes it (and only once).

use super::*;
use crate::blocks_tests::{engine, ids, pair, texts};

/// Writes to the notes fail (`true`), or work again.
pub(crate) fn full(e: &Engine, on: bool) {
    let sql = if on {
        "CREATE TRIGGER no_blocks BEFORE INSERT ON blocks BEGIN SELECT RAISE(ABORT, 'full'); END;
         CREATE TRIGGER no_cards BEFORE INSERT ON cards BEGIN SELECT RAISE(ABORT, 'full'); END;
         CREATE TRIGGER no_gone BEFORE DELETE ON cards BEGIN SELECT RAISE(ABORT, 'full'); END;"
    } else {
        "DROP TRIGGER no_blocks; DROP TRIGGER no_cards; DROP TRIGGER no_gone;"
    };
    e.with(|s| Ok(s.conn.execute_batch(sql)?)).unwrap();
}

/// The note's texts as they're on the disk.
pub(crate) fn stored(e: &Engine, uid: &str) -> Vec<String> {
    e.with(|s| {
        let id = s.id(uid)?;
        Ok(read_library(&s.conn)?.get(id).map(|d| d.blocks.iter().map(|b| b.text.text.clone()).collect()).unwrap_or_default())
    })
    .unwrap()
}

fn note(e: &Engine) -> (String, Vec<u64>) {
    let uid = e.create_note(None, "SYNC TEST full disk".into()).unwrap();
    e.set_markdown(uid.clone(), "one\n\ntwo".into()).unwrap();
    let b = ids(e, &uid);
    (uid, b)
}

fn plain(t: &str) -> Vec<Run> {
    vec![Run { text: t.into(), bold: false, italic: false, code: false, strike: false, link: None, web: false }]
}

/// Each edit refused once, then tried again: stored, and done once.
#[test]
fn an_edit_tried_again_after_a_failed_save_is_stored_once() {
    type Edit = fn(&Engine, &str, &[u64]) -> Result<(), EngineError>;
    let edits: [(&str, Edit, &[&str]); 7] = [
        ("words", |e, u, b| e.set_block_runs(u.into(), b[0], plain("one more"), Some(plain("one"))).map(|_| ()), &["one more", "two"]),
        ("markdown", |e, u, b| e.set_block_markdown(u.into(), b[0], "one more".into(), Some("one".into())).map(|_| ()), &["one more", "two"]),
        ("whole note", |e, u, _| e.set_markdown(u.into(), "one\n\nthree".into()), &["one", "three"]),
        ("new block", |e, u, b| e.insert_block_after(u.into(), Some(b[0]), "new".into()).map(|_| ()), &["one", "new", "two"]),
        ("return", |e, u, b| e.split_block(u.into(), b[0], 1, 1).map(|_| ()), &["o", "ne", "two"]),
        ("paste", |e, u, b| e.paste_lines(u.into(), b[0], 3, 3, vec!["a".into(), "b".into()]).map(|_| ()), &["one", "a", "b", "two"]),
        ("delete", |e, u, b| e.delete_block(u.into(), b[1]), &["one"]),
    ];
    for (name, edit, want) in edits {
        let e = engine("full-edit");
        let (uid, b) = note(&e);
        full(&e, true);
        assert!(edit(&e, &uid, &b).is_err(), "{name}: said to be saved");
        assert_eq!(texts(&e, &uid), ["one", "two"], "{name}: in memory, not stored");
        assert!(edit(&e, &uid, &b).is_err(), "{name}: the second try said saved, with nothing written");
        full(&e, false);
        edit(&e, &uid, &b).unwrap();
        assert_eq!(stored(&e, &uid), want, "{name}");
        assert_eq!(texts(&e, &uid), want, "{name}");
    }
}

#[test]
fn notes_made_and_deleted_after_a_failed_save_are_so_once() {
    let e = engine("full-notes");
    let (uid, _) = note(&e);
    let blank = e.create_note(None, String::new()).unwrap();
    let count = |e: &Engine| e.tree().unwrap().len();
    full(&e, true);
    assert!(e.create_note(None, "SYNC TEST new".into()).is_err());
    assert!(e.duplicate_note(uid.clone()).is_err());
    assert!(e.delete(uid.clone()).is_err());
    assert!(e.delete_if_blank(blank.clone()).is_err());
    assert_eq!(count(&e), 2);
    full(&e, false);
    e.create_note(None, "SYNC TEST new".into()).unwrap();
    e.duplicate_note(uid.clone()).unwrap();
    assert_eq!(count(&e), 4);
    e.delete(uid).unwrap();
    assert!(e.delete_if_blank(blank).unwrap());
    assert_eq!(count(&e), 2);
}

/// A phone's open line: its save refused, a sync brings the Mac's change
/// of the same words, the save again. Both are kept, on both.
#[test]
fn a_sync_between_the_failed_save_and_the_next_loses_neither() {
    let (phone, mac, pt, uid) = pair();
    let b = ids(&phone, &uid);
    let mut open = phone.open_block_edit(uid.clone(), b[0]).unwrap();
    open.replace(2, 2, " from the phone");
    full(&phone, true);
    assert!(phone.save_block_edit(&mut open).is_err());
    assert_eq!(open.text(), "p1 from the phone", "the open line keeps its words");
    full(&phone, false);
    mac.edit(&uid, 0, "p1 from the Mac");
    mac.edit(&uid, 3, "p4 from the Mac");
    mac.sync();
    phone.sync_via(&pt, true, 800).unwrap();
    phone.save_block_edit(&mut open).unwrap();
    phone.sync_via(&pt, true, 800).unwrap();
    mac.sync();
    let want = ["p1 from the phone", "\u{21b3} also edited on Mac: p1 from the Mac", "p2", "p3", "p4 from the Mac", "p5", "p6"];
    assert_eq!(texts(&phone, &uid), want);
    assert_eq!(stored(&phone, &uid), want);
    assert_eq!(mac.texts(&uid), want);
}

/// The library can't be read again either: the notes stay to look at,
/// nothing is written from them, and it goes on by itself once a read
/// works.
#[test]
fn while_the_library_cant_be_read_again_nothing_is_saved() {
    let e = engine("full-unread");
    let (uid, b) = note(&e);
    let save = || e.set_block_runs(uid.clone(), b[0], plain("one more"), Some(plain("one")));
    let refused = |r: Result<(), EngineError>| assert!(matches!(&r, Err(EngineError::Other { message }) if message == NOT_READ), "{r:?}");
    full(&e, true);
    FAIL_REREADS.with(|f| f.set(true));
    assert!(save().is_err());
    full(&e, false);
    assert_eq!(e.tree().unwrap().len(), 1, "the library is never empty");
    refused(save().map(|_| ()));
    refused(e.create_note(None, "SYNC TEST new".into()).map(|_| ()));
    refused(e.duplicate_note(uid.clone()).map(|_| ()));
    refused(e.set_markdown(uid.clone(), "one\n\nthree".into()));
    refused(e.rename(uid.clone(), "SYNC TEST other".into()));
    refused(e.move_note(uid.clone(), None, None));
    refused(e.delete(uid.clone()));
    refused(e.delete_if_blank(uid.clone()).map(|_| ()));
    refused(e.agent().append_to_note(uid.clone(), "SYNC TEST".into()).map(|_| ()));
    let on_disk: (i64, String) = e.with(|s| Ok(s.conn.query_row("SELECT (SELECT count(*) FROM cards), (SELECT text FROM blocks ORDER BY position LIMIT 1)", [], |r| Ok((r.get(0)?, r.get(1)?)))?)).unwrap();
    assert_eq!(on_disk, (1, "one".into()));
    FAIL_REREADS.with(|f| f.set(false));
    save().unwrap();
    assert_eq!(stored(&e, &uid), ["one more", "two"]);
    assert_eq!(e.tree().unwrap().len(), 1);
}

/// A save that works reads nothing again.
#[test]
fn a_save_that_works_doesnt_read_the_library_again() {
    let e = engine("full-none");
    let (uid, b) = note(&e);
    let before = REREADS.with(|r| r.get());
    e.set_block_runs(uid.clone(), b[0], plain("one more"), Some(plain("one"))).unwrap();
    e.create_note(None, "SYNC TEST new".into()).unwrap();
    e.delete(uid).unwrap();
    assert_eq!(REREADS.with(|r| r.get()), before);
}

/// A sync's batch is stored, then its cursor's write fails: the Mac's
/// words are in memory and told all the same, and an edit here goes on
/// from them, never from what was there before.
#[test]
fn a_batch_stored_before_its_cursor_fails_is_read_and_told() {
    let (phone, mac, pt, uid) = pair();
    let told = std::sync::Arc::new(crate::sync_tests::Told::default());
    phone.set_listener(told.clone());
    mac.edit(&uid, 0, "p1 from the Mac");
    mac.sync();
    let cursor = |sql: &str| phone.with(|s| Ok(s.conn.execute_batch(sql)?)).unwrap();
    cursor("CREATE TRIGGER no_cursor BEFORE INSERT ON meta WHEN NEW.key LIKE '%cursor%' BEGIN SELECT RAISE(ABORT, 'full'); END;");
    assert!(phone.sync_via(&pt, true, 800).is_err());
    assert_eq!(stored(&phone, &uid)[0], "p1 from the Mac", "the batch itself was stored");
    assert_eq!(texts(&phone, &uid)[0], "p1 from the Mac", "and is what the phone shows");
    assert!(told.0.lock().unwrap().contains(&uid));
    cursor("DROP TRIGGER no_cursor;");

    let b = ids(&phone, &uid);
    phone.set_block_runs(uid.clone(), b[1], plain("p2 from the phone"), Some(plain("p2"))).unwrap();
    phone.sync_via(&pt, true, 800).unwrap();
    mac.sync();
    let want = ["p1 from the Mac", "p2 from the phone", "p3", "p4", "p5", "p6"];
    assert_eq!(texts(&phone, &uid), want);
    assert_eq!(mac.texts(&uid), want);
}

/// A sync's batch is stored, then can't be read: the notes stay to look
/// at, a new note isn't written over one of them, and the batch shows
/// once a read works.
#[test]
fn a_batch_that_cant_be_read_back_empties_nothing() {
    let (phone, mac, pt, uid) = pair();
    let notes = phone.tree().unwrap().len();
    mac.edit(&uid, 0, "p1 from the Mac");
    mac.sync();
    FAIL_REREADS.with(|f| f.set(true));
    let round = phone.sync_via(&pt, true, 800);
    let seen = (phone.tree().unwrap().len(), texts(&phone, &uid)[0].clone());
    let new = phone.create_note(None, "SYNC TEST new".into());
    let again = phone.sync_via(&pt, true, 800);
    FAIL_REREADS.with(|f| f.set(false));
    assert!(round.is_err() && again.is_err());
    assert_eq!(seen, (notes, "p1".to_string()));
    assert!(matches!(&new, Err(EngineError::Other { message }) if message == NOT_READ), "{new:?}");
    assert_eq!(texts(&phone, &uid)[0], "p1 from the Mac");
    phone.create_note(None, "SYNC TEST new".into()).unwrap();
    assert_eq!(phone.tree().unwrap().len(), notes + 1);
    phone.sync_via(&pt, true, 800).unwrap();
}

/// A note the ids in memory miss (reading them failed right after it was
/// made): a sync's change of it is read all the same, never its old blocks
/// kept.
#[test]
fn a_synced_change_to_a_note_without_its_id_in_memory_is_read() {
    let (phone, mac, pt, uid) = pair();
    mac.edit(&uid, 0, "p1 from the Mac");
    mac.sync();
    phone
        .with(|s| {
            let id = s.id_of.remove(&uid).unwrap();
            s.uid_of.remove(&id);
            Ok(())
        })
        .unwrap();
    phone.sync_via(&pt, true, 800).unwrap();
    assert_eq!(texts(&phone, &uid)[0], "p1 from the Mac");
}

/// Edit as Markdown, saved from what it opened with: refused twice, then
/// written once, merged with what a sync brought from the Mac before the
/// refused save or after it.
#[test]
fn a_whole_note_saved_from_its_base_after_a_refused_save_is_merged_once() {
    for sync_first in [true, false] {
        let (phone, mac, pt, uid) = pair();
        let before = ids(&phone, &uid);
        let base = phone.editor_markdown(uid.clone()).unwrap();
        let ours = base.replace("p1", "p1 from the phone").replace("p3", "p3\n\nnew one\n\nnew two");
        let save = || phone.set_markdown_since(uid.clone(), ours.clone(), Some(base.clone()));
        mac.edit(&uid, 0, "p1 from the Mac");
        mac.edit(&uid, 4, "p5 from the Mac");
        mac.sync();
        if sync_first {
            phone.sync_via(&pt, true, 800).unwrap();
        }
        let shown = texts(&phone, &uid);
        full(&phone, true);
        for _ in 0..2 {
            assert!(save().is_err(), "said to be saved");
            assert_eq!((texts(&phone, &uid), stored(&phone, &uid)), (shown.clone(), shown.clone()));
        }
        full(&phone, false);
        if !sync_first {
            phone.sync_via(&pt, true, 800).unwrap();
        }
        let twins = save().unwrap();
        let want = [
            "p1 from the phone",
            "\u{21b3} also edited on Mac: p1 from the Mac",
            "p2",
            "p3",
            "new one",
            "new two",
            "p4",
            "p5 from the Mac",
            "p6",
        ];
        assert_eq!(texts(&phone, &uid), want, "sync first: {sync_first}");
        assert_eq!(stored(&phone, &uid), want);
        let after = ids(&phone, &uid);
        assert_eq!(twins, [after[1]]);
        assert_eq!([after[0], after[2], after[3], after[6], after[7], after[8]], before[..], "the blocks keep their ids");
        phone.sync_via(&pt, true, 800).unwrap();
        mac.sync();
        assert_eq!(mac.texts(&uid), want);
        assert_eq!(texts(&phone, &uid), want);
    }
}

/// Undo after a refused save: the steps are all still there, going back to
/// the stored words needs no save, and nothing is kept twice.
#[test]
fn undo_goes_on_after_a_refused_save() {
    let e = engine("full-undo");
    let (uid, b) = note(&e);
    let mut open = e.open_block_edit(uid.clone(), b[0]).unwrap();
    open.replace(3, 3, " more");
    full(&e, true);
    for _ in 0..2 {
        assert!(e.save_block_edit(&mut open).is_err());
        assert!(e.block_edit_current(&open).unwrap(), "a refused save taken for another device's change");
    }
    assert!(open.undo());
    assert_eq!(open.text(), "one");
    e.save_block_edit(&mut open).unwrap();
    full(&e, false);
    assert!(open.redo());
    e.save_block_edit(&mut open).unwrap();
    assert_eq!(stored(&e, &uid), ["one more", "two"]);
    assert!(open.undo());
    e.save_block_edit(&mut open).unwrap();
    assert_eq!(stored(&e, &uid), ["one", "two"]);
    assert_eq!(texts(&e, &uid), ["one", "two"]);
}

/// The same with the library not read again either: the open line keeps
/// its words and its steps until a read works.
#[test]
fn undo_goes_on_once_the_library_is_read_again() {
    let e = engine("full-undo-unread");
    let (uid, b) = note(&e);
    let mut open = e.open_block_edit(uid.clone(), b[0]).unwrap();
    open.replace(3, 3, " more");
    full(&e, true);
    FAIL_REREADS.with(|f| f.set(true));
    assert!(e.save_block_edit(&mut open).is_err());
    full(&e, false);
    assert!(e.save_block_edit(&mut open).is_err(), "saved from notes that may not be the stored ones");
    assert_eq!((open.text().as_str(), open.can_undo()), ("one more", true));
    FAIL_REREADS.with(|f| f.set(false));
    assert!(e.block_edit_current(&open).unwrap());
    assert!(open.undo());
    e.save_block_edit(&mut open).unwrap();
    assert_eq!(stored(&e, &uid), ["one", "two"]);
}
