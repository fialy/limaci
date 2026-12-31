//! Words a save refused aren't lost to a sync round or to a quit that
//! can't ask. Saves are made to fail by a test hook, the round's own
//! connection isn't; made-up notes in a test folder.

use crate::app::Workspace;
use crate::persistence::{TestFail, fail_saves_for_test, load, save_changes};
use crate::phone::Round;
use crate::phone_harness_tests::{mac_round, note_from_phone, open, pair_phone, stop_hub};
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::editor::{Pos, Sel};
use learning_skills_core::{BlockKind, DocId, RichText};

pub(crate) fn fail() {
    fail_saves_for_test(Some(TestFail::Save("database is locked".into())));
}

fn show(ws: &Entity<Workspace>, id: DocId, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| ws.open(id, window, cx));
    cx.run_until_parked();
}

/// Types at the start of the open note, and lets the app save (or not),
/// without letting a round that's under way finish.
pub(crate) fn type_in(ws: &Entity<Workspace>, text: &str, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, _| {
            let block = ed.core.doc.blocks[0].id;
            ed.core.sel = Some(Sel::caret(Pos { block, offset: 0 }));
            ed.core.insert(text);
        });
        ws.flush_current(cx);
    });
}

fn words(lib: &learning_skills_core::Library, id: DocId) -> String {
    lib.get(id).map(|d| d.blocks.iter().map(|b| b.text.text.as_str()).collect::<Vec<_>>().join("\n")).unwrap_or_default()
}

fn in_app(ws: &Entity<Workspace>, id: DocId, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| words(ws.lib(cx), id))
}

fn stored(id: DocId) -> String {
    words(&load().expect("the test library"), id)
}

fn shown(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks.iter().map(|b| b.text.text.as_str()).collect::<Vec<_>>().join("\n"))
}

/// What a round's apply does on disk, on a connection of its own (what
/// goes through the app's saves counts as saved here).
fn on_disk<R>(f: impl FnOnce(&mut learning_skills_core::Library) -> R) -> R {
    fail_saves_for_test(None);
    let mut disk = load().expect("the test library");
    let r = f(&mut disk);
    let conn = crate::persistence::open().expect("the test library");
    learning_skills_store::save_changes_in(&conn, &mut disk, 1).expect("written");
    r
}

/// `id`'s last paragraph becomes `text` on disk.
pub(crate) fn change_on_disk(id: DocId, text: &str) {
    on_disk(|disk| {
        let mut doc = disk.get(id).cloned().expect("the note");
        doc.blocks.last_mut().unwrap().text = RichText::plain(text);
        disk.set_doc(id, doc);
    });
}

/// A round under way: started, not over (nothing runs until parked).
fn start_round(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let hub = crate::phone::test_hub();
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| s.phone_hub = Some(hub));
        ws.sync_with_phones(cx);
    });
}

/// That round is over, with `from`'s bodies from the iPhone.
fn end_round(ws: &Entity<Workspace>, from: &[DocId], cx: &mut VisualTestContext) {
    let round = Round { changed: true, from: from.iter().map(|&d| (d, "iPhone".into())).collect(), ..Round::default() };
    ws.update(cx, |ws, cx| ws.after_phone_sync(round, cx));
}

fn titled(lib: &learning_skills_core::Library, title: &str) -> Vec<DocId> {
    lib.card_states().into_iter().filter(|(_, c)| c.title == title).map(|(d, _)| d).collect()
}

/// Two notes of two paragraphs, stored; the first is open.
pub(crate) fn two_notes(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (DocId, DocId) {
    let ids = ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| {
            let mut make = |title: &str| {
                let id = s.library.create_note(title, None).unwrap();
                let blocks = learning_skills_core::format::markdown::from_markdown("first\n\nsecond");
                s.library.get_mut(id).unwrap().blocks = blocks;
                s.library.mark_dirty(id);
                id
            };
            let ids = (make("SYNC TEST one"), make("SYNC TEST two"));
            save_changes(&mut s.library);
            ids
        })
    });
    // Block ids as stored.
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.library = load().unwrap()));
    show(ws, ids.0, cx);
    ids
}

fn wait(secs: u64, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(std::time::Duration::from_secs(secs));
    cx.run_until_parked();
}

