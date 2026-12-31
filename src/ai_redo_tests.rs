//! Redo of the AI's changes: the same merge as Undo the other way
//! (`ai_journal::redo_in`), nothing the person wrote ever lost. A
//! temporary library, made-up notes.
use crate::ai_journal::{self, Applying};
use crate::app::Workspace;
use crate::mcp::{Asked, Outcome};
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::{DocId, Document, format::markdown};
use serde_json::{Value, json};

const MARKER: &str = "REDO-FILE-MARKER-52";

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    ai_journal::journal().entries.clear();
    ai_journal::as_at_launch();
    cx.add_window_view(Workspace::new_in)
}

fn note(ws: &Entity<Workspace>, title: &str, md: &str, cx: &mut VisualTestContext) -> DocId {
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let id = sh.library.create_note(title, None).unwrap();
            sh.library.get_mut(id).unwrap().blocks = markdown::from_markdown(md);
            crate::persistence::save_changes(&mut sh.library);
            id
        })
    })
}

fn doc(ws: &Entity<Workspace>, id: DocId, cx: &mut VisualTestContext) -> Document {
    ws.read_with(cx, |ws, cx| ws.lib(cx).get(id).unwrap().clone())
}

fn md(ws: &Entity<Workspace>, id: DocId, cx: &mut VisualTestContext) -> String {
    markdown::to_markdown(&doc(ws, id, cx))
}

fn same(a: &Document, b: &Document, when: &str) {
    assert_eq!((&a.title, &a.blocks), (&b.title, &b.blocks), "{when}");
}

/// The AI's call in a turn; its entry's id.
fn call(ws: &Entity<Workspace>, tool: &str, args: Value, cx: &mut VisualTestContext) -> u64 {
    let _t = Applying::new(Some(ai_journal::new_turn()));
    let out = ws.update_in(cx, |ws, window, cx| ws.apply_call(tool, &args, Asked::Yes, window, cx));
    cx.run_until_parked();
    assert!(matches!(out, Ok(Outcome::Done(_))), "{tool}: {out:?}");
    ai_journal::journal().entries.last().unwrap().id
}

/// Block `i` of the note written by the AI.
fn ai_block(ws: &Entity<Workspace>, id: DocId, i: usize, text: &str, cx: &mut VisualTestContext) -> u64 {
    let block = doc(ws, id, cx).blocks[i].id.0;
    call(ws, "replace_block", json!({ "id_or_slug": id.0.to_string(), "block": block, "markdown": text }), cx)
}

/// Block `i` of the note written by the person.
fn mine(ws: &Entity<Workspace>, id: DocId, i: usize, text: &str, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let d = sh.library.get_mut(id).unwrap();
            d.blocks[i] = learning_skills_core::Block { id: d.blocks[i].id, ..markdown::from_markdown(text)[0].clone() };
            sh.library.mark_dirty(id);
            crate::persistence::save_changes(&mut sh.library);
        })
    });
}

fn undo(ws: &Entity<Workspace>, id: u64, cx: &mut VisualTestContext) {
    assert!(ws.update(cx, |ws, cx| ws.undo_ai_entry(id, cx)).is_some(), "undone");
    cx.run_until_parked();
}

fn redo(ws: &Entity<Workspace>, id: u64, cx: &mut VisualTestContext) {
    assert!(ws.update(cx, |ws, cx| ws.redo_ai_entry(id, cx)).is_some(), "redone");
    cx.run_until_parked();
}

/// Entry `id`: undone, and can be redone.
fn state(ws: &Entity<Workspace>, id: u64, cx: &mut VisualTestContext) -> (bool, bool) {
    ws.read_with(cx, |ws, cx| {
        let e = ai_journal::journal().entries.iter().find(|e| e.id == id).cloned().unwrap();
        (e.is_undone(ws.lib(cx)), e.can_redo())
    })
}

fn uid(id: DocId) -> String {
    crate::trash_ui::uid_of(id).unwrap()
}

fn by_uid(uid: &str) -> Option<DocId> {
    crate::persistence::notes_by_uid_in(&crate::persistence::open().unwrap()).unwrap().get(uid).copied()
}

