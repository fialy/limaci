//! ⌘Z after another note was shown (docs/design/undo-history.md §3), in a
//! real window with real keys. Made-up notes in temporary folders only.

use super::*;
use crate::app::Workspace;
use gpui::{TestAppContext, VisualTestContext};
use learning_skills_core::{Block, Core, Document, Pos, RichText, Sel};

const B: BlockId = BlockId(500);

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (ws, cx)
}

fn para(text: &str) -> Block {
    let mut b = Block::new(B, BlockKind::Text);
    b.text = RichText::plain(text);
    b
}

/// Every note has the same words and block id, so only whose undo it is
/// tells them apart.
fn note(ws: &Entity<Workspace>, title: &str, cx: &mut VisualTestContext) -> DocId {
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let id = sh.library.create_note(title, None).unwrap();
            sh.library.get_mut(id).unwrap().blocks = vec![para("one")];
            crate::persistence::save_changes(&mut sh.library);
            id
        })
    })
}

fn show(ws: &Entity<Workspace>, id: DocId, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| {
        ws.open(id, window, cx);
        ws.refocus_editor(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.current), Some(id));
}

/// `words` typed with real keys at the end of the note shown.
fn type_in(ws: &Entity<Workspace>, words: &str, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, _| {
            let offset = ed.core.doc.blocks[0].text.text.len();
            ed.core.set_sel(Sel::caret(Pos { block: B, offset }));
            ed.core.reset_coalesce();
        })
    });
    cx.simulate_input(words);
    cx.run_until_parked();
}

fn press(keys: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn text(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks[0].text.text.clone())
}

/// Whether there's anything to undo, or to redo.
fn steps(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (bool, bool) {
    ws.read_with(cx, |ws, cx| {
        let core = &ws.editor.read(cx).core;
        (core.can_undo(), core.can_redo())
    })
}

fn stored(id: DocId) -> String {
    crate::persistence::load().unwrap().get(id).unwrap().blocks[0].text.text.clone()
}

/// Note `id` changed in the library in memory, as the AI's tools do.
fn change(ws: &Entity<Workspace>, id: DocId, f: impl FnOnce(&mut Document), cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, cx| {
            f(sh.library.get_mut(id).unwrap());
            crate::persistence::save_changes(&mut sh.library);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

/// A sync round that wrote `f`'s change to the stored notes.
fn round(ws: &Entity<Workspace>, f: impl FnOnce(&mut Library), cx: &mut VisualTestContext) {
    let mut lib = crate::persistence::load().unwrap();
    f(&mut lib);
    crate::persistence::save_changes(&mut lib);
    ws.update(cx, |ws, cx| ws.after_phone_sync(crate::phone::Round { changed: true, ..Default::default() }, cx));
    cx.run_until_parked();
}

#[gpui::test]
fn undo_and_redo_work_after_another_note_was_shown(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("kept-undo-back");
    let (ws, cx) = open(cx);
    let (a, b) = (note(&ws, "SYNC TEST a", cx), note(&ws, "SYNC TEST b", cx));
    show(&ws, a, cx);
    type_in(&ws, " two", cx);
    type_in(&ws, " three", cx);
    show(&ws, b, cx);
    assert_eq!(steps(&ws, cx), (false, false), "a's undo isn't b's");
    press("cmd-z", cx);
    assert_eq!((text(&ws, cx), stored(b)), ("one".into(), "one".into()));
    type_in(&ws, " of b", cx);

    show(&ws, a, cx);
    press("cmd-z", cx);
    assert_eq!(text(&ws, cx), "one two");
    let caret = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.sel);
    assert_eq!(caret, Some(Sel::caret(Pos { block: B, offset: 7 })));
    assert_eq!(stored(a), "one two", "saved as any undo");
    // Away and back between an undo and its redo.
    show(&ws, b, cx);
    press("cmd-z", cx);
    assert_eq!(text(&ws, cx), "one", "b's own");
    show(&ws, a, cx);
    press("cmd-shift-z", cx);
    assert_eq!(text(&ws, cx), "one two three");
    press("cmd-z", cx);
    press("cmd-z", cx);
    assert_eq!((text(&ws, cx), stored(a)), ("one".into(), "one".into()));
    assert_eq!(steps(&ws, cx), (false, true));
}

/// Shown again in a pane of its own, and in this one when that closes.
#[gpui::test]
fn undo_follows_a_note_to_another_pane(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("kept-undo-pane");
    let (ws, cx) = open(cx);
    let (a, b) = (note(&ws, "SYNC TEST a", cx), note(&ws, "SYNC TEST b", cx));
    show(&ws, a, cx);
    type_in(&ws, " two", cx);
    show(&ws, b, cx);
    ws.update_in(cx, |ws, window, cx| ws.open_to_the_right(a, window, cx));
    cx.run_until_parked();
    press("cmd-z", cx);
    assert_eq!((text(&ws, cx), stored(a)), ("one".into(), "one".into()));
    assert!(ws.update_in(cx, |ws, window, cx| ws.close_focused_pane(window, cx)));
    cx.run_until_parked();
    show(&ws, a, cx);
    press("cmd-shift-z", cx);
    assert_eq!(text(&ws, cx), "one two");
}

/// Changed while another note was shown (the AI, a rename, a sync): the
/// new text stays, whatever is pressed.
#[gpui::test]
fn a_note_changed_meanwhile_keeps_the_change_and_has_no_undo(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("kept-undo-changed");
    let (ws, cx) = open(cx);
    let (a, b) = (note(&ws, "SYNC TEST a", cx), note(&ws, "SYNC TEST b", cx));
    let mut turn = |how: &str, title: &str, words: &str, change: &mut dyn FnMut(&mut VisualTestContext)| {
        show(&ws, a, cx);
        type_in(&ws, " typed", cx);
        assert_eq!(steps(&ws, cx), (true, false), "{how}");
        show(&ws, b, cx);
        change(cx);
        show(&ws, a, cx);
        assert_eq!(steps(&ws, cx), (false, false), "{how}");
        press("cmd-z", cx);
        press("cmd-shift-z", cx);
        let doc = ws.read_with(cx, |ws, cx| ws.lib(cx).get(a).cloned().unwrap());
        assert_eq!((text(&ws, cx).as_str(), stored(a).as_str(), doc.title.text.as_str()), (words, words, title), "{how}");
    };
    turn("the AI", "SYNC TEST a", "the AI's", &mut |cx| change(&ws, a, |d| d.blocks = vec![para("the AI's")], cx));
    turn("a rename", "SYNC TEST new", "the AI's typed", &mut |cx| change(&ws, a, |d| d.title = RichText::plain("SYNC TEST new"), cx));
    turn("a sync", "SYNC TEST new", "the phone's", &mut |cx| round(&ws, |lib| lib.get_mut(a).unwrap().blocks = vec![para("the phone's")], cx));
}

/// Renamed while it's shown: ⌘Z takes back the words, never the name,
/// there and after another note.
#[gpui::test]
fn a_rename_stays_when_the_words_are_undone(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("kept-undo-rename");
    let (ws, cx) = open(cx);
    let (a, b) = (note(&ws, "SYNC TEST a", cx), note(&ws, "SYNC TEST b", cx));
    show(&ws, a, cx);
    type_in(&ws, " two", cx);
    type_in(&ws, " three", cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.start_rename(a, None, window, cx);
        ws.rename_field.update(cx, |f, cx| f.set_text("SYNC TEST new", cx));
        ws.commit_rename(window, cx);
    });
    cx.run_until_parked();
    let title = |cx: &mut VisualTestContext| {
        let shown = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.title.text.clone());
        (shown, crate::persistence::load().unwrap().get(a).unwrap().title.text.clone())
    };
    let new = || ("SYNC TEST new".to_string(), "SYNC TEST new".to_string());
    press("cmd-z", cx);
    assert_eq!((text(&ws, cx), title(cx)), ("one two".into(), new()));
    show(&ws, b, cx);
    show(&ws, a, cx);
    press("cmd-z", cx);
    assert_eq!((text(&ws, cx), title(cx)), ("one".into(), new()));
}