/// A save fails, then a phone's change to another note comes: the words
/// stay, and once saves work both are stored.
#[gpui::test]
fn a_round_after_a_failed_save_keeps_the_words(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("unsaved-round");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let phone = pair_phone(&ws, &dir, cx);
    let (id, uid) = note_from_phone(&phone, "SYNC TEST phone", "from the phone", &ws, cx);
    let (mine, _) = two_notes(&ws, cx);
    mac_round(&ws, cx);
    fail();
    type_in(&ws, "Typed here. ", cx);
    phone.engine.set_markdown(uid, "changed on the phone".into()).unwrap();
    phone.sync();
    ws.update(cx, |ws, cx| ws.sync_with_phones(cx));
    cx.run_until_parked();
    assert!(in_app(&ws, mine, cx).starts_with("Typed here. "), "kept in the app");
    assert!(shown(&ws, cx).starts_with("Typed here. "), "and on screen");
    fail_saves_for_test(None);
    mac_round(&ws, cx);
    assert!(stored(mine).starts_with("Typed here. "), "saved once saves work");
    assert_eq!(in_app(&ws, id, cx), "changed on the phone", "and the phone's change is in");
    assert!(shown(&ws, cx).starts_with("Typed here. "));
    stop_hub(&ws, cx);
}

/// The save fails while a round is under way that changes the same note:
/// both sides' words are kept, in the app now and stored later; and a note
/// that isn't waiting shows its new text at once.
#[gpui::test]
fn a_save_that_fails_during_a_round_loses_neither_side(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("unsaved-mid-round");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let (id, other) = two_notes(&ws, cx);
    let hub = crate::phone::test_hub();
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| s.phone_hub = Some(hub));
        ws.sync_with_phones(cx);
    });
    change_on_disk(id, "second, from the iPhone");
    change_on_disk(other, "other, from the iPhone");
    fail();
    type_in(&ws, "Typed here. ", cx);
    let round = Round { changed: true, from: vec![(id, "iPhone".into()), (other, "iPhone".into())], ..Round::default() };
    ws.update(cx, |ws, cx| ws.after_phone_sync(round, cx));
    for (what, now) in [("in the app", in_app(&ws, id, cx)), ("on screen", shown(&ws, cx))] {
        assert!(now.starts_with("Typed here. first") && now.contains("second, from the iPhone"), "{what}: {now}");
    }
    assert!(in_app(&ws, other, cx).contains("other, from the iPhone"), "a note that isn't waiting");
    fail_saves_for_test(None);
    cx.run_until_parked();
    wait(11, cx);
    let now = stored(id);
    assert!(now.starts_with("Typed here. first") && now.contains("second, from the iPhone"), "stored: {now}");
    assert!(stored(other).contains("other, from the iPhone"));
    stop_hub(&ws, cx);
}

/// The first table of `d`, as its cells' words.
fn cells(d: &learning_skills_core::Document) -> Vec<Vec<String>> {
    let table = d.blocks.iter().find_map(|b| if let BlockKind::Table(t) = &b.kind { Some(t) } else { None }).expect("a table");
    table.rows.iter().map(|r| r.iter().map(|c| c.text.text.clone()).collect()).collect()
}

/// The same in a table: words waiting in one cell and the iPhone's in
/// another are both kept, and so are both versions of a cell typed in on
/// both, in the app and on screen at once and stored later.
#[gpui::test]
fn unsaved_words_in_a_table_and_the_phones_other_cell_are_both_kept(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("unsaved-table");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let (_, id) = two_notes(&ws, cx);
    let md = "| Item | Count | Where |\n|---|---|---|\n| apples | 3 | market |\n| bread | 1 | bakery |";
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| {
            s.library.get_mut(id).unwrap().blocks = learning_skills_core::format::markdown::from_markdown(md);
            s.library.mark_dirty(id);
            save_changes(&mut s.library);
            s.library = load().unwrap();
        })
    });
    show(&ws, id, cx);
    start_round(&ws, cx);
    on_disk(|disk| {
        let mut doc = disk.get(id).cloned().expect("the note");
        let table = doc.blocks.iter_mut().find_map(|b| if let BlockKind::Table(t) = &mut b.kind { Some(t) } else { None }).expect("a table");
        table.rows[2][1].text = RichText::plain("9");
        table.rows[2][2].text = RichText::plain("corner shop");
        disk.set_doc(id, doc);
    });
    fail();
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, _| {
            ed.core.ensure_cell_ids();
            let at = |ed: &crate::editor::Editor, r: usize, c: usize| {
                ed.core.doc.blocks.iter().find_map(|b| if let BlockKind::Table(t) = &b.kind { Some(t.rows[r][c].id) } else { None }).expect("a table")
            };
            for (r, c, text) in [(1, 0, "red "), (2, 2, "old ")] {
                ed.core.sel = Some(Sel::caret(Pos { block: at(ed, r, c), offset: 0 }));
                ed.core.insert(text);
            }
        });
        ws.flush_current(cx);
    });
    let typed = ws.read_with(cx, |ws, cx| cells(&ws.editor.read(cx).core.doc));
    assert_eq!((typed[1][0].as_str(), typed[2][2].as_str()), ("red apples", "old bakery"), "typed in the cells");
    assert_eq!(cells(load().unwrap().get(id).unwrap())[1][0], "apples", "and refused");
    end_round(&ws, &[id], cx);
    let check = |what: &str, now: Vec<Vec<String>>| {
        assert_eq!((now.len(), &now[0][..], &now[1][..]), (3, &["Item", "Count", "Where"].map(String::from)[..], &["red apples", "3", "market"].map(String::from)[..]), "{what}");
        assert_eq!((now[2][0].as_str(), now[2][1].as_str()), ("bread", "9"), "{what}: the iPhone's cell");
        let both = &now[2][2];
        assert!(both.starts_with("old bakery") && both.contains("also edited on iPhone: corner shop"), "{what}: {both}");
    };
    check("in the app", ws.read_with(cx, |ws, cx| cells(ws.lib(cx).get(id).unwrap())));
    check("on screen", ws.read_with(cx, |ws, cx| cells(&ws.editor.read(cx).core.doc)));
    fail_saves_for_test(None);
    cx.run_until_parked();
    wait(11, cx);
    check("stored", cells(load().unwrap().get(id).unwrap()));
    stop_hub(&ws, cx);
}