/// A quit and a launch: the library and the list read from their files.
fn restart(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ai_journal::journal().entries.clear();
    ai_journal::as_at_launch();
    ai_journal::load_at_start();
    ws.update(cx, |ws, cx| ws.take_library(crate::persistence::load().unwrap(), cx));
    cx.run_until_parked();
}

fn file_holds(s: &str) -> bool {
    let f = crate::ai_undo_file::path();
    [f.clone(), f.with_file_name("ai-undo.db-wal")].iter().any(|p| std::fs::read(p).unwrap_or_default().windows(s.len()).any(|w| w == s.as_bytes()))
}

/// Undo, Redo, Undo, with or without a restart between: the exact note
/// each time, block ids and all.
#[gpui::test]
fn undo_redo_undo_gives_the_exact_note_each_time(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-exact");
    let (ws, cx) = open(cx);
    for again in [false, true] {
        let id = note(&ws, "SYNC TEST exact", "Mine, **as written**.\n\n- one\n- two", cx);
        let before = doc(&ws, id, cx);
        let e = call(&ws, "write_note", json!({ "id_or_slug": id.0.to_string(), "markdown": "By the AI.\n\n## And more" }), cx);
        let after = doc(&ws, id, cx);
        assert_eq!(state(&ws, e, cx), (false, false));
        for round in 0..2 {
            undo(&ws, e, cx);
            if again {
                restart(&ws, cx);
            }
            same(&doc(&ws, id, cx), &before, &format!("undone, {round}"));
            assert_eq!(state(&ws, e, cx), (true, true));
            redo(&ws, e, cx);
            if again {
                restart(&ws, cx);
            }
            same(&doc(&ws, id, cx), &after, &format!("redone, {round}"));
            assert_eq!(state(&ws, e, cx), (false, false), "it can be undone again");
        }
    }
}

/// What the person writes in another paragraph, before the Undo and
/// between the Undo and the Redo, stays through all of it.
#[gpui::test]
fn edits_beside_the_change_survive(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-beside");
    let (ws, cx) = open(cx);
    let id = note(&ws, "SYNC TEST beside", "One.\n\nTwo.\n\nThree.", cx);
    let e = ai_block(&ws, id, 1, "Two, by the AI.", cx);
    mine(&ws, id, 0, "One, mine.", cx);
    undo(&ws, e, cx);
    mine(&ws, id, 2, "Three, mine.", cx);
    restart(&ws, cx);
    redo(&ws, e, cx);
    let now = md(&ws, id, cx);
    assert!(now.contains("One, mine.") && now.contains("Two, by the AI.") && now.contains("Three, mine."), "{now}");
    undo(&ws, e, cx);
    let now = md(&ws, id, cx);
    assert!(now.contains("One, mine.") && now.contains("Two.") && now.contains("Three, mine.") && !now.contains("by the AI"), "{now}");
}

/// The same paragraph written in by both, before the Undo and before the
/// Redo: both versions stay, and the row says so.
#[gpui::test]
fn the_same_paragraph_keeps_both_versions(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-both");
    let (ws, cx) = open(cx);
    let id = note(&ws, "SYNC TEST both", "The first words.", cx);
    let e = ai_block(&ws, id, 0, "Words of the AI.", cx);
    mine(&ws, id, 0, "Mine over the AI.", cx);
    undo(&ws, e, cx);
    let now = md(&ws, id, cx);
    assert!(now.contains("Mine over the AI.") && now.contains("The first words."), "{now}");
    let i = doc(&ws, id, cx).blocks.iter().position(|b| markdown::to_markdown(&Document { blocks: vec![b.clone()], ..Default::default() }).contains("Mine over the AI.")).unwrap();
    mine(&ws, id, i, "Mine once more.", cx);
    redo(&ws, e, cx);
    let now = md(&ws, id, cx);
    assert!(now.contains("Mine once more."), "{now}");
    let id2 = note(&ws, "SYNC TEST both again", "The first words.", cx);
    let e = ai_block(&ws, id2, 0, "Words of the AI.", cx);
    undo(&ws, e, cx);
    mine(&ws, id2, 0, "Mine after the Undo.", cx);
    redo(&ws, e, cx);
    let now = md(&ws, id2, cx);
    assert!(now.contains("Mine after the Undo.") && now.contains("Words of the AI."), "{now}");
    let said = ai_journal::journal().entries.iter().find(|x| x.id == e).unwrap().said(false).expect("said");
    assert_eq!(crate::step_pill::under_undone(&said), "Both versions kept in \u{201C}SYNC TEST both again\u{201D}");
}