/// A round reads every note from the database again: one it didn't change
/// is the same note still.
#[gpui::test]
fn a_sync_of_another_note_leaves_undo(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("kept-undo-round");
    let (ws, cx) = open(cx);
    let (a, b) = (note(&ws, "SYNC TEST a", cx), note(&ws, "SYNC TEST b", cx));
    show(&ws, a, cx);
    type_in(&ws, " two", cx);
    show(&ws, b, cx);
    round(&ws, |lib| lib.get_mut(b).unwrap().blocks = vec![para("the phone's")], cx);
    assert_eq!(text(&ws, cx), "the phone's");
    show(&ws, a, cx);
    press("cmd-z", cx);
    assert_eq!(text(&ws, cx), "one");
}

/// The note shown, shown again (a sync round that changed it): it isn't
/// left, so its undo starts empty as it always did.
#[gpui::test]
fn the_same_note_shown_again_has_no_undo(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("kept-undo-same");
    let (ws, cx) = open(cx);
    let a = note(&ws, "SYNC TEST a", cx);
    show(&ws, a, cx);
    type_in(&ws, " two", cx);
    ws.update(cx, |ws, cx| ws.show_current_or_first(cx));
    cx.run_until_parked();
    assert_eq!((text(&ws, cx).as_str(), steps(&ws, cx)), ("one two", (false, false)));
}