/// The same for a note opened only after the round began, and the phone's
/// new title for it stays.
#[gpui::test]
fn a_note_opened_during_the_round_is_merged_too(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("unsaved-opened-late");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let (_, other) = two_notes(&ws, cx);
    start_round(&ws, cx);
    change_on_disk(other, "second, from the iPhone");
    on_disk(|disk| disk.set_title(other, "SYNC TEST renamed"));
    fail();
    ws.update_in(cx, |ws, window, cx| ws.open(other, window, cx));
    type_in(&ws, "Typed here. ", cx);
    end_round(&ws, &[other], cx);
    fail_saves_for_test(None);
    cx.run_until_parked();
    wait(11, cx);
    let disk = load().unwrap();
    assert!(words(&disk, other).starts_with("Typed here. first") && words(&disk, other).contains("second, from the iPhone"), "{}", words(&disk, other));
    assert_eq!(disk.get(other).unwrap().title.text, "SYNC TEST renamed");
    stop_hub(&ws, cx);
}

/// A new note here and one from the phone get the same id: both stay.
#[gpui::test]
fn a_new_note_here_never_takes_the_phones_new_notes_place(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("unsaved-new-id");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    two_notes(&ws, cx);
    start_round(&ws, cx);
    fail();
    let ours = ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| {
            let id = s.library.create_note("SYNC TEST ours", None).unwrap();
            s.library.get_mut(id).unwrap().blocks = learning_skills_core::format::markdown::from_markdown("our words");
            save_changes(&mut s.library);
            id
        })
    });
    let theirs = on_disk(|disk| {
        disk.reserve_ids_through(ours.0 - 1);
        let id = disk.create_note("SYNC TEST theirs", None).unwrap();
        disk.get_mut(id).unwrap().blocks = learning_skills_core::format::markdown::from_markdown("their words");
        id
    });
    assert_eq!(ours, theirs, "the clash this is about");
    fail();
    ws.update_in(cx, |ws, window, cx| ws.open(ours, window, cx));
    end_round(&ws, &[], cx);
    assert_eq!(shown(&ws, cx), "our words", "the open note is still ours");
    fail_saves_for_test(None);
    cx.run_until_parked();
    wait(11, cx);
    let disk = load().unwrap();
    let (a, b) = (titled(&disk, "SYNC TEST theirs"), titled(&disk, "SYNC TEST ours"));
    assert_eq!((a.len(), b.len()), (1, 1));
    assert_eq!((words(&disk, a[0]).as_str(), words(&disk, b[0]).as_str()), ("their words", "our words"));
    stop_hub(&ws, cx);
}