/// A note the AI made comes back as the same note, words, place and all;
/// with the person's words in it, Undo leaves it.
#[gpui::test]
fn a_made_note_comes_back_as_itself(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-made");
    let (ws, cx) = open(cx);
    let top = note(&ws, "SYNC TEST top", "Mine.", cx);
    let e = call(&ws, "create_note", json!({ "title": "SYNC TEST made", "parent": top.0.to_string(), "markdown": "Made by the AI." }), cx);
    let id = ai_journal::journal().entries.last().unwrap().notes[0].id;
    let (name, made) = (uid(id), doc(&ws, id, cx));
    undo(&ws, e, cx);
    assert_eq!(by_uid(&name), None);
    assert_eq!(state(&ws, e, cx), (true, true));
    // After a launch, another note takes the id it had.
    restart(&ws, cx);
    let other = note(&ws, "SYNC TEST other", "Someone else.", cx);
    assert_eq!(other, id, "so the check bites");
    redo(&ws, e, cx);
    let back = by_uid(&name).expect("the same note");
    assert_ne!(back, other);
    same(&doc(&ws, back, cx), &made, "as it was made");
    assert!(ws.read_with(cx, |ws, cx| ws.lib(cx).parent(back)) == Some(top), "where it was");
    assert!(md(&ws, other, cx).contains("Someone else."));
    // Undone once more, the other note stays; and redone.
    restart(&ws, cx);
    undo(&ws, e, cx);
    assert_eq!(by_uid(&name), None);
    assert!(by_uid(&uid(other)).is_some());
    redo(&ws, e, cx);
    let back = by_uid(&name).unwrap();
    mine(&ws, back, 0, "The person's words.", cx);
    ws.update(cx, |ws, cx| ws.undo_ai_entry(e, cx));
    assert!(md(&ws, back, cx).contains("The person's words."), "left as it is");
    assert_eq!(state(&ws, e, cx).1, false, "nothing was taken away, so nothing to redo");
}

/// Emptied from Deleted Notes, or Deleted Notes off: it can't come back,
/// so there's no Redo.
#[gpui::test]
fn no_redo_for_a_note_that_cant_come_back(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-gone");
    let (ws, cx) = open(cx);
    let e = call(&ws, "create_note", json!({ "title": "SYNC TEST made", "markdown": format!("{MARKER} by the AI.") }), cx);
    undo(&ws, e, cx);
    assert_eq!(state(&ws, e, cx), (true, true));
    crate::persistence::write_meta(crate::trash_ui::SWITCH, "0");
    assert_eq!(state(&ws, e, cx), (true, false));
    crate::persistence::write_meta(crate::trash_ui::SWITCH, "1");
    let shown = crate::trash_ui::shown(&crate::trash_ui::rows());
    crate::trash_ui::empty(&shown).unwrap();
    assert_eq!(state(&ws, e, cx), (true, false));
    assert!(ws.update(cx, |ws, cx| ws.redo_ai_entry(e, cx)).is_none());
    assert!(file_holds(MARKER));
    ai_journal::forget_for_good(&shown.into_iter().map(|s| s.0).collect::<Vec<_>>(), &[]);
    assert!(!file_holds(MARKER), "its text is out of the file and its log, Redo's copy too");
    assert!(ai_journal::journal().entries.iter().all(|e| e.redo.is_empty()));
}