/// Edited in the other pane while this one showed another note.
#[gpui::test]
fn a_note_changed_in_another_pane_has_no_old_undo_here(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("kept-undo-other-pane");
    let (ws, cx) = open(cx);
    let (a, b) = (note(&ws, "SYNC TEST a", cx), note(&ws, "SYNC TEST b", cx));
    show(&ws, a, cx);
    type_in(&ws, " two", cx);
    ws.update_in(cx, |ws, window, cx| ws.open_to_the_right(a, window, cx));
    cx.run_until_parked();
    // The left pane leaves it; the right one types on.
    let (left, right) = ws.read_with(cx, |ws, _| (*ws.panes.parked.keys().next().unwrap(), ws.panes.focused));
    ws.update_in(cx, |ws, window, cx| ws.focus_pane(left, window, cx));
    show(&ws, b, cx);
    ws.update_in(cx, |ws, window, cx| ws.focus_pane(right, window, cx));
    type_in(&ws, " three", cx);
    ws.update_in(cx, |ws, window, cx| ws.focus_pane(left, window, cx));
    show(&ws, a, cx);
    assert_eq!((text(&ws, cx).as_str(), steps(&ws, cx)), ("one two three", (false, false)));
}

/// Deleted, then restored: the same slug and words, no undo. And a new
/// note with a deleted one's id gets nothing of it.
#[gpui::test]
fn a_deleted_notes_undo_goes_with_it(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("kept-undo-deleted");
    let (ws, cx) = open(cx);
    let (a, b) = (note(&ws, "SYNC TEST a", cx), note(&ws, "SYNC TEST b", cx));
    show(&ws, a, cx);
    type_in(&ws, " two", cx);
    let slug = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(a).unwrap().to_string());
    let uid = crate::trash_ui::uid_of(a).unwrap();
    show(&ws, b, cx);
    let kept = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.shared.read(cx).kept_undo.0.iter().any(|(s, _)| *s == slug));
    assert!(kept(cx));
    ws.update_in(cx, |ws, window, cx| ws.remove_notes_now(&[a], window, cx));
    cx.run_until_parked();
    assert!(!kept(cx));
    ws.update_in(cx, |ws, window, cx| ws.restore_deleted(&uid, window, cx));
    cx.run_until_parked();
    let a = ws.read_with(cx, |ws, cx| ws.lib(cx).id_for_slug(&slug)).expect("restored");
    show(&ws, a, cx);
    assert_eq!((text(&ws, cx).as_str(), steps(&ws, cx)), ("one two", (false, false)));

    // Deleted while it's the note shown.
    type_in(&ws, " three", cx);
    ws.update_in(cx, |ws, window, cx| ws.remove_notes_now(&[a], window, cx));
    cx.run_until_parked();
    assert!(!kept(cx));
}

/// By slug: note `a`'s undo isn't offered to another note that has its id
/// and its very words.
#[gpui::test]
fn a_note_with_another_notes_old_id_gets_none_of_its_undo(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("kept-undo-id");
    let (ws, cx) = open(cx);
    let (a, b) = (note(&ws, "SYNC TEST a", cx), note(&ws, "SYNC TEST b", cx));
    show(&ws, a, cx);
    type_in(&ws, " two", cx);
    show(&ws, b, cx);
    // As when the id is used again: what's kept is another slug's.
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let (_, h) = sh.kept_undo.0.pop_back().unwrap();
            sh.kept_undo.0.push_back(("another-notes-slug".into(), h));
        })
    });
    show(&ws, a, cx);
    assert_eq!((text(&ws, cx).as_str(), steps(&ws, cx)), ("one two", (false, false)));
}

#[gpui::test]
fn twenty_notes_undo_is_kept_the_last_left(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("kept-undo-many");
    let (ws, cx) = open(cx);
    let notes: Vec<_> = (0..=NOTES).map(|i| note(&ws, &format!("SYNC TEST {i}"), cx)).collect();
    let last = note(&ws, "SYNC TEST last", cx);
    for &n in &notes {
        show(&ws, n, cx);
        type_in(&ws, " two", cx);
    }
    show(&ws, last, cx);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.shared.read(cx).kept_undo.0.len()), NOTES);
    show(&ws, notes[0], cx);
    assert_eq!(steps(&ws, cx), (false, false), "the one left first");
    show(&ws, notes[1], cx);
    press("cmd-z", cx);
    assert_eq!(text(&ws, cx), "one");
}

/// A history of about `bytes`.
fn history(bytes: usize) -> History {
    let mut core = Core::new(Document { blocks: vec![para(&"x".repeat(bytes / 2))], ..Default::default() });
    core.checkpoint();
    core.take_history(BYTES).unwrap()
}

#[test]
fn the_kept_undo_stays_under_its_bytes_the_oldest_going_first() {
    let mut k = KeptUndo::default();
    let slugs = |k: &KeptUndo| k.0.iter().map(|(s, _)| s.clone()).collect::<Vec<_>>();
    for s in ["a", "b", "c"] {
        k.keep_within(s.into(), history(10_000), 20, 35_000);
    }
    assert_eq!(slugs(&k), ["a", "b", "c"]);
    // Left again: the newest, not kept twice.
    k.keep_within("a".into(), history(10_000), 20, 35_000);
    assert_eq!(slugs(&k), ["b", "c", "a"]);
    k.keep_within("d".into(), history(20_000), 20, 35_000);
    assert_eq!(slugs(&k), ["a", "d"]);
    assert!(k.take("d").is_some() && k.take("d").is_none(), "taken out");
}