/// A note deleted on the phone while words here wait: they're kept once,
/// as a new note that shows, and the deleted one doesn't come back. It
/// had a lock of its own: the new one has it, saved or not.
#[gpui::test]
fn words_of_a_note_deleted_there_are_kept_once_and_stay_locked(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("unsaved-deleted");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let (id, _) = two_notes(&ws, cx);
    crate::persistence::with_conn(|c| crate::ai_lock::lock_new_in(c, &[id]).unwrap());
    start_round(&ws, cx);
    on_disk(|disk| disk.remove(id));
    fail();
    type_in(&ws, "Typed here. ", cx);
    end_round(&ws, &[], cx);
    let copy = ws.read_with(cx, |ws, _| ws.current.expect("a note is shown"));
    assert!(shown(&ws, cx).starts_with("Typed here. "));
    assert!(!crate::ai_lock::access().unwrap().visible(copy), "locked before it's saved");
    fail();
    type_in(&ws, "More. ", cx);
    fail_saves_for_test(None);
    cx.run_until_parked();
    wait(11, cx);
    let disk = load().unwrap();
    let kept = titled(&disk, "SYNC TEST one");
    assert_eq!(kept.len(), 1, "one note, not two");
    assert!(words(&disk, kept[0]).starts_with("More. Typed here. "));
    assert!(!crate::ai_lock::access().unwrap().visible(kept[0]), "and after");
    stop_hub(&ws, cx);
}

/// A delete here that waits doesn't take words the phone just wrote, and a
/// note the phone moved stays where the phone put it.
#[gpui::test]
fn a_waiting_delete_or_old_place_never_wins(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("unsaved-tree");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let (id, other) = two_notes(&ws, cx);
    let gone = on_disk(|disk| disk.create_note("SYNC TEST three", None).unwrap());
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.library = load().unwrap()));
    start_round(&ws, cx);
    on_disk(|disk| {
        disk.get_mut(gone).unwrap().blocks = learning_skills_core::format::markdown::from_markdown("written on the iPhone");
        assert!(disk.move_doc(id, Some(other), 0));
    });
    fail();
    type_in(&ws, "Typed here. ", cx);
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| {
            s.library.remove(gone);
            save_changes(&mut s.library);
        })
    });
    end_round(&ws, &[gone], cx);
    fail_saves_for_test(None);
    cx.run_until_parked();
    wait(11, cx);
    let disk = load().unwrap();
    assert_eq!(words(&disk, gone), "written on the iPhone");
    assert_eq!(disk.parent(id), Some(other), "where the phone put it");
    assert!(words(&disk, id).starts_with("Typed here. "));
    stop_hub(&ws, cx);
}

/// Saved during the round, then a save refused: the note made since isn't
/// made twice, and what was typed after the save is one text, not two.
#[gpui::test]
fn what_was_saved_during_the_round_isnt_doubled(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("unsaved-after-saved");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let (id, _) = two_notes(&ws, cx);
    start_round(&ws, cx);
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| {
            s.library.create_note("SYNC TEST made since", None).unwrap();
            save_changes(&mut s.library);
        })
    });
    type_in(&ws, "Hello ", cx);
    assert!(stored(id).starts_with("Hello first"), "this one is saved");
    fail();
    type_in(&ws, "Well, ", cx);
    end_round(&ws, &[], cx);
    fail_saves_for_test(None);
    cx.run_until_parked();
    wait(11, cx);
    let disk = load().unwrap();
    assert_eq!(titled(&disk, "SYNC TEST made since").len(), 1);
    assert_eq!(words(&disk, id), "Well, Hello first\nsecond");
    stop_hub(&ws, cx);
}

/// A new note here whose title is being typed when the phone's note takes
/// its id: the title goes to ours. A link to it still finds it.
#[gpui::test]
fn a_title_being_typed_stays_with_its_note(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("unsaved-renaming");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    two_notes(&ws, cx);
    start_round(&ws, cx);
    fail();
    let (ours, slug) = ws.update(cx, |ws, cx| {
        let id = ws.shared.update(cx, |s, _| {
            let id = s.library.create_note("SYNC TEST ours", None).unwrap();
            s.pinned.push(id);
            id
        });
        ws.renaming = Some(id);
        (id, ws.lib(cx).slug(id).unwrap().to_string())
    });
    let theirs = on_disk(|disk| {
        disk.reserve_ids_through(ours.0 - 1);
        disk.create_note("SYNC TEST theirs", None).unwrap()
    });
    assert_eq!(ours, theirs, "the clash this is about");
    fail();
    end_round(&ws, &[], cx);
    ws.read_with(cx, |ws, cx| {
        let id = ws.renaming.expect("still being typed");
        assert_eq!(ws.lib(cx).get(id).unwrap().title.text, "SYNC TEST ours");
        assert_eq!(ws.lib(cx).id_for_slug(&slug), Some(id));
        assert_eq!(ws.lib(cx).get(theirs).unwrap().title.text, "SYNC TEST theirs");
        assert_eq!(crate::persistence::read_meta("sidebar.pinned"), Some(id.0.to_string()), "pinned after a relaunch too");
    });
    fail_saves_for_test(None);
    stop_hub(&ws, cx);
}