/// Two changes to one note: each alone, and both, after a restart too.
#[gpui::test]
fn two_changes_to_one_note(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-two");
    let (ws, cx) = open(cx);
    let id = note(&ws, "SYNC TEST two", "One.\n\nTwo.", cx);
    let before = doc(&ws, id, cx);
    let a = ai_block(&ws, id, 0, "One, by the AI.", cx);
    let middle = doc(&ws, id, cx);
    let b = ai_block(&ws, id, 1, "Two, by the AI.", cx);
    let after = doc(&ws, id, cx);
    // The older alone.
    undo(&ws, a, cx);
    let now = md(&ws, id, cx);
    assert!(now.contains("One.") && now.contains("Two, by the AI."), "{now}");
    redo(&ws, a, cx);
    same(&doc(&ws, id, cx), &after, "the older, there and back");
    // The newer alone.
    undo(&ws, b, cx);
    same(&doc(&ws, id, cx), &middle, "the newer undone");
    redo(&ws, b, cx);
    same(&doc(&ws, id, cx), &after, "the newer, there and back");
    // Both, newest first, and back, oldest first.
    undo(&ws, b, cx);
    undo(&ws, a, cx);
    same(&doc(&ws, id, cx), &before, "both undone");
    restart(&ws, cx);
    redo(&ws, a, cx);
    same(&doc(&ws, id, cx), &middle, "the older redone");
    redo(&ws, b, cx);
    same(&doc(&ws, id, cx), &after, "both redone");
}

/// A note made under a note, each a change of its own: the lower one has
/// a Redo once the upper one is back, and comes back under it.
#[gpui::test]
fn a_made_note_under_a_made_note(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-under");
    let (ws, cx) = open(cx);
    let a = call(&ws, "create_note", json!({ "title": "SYNC TEST upper", "markdown": "Upper." }), cx);
    let upper = ai_journal::journal().entries.last().unwrap().notes[0].id;
    let b = call(&ws, "create_note", json!({ "title": "SYNC TEST lower", "parent": upper.0.to_string(), "markdown": "Lower." }), cx);
    let lower = ai_journal::journal().entries.last().unwrap().notes[0].id;
    let (u, l) = (uid(upper), uid(lower));
    undo(&ws, b, cx);
    undo(&ws, a, cx);
    assert_eq!((by_uid(&u), by_uid(&l)), (None, None));
    assert_eq!((state(&ws, a, cx), state(&ws, b, cx)), ((true, true), (true, false)), "never at the top, on its own");
    assert!(ws.update(cx, |ws, cx| ws.redo_ai_entry(b, cx)).is_none());
    restart(&ws, cx);
    redo(&ws, a, cx);
    assert_eq!((by_uid(&l), state(&ws, b, cx)), (None, (true, true)));
    redo(&ws, b, cx);
    let (upper, lower) = (by_uid(&u).unwrap(), by_uid(&l).unwrap());
    assert_eq!(ws.read_with(cx, |ws, cx| ws.lib(cx).parent(lower)), Some(upper));
}

/// A note the person made under the AI's note and deleted stays deleted.
#[gpui::test]
fn what_the_person_deleted_stays_deleted(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-theirs");
    let (ws, cx) = open(cx);
    let a = call(&ws, "create_note", json!({ "title": "SYNC TEST upper", "markdown": "Upper." }), cx);
    let upper = ai_journal::journal().entries.last().unwrap().notes[0].id;
    let theirs = ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let id = sh.library.create_note("SYNC TEST theirs", Some(upper)).unwrap();
            crate::persistence::save_changes(&mut sh.library);
            id
        })
    });
    let (u, t) = (uid(upper), uid(theirs));
    ws.update_in(cx, |ws, window, cx| ws.delete_doc_now(theirs, Some(1), window, cx));
    cx.run_until_parked();
    undo(&ws, a, cx);
    redo(&ws, a, cx);
    assert!(by_uid(&u).is_some());
    assert_eq!(by_uid(&t), None);
}

/// The AI's own note, undone, taken out of Deleted Notes by the person
/// and deleted by them: no Redo brings it back.
#[gpui::test]
fn a_note_the_person_deleted_again_stays_deleted(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-deleted-again");
    let (ws, cx) = open(cx);
    let e = call(&ws, "create_note", json!({ "title": "SYNC TEST made", "markdown": "Made." }), cx);
    let name = uid(ai_journal::journal().entries.last().unwrap().notes[0].id);
    undo(&ws, e, cx);
    assert_eq!(state(&ws, e, cx), (true, true));
    crate::trash_ui::restore_alone(&name).unwrap();
    restart(&ws, cx);
    let back = by_uid(&name).expect("back");
    ws.update_in(cx, |ws, window, cx| ws.delete_doc_now(back, Some(1), window, cx));
    cx.run_until_parked();
    for _ in 0..2 {
        assert_eq!((by_uid(&name), state(&ws, e, cx).1), (None, false));
        assert!(ws.update(cx, |ws, cx| ws.redo_ai_entry(e, cx)).is_none());
        restart(&ws, cx);
    }
}

/// A changed note, undone, deleted and restored (another id), and another
/// note with the id it had: Redo and the next Undo are for the first.
#[gpui::test]
fn a_restored_note_is_the_one_undone_again(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-restored");
    let (ws, cx) = open(cx);
    let id = note(&ws, "SYNC TEST x", "X.", cx);
    let name = uid(id);
    let e = call(&ws, "write_note", json!({ "id_or_slug": id.0.to_string(), "markdown": "By the AI." }), cx);
    undo(&ws, e, cx);
    ws.update_in(cx, |ws, window, cx| ws.delete_doc_now(id, Some(1), window, cx));
    cx.run_until_parked();
    restart(&ws, cx);
    let other = note(&ws, "SYNC TEST other", "Someone else.", cx);
    assert_eq!(other, id, "so the check bites");
    crate::trash_ui::restore_alone(&name).unwrap();
    restart(&ws, cx);
    for _ in 0..2 {
        redo(&ws, e, cx);
        let now = by_uid(&name).unwrap();
        assert!(md(&ws, now, cx).contains("By the AI."));
        restart(&ws, cx);
        undo(&ws, e, cx);
        assert!(md(&ws, now, cx).contains("X.") && !md(&ws, now, cx).contains("By the AI."));
        assert!(md(&ws, other, cx).contains("Someone else."));
    }
}

/// The AI made a note and moved one under it; both undone; after a launch
/// another note takes the made one's id. Redo never puts the moved note
/// under that one, and the next Undo takes it out again.
#[gpui::test]
fn a_move_goes_under_the_same_note(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-move-under");
    let (ws, cx) = open(cx);
    let x = note(&ws, "SYNC TEST x", "X.", cx);
    let a = call(&ws, "create_note", json!({ "title": "SYNC TEST made", "markdown": "Made." }), cx);
    let made = ai_journal::journal().entries.last().unwrap().notes[0].id;
    let name = uid(made);
    let m = call(&ws, "run_command", json!({ "id": "note.move", "args": { "note": x.0.to_string(), "parent": made.0.to_string() } }), cx);
    undo(&ws, m, cx);
    undo(&ws, a, cx);
    restart(&ws, cx);
    let other = note(&ws, "SYNC TEST other", "Someone else.", cx);
    assert_eq!(other, made, "so the check bites");
    assert_eq!(state(&ws, m, cx), (true, false), "not while that note is gone");
    for _ in 0..2 {
        redo(&ws, a, cx);
        redo(&ws, m, cx);
        let parent = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.lib(cx).parent(x));
        assert_eq!(parent(cx), by_uid(&name));
        restart(&ws, cx);
        undo(&ws, m, cx);
        assert_eq!(parent(cx), None);
        undo(&ws, a, cx);
        assert_eq!(by_uid(&name), None);
    }
}

/// Redone while the notes can't be saved: the file follows once they can.
#[gpui::test]
fn a_failed_save_is_caught_up(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-failed-save");
    let (ws, cx) = open(cx);
    let id = note(&ws, "SYNC TEST failed", "Mine.", cx);
    let e = call(&ws, "write_note", json!({ "id_or_slug": id.0.to_string(), "markdown": "By the AI." }), cx);
    let kept = || {
        let f = crate::ai_undo_file::open_at(&crate::ai_undo_file::path()).unwrap();
        let e = crate::ai_undo_file::read_in(&f).unwrap().into_iter().find(|x| x.id == e).unwrap();
        (e.undone, e.redo.len())
    };
    crate::persistence::fail_saves_for_test(Some(crate::persistence::TestFail::Save("disk I/O error".into())));
    undo(&ws, e, cx);
    assert!(crate::persistence::save_failure().is_some(), "and it's said");
    assert_eq!(kept(), (false, 0), "as the saved note is");
    crate::persistence::fail_saves_for_test(None);
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| crate::persistence::save_changes(&mut sh.library)));
    assert_eq!(kept(), (true, 1));
}