/// The round deletes a note with words waiting and gives its id to a new
/// note: the words don't go into that one, and stay locked.
#[gpui::test]
fn a_deleted_notes_id_given_to_another_keeps_them_apart(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("unsaved-id-reused");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let (_, id) = two_notes(&ws, cx);
    show(&ws, id, cx);
    crate::persistence::with_conn(|c| crate::ai_lock::lock_new_in(c, &[id]).unwrap());
    start_round(&ws, cx);
    fail();
    type_in(&ws, "Typed here. ", cx);
    on_disk(|disk| disk.remove(id));
    let theirs = on_disk(|disk| {
        let id = disk.create_note("SYNC TEST theirs", None).unwrap();
        disk.get_mut(id).unwrap().blocks = learning_skills_core::format::markdown::from_markdown("their words");
        id
    });
    assert_eq!(theirs, id, "the reuse this is about");
    fail();
    end_round(&ws, &[theirs], cx);
    let copy = ws.read_with(cx, |ws, _| ws.current.expect("a note is shown"));
    assert_ne!(copy, theirs);
    assert!(shown(&ws, cx).starts_with("Typed here. first"), "{}", shown(&ws, cx));
    assert!(!crate::ai_lock::access().unwrap().visible(copy), "locked before it's saved");
    fail_saves_for_test(None);
    cx.run_until_parked();
    wait(11, cx);
    let disk = load().unwrap();
    let (a, b) = (titled(&disk, "SYNC TEST theirs"), titled(&disk, "SYNC TEST two"));
    assert_eq!((a.len(), b.len()), (1, 1));
    assert_eq!((words(&disk, a[0]).as_str(), words(&disk, b[0]).as_str()), ("their words", "Typed here. first\nsecond"));
    assert!(!crate::ai_lock::access().unwrap().visible(b[0]), "and after");
    stop_hub(&ws, cx);
}

/// Saved with a space at the end, which isn't stored, then a save refused:
/// nobody else edited it, so there's one paragraph.
#[gpui::test]
fn a_space_at_the_end_isnt_another_devices_edit(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("unsaved-space");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let (id, _) = two_notes(&ws, cx);
    start_round(&ws, cx);
    let at_end = |ws: &Entity<Workspace>, text: &str, cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| {
            ws.editor.update(cx, |ed, _| {
                let b = &ed.core.doc.blocks[0];
                ed.core.sel = Some(Sel::caret(Pos { block: b.id, offset: b.text.text.len() }));
                ed.core.insert(text);
            });
            ws.flush_current(cx);
        });
    };
    at_end(&ws, " hello ", cx);
    fail();
    at_end(&ws, "world", cx);
    end_round(&ws, &[], cx);
    fail_saves_for_test(None);
    cx.run_until_parked();
    wait(11, cx);
    assert_eq!(stored(id), "first hello world\nsecond");
    // The same with the phone editing that paragraph, and typing here only
    // in the other one.
    at_end(&ws, " ", cx);
    start_round(&ws, cx);
    on_disk(|disk| {
        let mut doc = disk.get(id).cloned().unwrap();
        doc.blocks[0].text = RichText::plain("from the iPhone");
        disk.set_doc(id, doc);
    });
    fail();
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, _| {
            let block = ed.core.doc.blocks[1].id;
            ed.core.sel = Some(Sel::caret(Pos { block, offset: 0 }));
            ed.core.insert("the ");
        });
        ws.flush_current(cx);
    });
    end_round(&ws, &[id], cx);
    fail_saves_for_test(None);
    cx.run_until_parked();
    wait(11, cx);
    assert_eq!(stored(id), "from the iPhone\nthe second");
    stop_hub(&ws, cx);
}

/// A round that applied something and then failed: what it brought shows,
/// so typing doesn't go over it. One that applied nothing reads nothing.
#[gpui::test]
fn a_round_that_failed_late_shows_what_it_brought(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("round-failed-late");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let (id, _) = two_notes(&ws, cx);
    let hub = crate::phone::test_hub();
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| s.phone_hub = Some(hub));
        ws.sync_with_phones(cx);
    });
    let cuts = crate::persistence::read_meta(crate::phone::CHAT_CUT_KEY);
    let loads = crate::persistence::LOADS.with(|l| l.get());
    ws.update(cx, |ws, cx| ws.after_round(Err("offline".into()), cuts.clone(), cx));
    assert_eq!(crate::persistence::LOADS.with(|l| l.get()), loads, "nothing applied, nothing read");
    ws.update(cx, |ws, cx| ws.sync_with_phones(cx));
    change_on_disk(id, "second, from the iPhone");
    crate::persistence::write_meta(learning_skills_store::log::META_CURSOR, "987654");
    ws.update(cx, |ws, cx| ws.after_round(Err("a picture couldn't be read".into()), cuts, cx));
    assert!(shown(&ws, cx).contains("second, from the iPhone"), "on screen: {}", shown(&ws, cx));
    type_in(&ws, "Typed after. ", cx);
    let now = stored(id);
    assert!(now.starts_with("Typed after. ") && now.contains("second, from the iPhone"), "{now}");
    stop_hub(&ws, cx);
}

/// A real round that stored what the iPhone wrote, and then couldn't write
/// how far it read (a full disk): it's shown at once, and typing goes on
/// from it, never from the text before.
#[gpui::test]
fn a_round_that_stored_a_change_but_not_its_place_shows_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("round-no-cursor");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let phone = pair_phone(&ws, &dir, cx);
    let (id, uid) = note_from_phone(&phone, "SYNC TEST cut off", "first\n\nsecond", &ws, cx);
    show(&ws, id, cx);
    phone.engine.set_markdown(uid.clone(), "first\n\nsecond, from the iPhone".into()).unwrap();
    phone.sync();
    let sql = |sql: &str| crate::persistence::open().unwrap().execute_batch(sql).unwrap();
    sql("CREATE TRIGGER no_cursor BEFORE INSERT ON meta WHEN NEW.key LIKE '%cursor%' BEGIN SELECT RAISE(ABORT, 'full'); END;");
    ws.update(cx, |ws, cx| ws.sync_with_phones(cx));
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, cx| ws.sh(cx).phone_hub.as_ref().unwrap().error.is_some()), "the round failed");
    assert!(stored(id).contains("second, from the iPhone"), "and had stored it: {}", stored(id));
    assert!(shown(&ws, cx).contains("second, from the iPhone"), "on screen: {}", shown(&ws, cx));
    sql("DROP TRIGGER no_cursor;");
    type_in(&ws, "Typed after. ", cx);
    let both = "Typed after. first\nsecond, from the iPhone";
    assert_eq!(stored(id), both);
    mac_round(&ws, cx);
    phone.sync();
    assert_eq!(stored(id), both);
    let there = phone.engine.markdown(uid).unwrap();
    assert!(there.starts_with("Typed after. first") && there.contains("second, from the iPhone"), "{there}");
    stop_hub(&ws, cx);
}

/// The same in a round that goes on and succeeds: one whose first pull,
/// before the push, stored the change and not its place. The second pull
/// finds the change applied already; the round still tells of it.
#[gpui::test]
fn a_round_that_recovers_still_shows_what_its_first_pull_stored(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = crate::persistence::TestDir::new("round-recovers");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let phone = pair_phone(&ws, &dir, cx);
    let (id, uid) = note_from_phone(&phone, "SYNC TEST recovers", "first\n\nsecond", &ws, cx);
    let (other, _) = note_from_phone(&phone, "SYNC TEST other", "x", &ws, cx);
    show(&ws, id, cx);
    let sql = |sql: &str| crate::persistence::open().unwrap().execute_batch(sql).unwrap();
    let rename = |title: &str, cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| {
            ws.shared.update(cx, |s, _| {
                s.library.set_title(other, title);
                crate::persistence::save_changes(&mut s.library);
            })
        })
    };
    // Ours goes up, and isn't read back: the next round pulls first.
    rename("SYNC TEST other, once", cx);
    sql("CREATE TRIGGER no_cursor BEFORE INSERT ON meta WHEN NEW.key LIKE '%cursor%' BEGIN SELECT RAISE(ABORT, 'full'); END;");
    ws.update(cx, |ws, cx| ws.sync_with_phones(cx));
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, cx| ws.sh(cx).phone_hub.as_ref().unwrap().error.is_some()), "the round failed");
    // The place can't be written until ours is pushed: the first pull fails
    // there, the second doesn't.
    sql("DROP TRIGGER no_cursor;
         CREATE TRIGGER no_cursor BEFORE INSERT ON meta WHEN NEW.key LIKE '%cursor%' AND EXISTS (SELECT 1 FROM pending_changes WHERE pushed = 0)
         BEGIN SELECT RAISE(ABORT, 'full'); END;");
    phone.engine.set_markdown(uid, "first\n\nsecond, from the iPhone".into()).unwrap();
    phone.sync();
    rename("SYNC TEST other, twice", cx);
    mac_round(&ws, cx);
    sql("DROP TRIGGER no_cursor;");
    assert!(stored(id).contains("second, from the iPhone"), "stored: {}", stored(id));
    assert!(shown(&ws, cx).contains("second, from the iPhone"), "on screen: {}", shown(&ws, cx));
    type_in(&ws, "Typed after. ", cx);
    assert_eq!(stored(id), "Typed after. first\nsecond, from the iPhone");
    stop_hub(&ws, cx);
}