/// Deleted for good (Deleted Notes off): none of its text is left in the
/// file or its log, Redo's copies too.
#[gpui::test]
fn a_note_deleted_for_good_leaves_no_redo(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-for-good");
    let (ws, cx) = open(cx);
    let id = note(&ws, "SYNC TEST gone", "Plain.", cx);
    let e = call(&ws, "write_note", json!({ "id_or_slug": id.0.to_string(), "markdown": "Plain, by the AI." }), cx);
    mine(&ws, id, 0, &format!("{MARKER} is only in Redo's copies."), cx);
    undo(&ws, e, cx);
    assert!(file_holds(MARKER), "so the check bites");
    crate::persistence::write_meta(crate::trash_ui::SWITCH, "0");
    ws.update_in(cx, |ws, window, cx| ws.delete_doc_now(id, Some(1), window, cx));
    cx.run_until_parked();
    assert!(!file_holds(MARKER));
    restart(&ws, cx);
    assert!(ai_journal::journal().entries.iter().all(|e| e.redo.is_empty()));
}

/// A file from before Redo gets the column, its entries as they were; and
/// a note an older Limaci took out of an entry leaves no Redo copy.
#[gpui::test]
fn an_older_file_and_an_older_limaci(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-older");
    let (ws, cx) = open(cx);
    let id = note(&ws, "SYNC TEST older", "Mine.", cx);
    let e = call(&ws, "write_note", json!({ "id_or_slug": id.0.to_string(), "markdown": "By the AI." }), cx);
    let p = crate::ai_undo_file::path();
    rusqlite::Connection::open(&p).unwrap().execute_batch("ALTER TABLE entries DROP COLUMN redo;").unwrap();
    restart(&ws, cx);
    mine(&ws, id, 0, &format!("{MARKER} of mine."), cx);
    undo(&ws, e, cx);
    assert_eq!(state(&ws, e, cx), (true, true));
    assert!(file_holds(MARKER));
    // As an older one strips a note deleted for good: `notes` only.
    let conn = rusqlite::Connection::open(&p).unwrap();
    conn.execute_batch("PRAGMA secure_delete = ON; UPDATE entries SET notes = '[]';").unwrap();
    let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(v, 1, "an older Limaci still reads the file");
    drop(conn);
    restart(&ws, cx);
    assert!(!file_holds(MARKER), "gone at the next launch");
}

/// Redo's copies count towards the file's size.
#[gpui::test]
fn redos_copies_count(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-size");
    let (ws, cx) = open(cx);
    let id = note(&ws, "SYNC TEST size", "Mine.", cx);
    let e = call(&ws, "write_note", json!({ "id_or_slug": id.0.to_string(), "markdown": "By the AI." }), cx);
    let bytes = || rusqlite::Connection::open(crate::ai_undo_file::path()).unwrap().query_row("SELECT bytes, length(CAST(notes AS BLOB)) + length(CAST(redo AS BLOB)), length(redo) FROM entries WHERE id = ?", [e as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))).unwrap();
    let first = bytes();
    assert_eq!((first.0, first.2), (first.1, 0));
    undo(&ws, e, cx);
    let (sum, both, redone) = bytes();
    assert!(sum == both && redone > 0, "{sum} {both} {redone}");
    redo(&ws, e, cx);
    assert_eq!(bytes(), first, "and go when it's redone");
}

/// Made and moved by the AI: back in its place, and there again.
#[gpui::test]
fn a_moved_note_goes_back_and_there_again(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-redo-moved");
    let (ws, cx) = open(cx);
    let (a, b) = (note(&ws, "SYNC TEST a", "A.", cx), note(&ws, "SYNC TEST b", "B.", cx));
    let e = call(&ws, "run_command", json!({ "id": "note.move", "args": { "note": b.0.to_string(), "parent": a.0.to_string() } }), cx);
    let parent = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.lib(cx).parent(b));
    assert_eq!(parent(cx), Some(a));
    undo(&ws, e, cx);
    assert_eq!(parent(cx), None);
    redo(&ws, e, cx);
    assert_eq!(parent(cx), Some(a));
}