/// The notes in an account that can't be reached: a round starts and ends
/// as the test says.
pub(crate) fn in_an_account(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    use crate::account_client::{MemoryTokens, Saved, keep};
    let at = "http://127.0.0.1:1".to_string();
    let tokens = std::sync::Arc::new(MemoryTokens::default());
    keep(tokens.as_ref(), &Saved { server: at.clone(), email: "sam@example.org".into(), device_id: "mac".into(), token: "t".into(), user_id: "u".into(), library_id: "lib".into(), deleting: false }).unwrap();
    cx.update(|_, cx| {
        cx.set_global(crate::packs_ui::Backend {
            server: Some(at.clone()),
            api: std::sync::Arc::new(learning_skills_net::account::HttpAccount::new(&at)),
            tokens,
            packs: std::sync::Arc::new(learning_skills_net::packs::HttpPacks::new("https://packs.invalid")),
        });
    });
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.account_sync.place = crate::account_sync::Place::Account));
}

pub(crate) fn syncing(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    ws.read_with(cx, |ws, cx| ws.sh(cx).account_sync.syncing)
}

/// With an account as with the hub: no round over words that can't be
/// saved, both sides' words after a save that failed during one, and what a
/// round that failed late brought is shown.
#[gpui::test]
fn a_round_with_the_account_loses_no_words_either(cx: &mut TestAppContext) {
    use crate::account_sync::Failed;
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("unsaved-account");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let (id, other) = two_notes(&ws, cx);
    in_an_account(&ws, cx);
    let cuts = crate::persistence::read_meta(crate::phone::CHAT_CUT_KEY);

    fail();
    type_in(&ws, "Unsaved. ", cx);
    ws.update(cx, |ws, cx| ws.sync_with_account(cx));
    assert!(!syncing(&ws, cx) && ws.read_with(cx, |ws, cx| ws.sh(cx).account_sync.error.is_some()), "refused, and said");
    fail_saves_for_test(None);

    ws.update(cx, |ws, cx| ws.sync_with_account(cx));
    assert!(syncing(&ws, cx));
    change_on_disk(id, "second, from the iPhone");
    fail();
    type_in(&ws, "Typed here. ", cx);
    let round = Round { changed: true, from: vec![(id, "iPhone".into())], ..Round::default() };
    // (The merge asks for another round, refused while saves fail.)
    ws.update(cx, |ws, cx| ws.after_account_round(Ok(round), cuts.clone(), cx));
    let now = shown(&ws, cx);
    assert!(now.starts_with("Typed here. Unsaved. first") && now.contains("second, from the iPhone"), "{now}");
    fail_saves_for_test(None);
    cx.run_until_parked();
    wait(11, cx);
    assert!(stored(id).starts_with("Typed here. ") && stored(id).contains("second, from the iPhone"), "{}", stored(id));

    show(&ws, other, cx);
    ws.update(cx, |ws, cx| ws.sync_with_account(cx));
    assert!(syncing(&ws, cx));
    change_on_disk(other, "late, from the iPhone");
    crate::persistence::write_meta(learning_skills_store::log::META_CURSOR, "987654");
    ws.update(cx, |ws, cx| ws.after_account_round(Err(Failed::Said("a file".into())), cuts, cx));
    assert!(shown(&ws, cx).contains("late, from the iPhone"), "on screen: {}", shown(&ws, cx));
    type_in(&ws, "Typed after. ", cx);
    assert!(stored(other).starts_with("Typed after. ") && stored(other).contains("late, from the iPhone"), "{}", stored(other));
}

/// The same with an account: a change stored, its place not.
#[gpui::test]
fn an_account_round_that_stored_a_change_but_not_its_place_shows_it(cx: &mut TestAppContext) {
    use crate::account_sync::Failed;
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("account-no-cursor");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let (id, _) = two_notes(&ws, cx);
    in_an_account(&ws, cx);
    let cuts = crate::persistence::read_meta(crate::phone::CHAT_CUT_KEY);
    ws.update(cx, |ws, cx| ws.sync_with_account(cx));
    assert!(syncing(&ws, cx));
    // As a batch is applied: the note, and that its change was.
    change_on_disk(id, "second, from the iPhone");
    crate::persistence::open().unwrap().execute("INSERT INTO applied_changes(change_id) VALUES ('from-the-iphone')", []).unwrap();
    ws.update(cx, |ws, cx| ws.after_account_round(Err(Failed::Said("the disk is full".into())), cuts, cx));
    assert!(shown(&ws, cx).contains("second, from the iPhone"), "on screen: {}", shown(&ws, cx));
    type_in(&ws, "Typed after. ", cx);
    assert!(stored(id).starts_with("Typed after. ") && stored(id).contains("second, from the iPhone"), "{}", stored(id));
}

/// The hub's clock (every few seconds) doesn't drive the account's rounds,
/// and nothing syncs beside a move.
#[gpui::test]
fn the_account_is_asked_by_its_own_clock_only(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("account-clock");
    let (ws, cx) = open(cx);
    in_an_account(&ws, cx);
    let hub = crate::phone::test_hub();
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| s.phone_hub = Some(hub));
        ws.hub_tick(cx);
    });
    assert!(!syncing(&ws, cx));
    ws.update(cx, |ws, cx| ws.sync_with_phones(cx));
    assert!(syncing(&ws, cx), "asked for: at once");
    stop_hub(&ws, cx);
}

/// The window a round began in closes before it's over: another ends it,
/// with the hub and with an account, and what's typed there stays.
#[gpui::test]
fn a_round_whose_window_closed_is_ended_by_another(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("round-window-closed");
    fail_saves_for_test(None);
    let (mut second, mut third) = (cx.clone(), cx.clone());
    let (keep, cx) = open(cx);
    let (id, _) = two_notes(&keep, cx);
    let under_way = |cx: &mut VisualTestContext| keep.read_with(cx, |ws, cx| ws.sh(cx).round_under_way());

    let (closing, ccx) = second.add_window_view(Workspace::new_in);
    ccx.run_until_parked();
    start_round(&closing, ccx);
    assert!(under_way(cx));
    change_on_disk(id, "second, from the iPhone");
    crate::persistence::write_meta(learning_skills_store::log::META_CURSOR, "987654");
    drop(closing);
    ccx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(!under_way(cx), "with the hub");
    type_in(&keep, "Typed after. ", cx);
    assert!(stored(id).starts_with("Typed after. "), "{}", stored(id));
    stop_hub(&keep, cx);

    // (A new window reads where the notes sync: the account comes after.)
    let (closing, ccx) = third.add_window_view(Workspace::new_in);
    ccx.run_until_parked();
    in_an_account(&keep, cx);
    closing.update(ccx, |ws, cx| ws.sync_with_account(cx));
    assert!(under_way(cx));
    drop(closing);
    ccx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(!under_way(cx), "with the account");
    assert!(keep.read_with(cx, |ws, cx| ws.sh(cx).account_sync.error.is_some()), "and says it couldn't reach it");
}

/// Quit from the Dock or logging out can't ask: what a save refused is
/// tried once more on the way out.
#[gpui::test]
fn a_quit_that_can_t_ask_saves_once_more(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("unsaved-quit");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let (id, _) = two_notes(&ws, cx);
    fail();
    type_in(&ws, "Typed here. ", cx);
    assert!(!stored(id).contains("Typed here."), "refused");
    fail_saves_for_test(None);
    cx.cx.app.borrow_mut().shutdown();
    assert!(stored(id).starts_with("Typed here. "), "saved on the way out");
}

/// "Quit Without Them" means it: nothing is tried again.
#[gpui::test]
fn quit_without_them_saves_nothing_more(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = crate::persistence::TestDir::new("unsaved-quit-without");
    fail_saves_for_test(None);
    let (ws, cx) = open(cx);
    let (id, _) = two_notes(&ws, cx);
    fail();
    type_in(&ws, "Typed here. ", cx);
    ws.update_in(cx, |ws, window, cx| ws.before_leaving(window, cx, |_, _| {}));
    cx.simulate_prompt_answer(crate::save_health::QUIT_WITHOUT);
    cx.run_until_parked();
    fail_saves_for_test(None);
    cx.cx.app.borrow_mut().shutdown();
    assert!(!stored(id).contains("Typed here."));
}
