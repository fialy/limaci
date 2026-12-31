//! Several rows picked, and moved, deleted, pinned or opened together, on
//! made-up notes: A (A1, A2 (A2a), A3), B, C.

use super::*;
use gpui::{Bounds, Entity, Modifiers, MouseButton, MouseMoveEvent, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};

struct T {
    a: DocId,
    a1: DocId,
    a2: DocId,
    a2a: DocId,
    a3: DocId,
    b: DocId,
    c: DocId,
}

fn open<'a>(cx: &'a mut TestAppContext, name: &str) -> (crate::persistence::TestDir, Entity<Workspace>, T, &'a mut VisualTestContext) {
    let dir = crate::persistence::TestDir::new(name);
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.simulate_resize(size(px(1200.), px(900.)));
    cx.update(|window, _| window.activate_window());
    let t = ws.update(cx, |ws, cx| {
        ws.sidebar_open = true;
        ws.subtree_open = true;
        ws.shared.update(cx, |sh, _| {
            let old = sh.library.roots().to_vec();
            let lib = &mut sh.library;
            let mut note = |title: &str, parent| lib.create_note(format!("SYNC TEST {title}"), parent).unwrap();
            let a = note("A", None);
            let a1 = note("A1", Some(a));
            let a2 = note("A2", Some(a));
            let a2a = note("A2a", Some(a2));
            let a3 = note("A3", Some(a));
            let (b, c) = (note("B", None), note("C", None));
            old.into_iter().for_each(|id| sh.library.remove(id));
            crate::persistence::save_changes(&mut sh.library);
            T { a, a1, a2, a2a, a3, b, c }
        })
    });
    // A open: the right panel lists the notes under it.
    ws.update_in(cx, |ws, window, cx| ws.open(t.a, window, cx));
    cx.run_until_parked();
    (dir, ws, t, cx)
}

fn drawn(cx: &mut VisualTestContext, s: &str) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(Box::leak(s.to_string().into_boxed_str()))
}

/// Row `id` in the left list or the right panel: both use one selector, so
/// the one that isn't meant is closed first.
fn only(ws: &Entity<Workspace>, slot: Slot, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.sidebar_open = slot != Slot::Subtree;
        ws.subtree_open = slot == Slot::Subtree;
        cx.notify();
    });
    cx.run_until_parked();
}

fn row(cx: &mut VisualTestContext, id: DocId) -> Point<Pixels> {
    let b = drawn(cx, &format!("doc-row-{}", id.0)).expect("its row is drawn");
    point(b.left() + px(60.), b.center().y)
}

fn click(cx: &mut VisualTestContext, id: DocId, m: Modifiers) {
    let at = row(cx, id);
    cx.simulate_click(at, m);
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext, what: &str) {
    let b = drawn(cx, what).unwrap_or_else(|| panic!("{what} is drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    cx.run_until_parked();
}

fn menu(cx: &mut VisualTestContext, id: DocId) {
    let at = row(cx, id);
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();
}

fn picked(ws: &Entity<Workspace>, slot: Slot, cx: &mut VisualTestContext) -> Vec<DocId> {
    ws.read_with(cx, |ws, cx| ws.picked(slot, cx))
}

fn kids(ws: &Entity<Workspace>, of: Option<DocId>, cx: &mut VisualTestContext) -> Vec<DocId> {
    ws.read_with(cx, |ws, cx| siblings(ws.lib(cx), of).to_vec())
}

/// The same, as saved.
fn saved_kids(of: Option<DocId>) -> Vec<DocId> {
    let conn = crate::persistence::open().unwrap();
    let mut q = conn.prepare("SELECT id FROM cards WHERE parent IS ?1 ORDER BY position").unwrap();
    q.query_map([of.map(|d| d.0 as i64)], |r| r.get::<_, i64>(0)).unwrap().map(|i| DocId(i.unwrap() as u64)).collect()
}

fn notice(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    ws.read_with(cx, |ws, cx| ws.editor.read(cx).notice.clone())
}

fn shift() -> Modifiers {
    Modifiers::shift()
}

fn cmd() -> Modifiers {
    Modifiers { platform: true, ..Modifiers::none() }
}

#[gpui::test]
fn shift_click_picks_the_rows_between_in_the_right_panel(cx: &mut TestAppContext) {
    let (_d, ws, t, cx) = open(cx, "pick-range");
    only(&ws, Slot::Subtree, cx);
    click(cx, t.a1, shift());
    assert_eq!(picked(&ws, Slot::Subtree, cx), [t.a1], "the first: that row alone");
    assert_eq!(ws.read_with(cx, |ws, _| ws.current), Some(t.a), "nothing opened");
    click(cx, t.a3, shift());
    assert_eq!(picked(&ws, Slot::Subtree, cx), [t.a1, t.a2, t.a2a, t.a3]);
    click(cx, t.a2, shift());
    assert_eq!(picked(&ws, Slot::Subtree, cx), [t.a1, t.a2], "from the same first row, shorter");
    // ⌘-click: one more, and one less.
    click(cx, t.a3, cmd());
    assert_eq!(picked(&ws, Slot::Subtree, cx), [t.a1, t.a2, t.a3]);
    click(cx, t.a1, cmd());
    assert_eq!(picked(&ws, Slot::Subtree, cx), [t.a2, t.a3]);
    assert!(drawn(cx, &format!("row-picked-{}", t.a2.0)).is_some() && drawn(cx, &format!("row-picked-{}", t.a1.0)).is_none(), "and it shows");
    // Escape lets them go and the keys stay; again, back to the note.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(picked(&ws, Slot::Subtree, cx).is_empty());
    assert!(ws.update_in(cx, |ws, window, _| ws.panel_with_keys(window).is_some()));
}

#[gpui::test]
fn a_plain_click_opens_and_lets_go_and_command_click_alone_still_opens_a_tab(cx: &mut TestAppContext) {
    let (_d, ws, t, cx) = open(cx, "pick-plain");
    only(&ws, Slot::Tree, cx);
    click(cx, t.b, cmd());
    assert!(ws.read_with(cx, |ws, _| ws.tabs.index_of(t.b).is_some() && ws.row_sel.is_none()), "as before: a tab");
    click(cx, t.c, shift());
    assert_eq!(picked(&ws, Slot::Tree, cx), [t.a, t.a1, t.a2, t.a2a, t.a3, t.b, t.c], "from the open note's row");
    click(cx, t.b, Modifiers::none());
    assert_eq!(ws.read_with(cx, |ws, _| ws.current), Some(t.b));
    assert!(picked(&ws, Slot::Tree, cx).is_empty());
}

#[gpui::test]
fn a_row_hidden_in_a_folded_note_isnt_acted_on(cx: &mut TestAppContext) {
    let (_d, ws, t, cx) = open(cx, "pick-folded");
    only(&ws, Slot::Subtree, cx);
    click(cx, t.a2a, shift());
    click(cx, t.a3, shift());
    ws.update(cx, |ws, cx| ws.toggle_subtree_folded(t.a2, cx));
    cx.run_until_parked();
    assert_eq!(picked(&ws, Slot::Subtree, cx), [t.a3]);
}

/// A drag of a picked row takes them all: one line, one save, one Undo.
#[gpui::test]
fn dragging_one_moves_them_all_and_one_undo_puts_them_back(cx: &mut TestAppContext) {
    let (_d, ws, t, cx) = open(cx, "pick-drag");
    only(&ws, Slot::Tree, cx);
    ws.update_in(cx, |ws, window, cx| ws.open(t.a1, window, cx));
    cx.run_until_parked();
    click(cx, t.a3, shift());
    assert_eq!(picked(&ws, Slot::Tree, cx), [t.a1, t.a2, t.a2a, t.a3]);
    let (from, to) = (row(cx, t.a2), row(cx, t.c));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    for p in [from + point(px(0.), px(10.)), to] {
        cx.simulate_event(MouseMoveEvent { position: p, modifiers: Modifiers::none(), pressed_button: Some(MouseButton::Left) });
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(kids(&ws, Some(t.c), cx), [t.a1, t.a2, t.a3], "in their order; A2a stays under A2");
    assert_eq!(kids(&ws, Some(t.a2), cx), [t.a2a]);
    assert_eq!(saved_kids(Some(t.c)), [t.a1, t.a2, t.a3]);
    assert_eq!(notice(&ws, cx).as_deref(), Some("Moved 3 notes to \u{201C}SYNC TEST C\u{201D}."));
    press(cx, "notice-undo");
    assert_eq!(kids(&ws, Some(t.a), cx), [t.a1, t.a2, t.a3]);
    assert!(kids(&ws, Some(t.c), cx).is_empty());
    assert_eq!(saved_kids(Some(t.a)), [t.a1, t.a2, t.a3]);
}

#[gpui::test]
fn the_menu_moves_them_all_with_move_to(cx: &mut TestAppContext) {
    let (_d, ws, t, cx) = open(cx, "pick-move-to");
    only(&ws, Slot::Subtree, cx);
    click(cx, t.a1, shift());
    click(cx, t.a3, cmd());
    menu(cx, t.a3);
    press(cx, "rows-menu-move");
    // Neither they nor what's under them is offered.
    let offered = ws.read_with(cx, |ws, cx| {
        ws.move_picker.as_ref().map(|p| p.ids.clone()).zip(crate::move_picker::listed(ws, cx).map(|l| l.0))
    });
    let (ids, offered) = offered.expect("open");
    assert_eq!(ids, [t.a1, t.a3]);
    assert!(!offered.contains(&Some(t.a1)) && !offered.contains(&Some(t.a3)) && offered.contains(&Some(t.a2)));
    cx.simulate_input("SYNC TEST B");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(kids(&ws, Some(t.b), cx), [t.a1, t.a3]);
    press(cx, "notice-undo");
    assert_eq!(kids(&ws, Some(t.a), cx), [t.a1, t.a2, t.a3], "each at its old place");
}

#[gpui::test]
fn deleting_them_asks_once_and_one_undo_brings_them_all_back(cx: &mut TestAppContext) {
    let (_d, ws, t, cx) = open(cx, "pick-delete");
    only(&ws, Slot::Subtree, cx);
    click(cx, t.a1, shift());
    click(cx, t.a2, shift());
    for answer in ["Cancel", "Delete"] {
        menu(cx, t.a2);
        press(cx, "rows-menu-delete");
        let (question, _) = cx.pending_prompt().expect("it asks");
        assert_eq!(question, "Delete 2 notes and the note under them?");
        cx.simulate_prompt_answer(answer);
        cx.run_until_parked();
        assert_eq!(kids(&ws, Some(t.a), cx).len(), if answer == "Cancel" { 3 } else { 1 }, "{answer}");
    }
    assert_eq!(saved_kids(Some(t.a)), [t.a3]);
    assert_eq!(notice(&ws, cx).as_deref(), Some("Deleted 2 notes and the note under them."));
    press(cx, "notice-undo");
    let titles = ws.read_with(cx, |ws, cx| {
        let lib = ws.lib(cx);
        let title = |id: &DocId| lib.get(*id).unwrap().title.text.clone();
        let list = lib.children(t.a);
        (list.iter().map(title).collect::<Vec<_>>(), lib.children(list[1]).iter().map(title).collect::<Vec<_>>())
    });
    assert_eq!(titles.0, ["SYNC TEST A1", "SYNC TEST A2", "SYNC TEST A3"], "in their old order");
    assert_eq!(titles.1, ["SYNC TEST A2a"]);
    assert!(crate::trash_ui::rows().iter().all(|r| !r.title.starts_with("SYNC TEST")), "none left in Deleted Notes");
}

#[gpui::test]
fn the_menu_pins_and_opens_them_all_and_another_rows_menu_is_its_own(cx: &mut TestAppContext) {
    let (_d, ws, t, cx) = open(cx, "pick-menu");
    only(&ws, Slot::Subtree, cx);
    click(cx, t.a1, shift());
    click(cx, t.a2, shift());
    menu(cx, t.a1);
    press(cx, "rows-menu-pin");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.sh(cx).pinned.clone()), [t.a1, t.a2]);
    assert!(picked(&ws, Slot::Subtree, cx).is_empty(), "done: let go");
    click(cx, t.a1, shift());
    click(cx, t.a2, shift());
    menu(cx, t.a1);
    press(cx, "rows-menu-new-tabs");
    assert!(ws.read_with(cx, |ws, _| [t.a1, t.a2].iter().all(|&d| ws.tabs.index_of(d).is_some())));
    // A row that isn't picked: its own menu, and they're let go.
    click(cx, t.a1, shift());
    click(cx, t.a2, shift());
    menu(cx, t.a3);
    assert!(drawn(cx, "row-menu-move").is_some() && drawn(cx, "rows-menu-move").is_none());
    assert!(picked(&ws, Slot::Subtree, cx).is_empty());
}

/// After the menu closes on Escape the keys are the list's again, so the
/// next Escape lets the rows go; and folding them away does too.
#[gpui::test]
fn escape_after_the_menu_and_a_fold_let_go(cx: &mut TestAppContext) {
    let (_d, ws, t, cx) = open(cx, "pick-escape");
    only(&ws, Slot::Subtree, cx);
    click(cx, t.a1, shift());
    click(cx, t.a2a, shift());
    cx.simulate_keystrokes("shift-f10");
    cx.run_until_parked();
    assert!(drawn(cx, "rows-menu-move").is_some(), "the key opens their menu");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(picked(&ws, Slot::Subtree, cx), [t.a1, t.a2, t.a2a]);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.row_sel.is_none()));
    // The menu dismissed by a click in the note: let go, the note has the keys.
    click(cx, t.a1, shift());
    click(cx, t.a2, shift());
    menu(cx, t.a2);
    let note = drawn(cx, "pane-0").expect("the note").center();
    cx.simulate_click(note, Modifiers::none());
    cx.run_until_parked();
    assert!(ws.update_in(cx, |ws, window, _| ws.row_sel.is_none() && ws.panel_with_keys(window).is_none()));
    click(cx, t.a2a, shift());
    ws.update(cx, |ws, cx| ws.toggle_subtree_folded(t.a2, cx));
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.row_sel.is_none()), "folded away");
}

/// A sync gave a deleted note's id to a new one while the question was
/// open: the new one isn't deleted.
#[gpui::test]
fn a_new_note_with_an_old_id_isnt_deleted(cx: &mut TestAppContext) {
    let (_d, ws, t, cx) = open(cx, "pick-reused-id");
    let slugs = ws.read_with(cx, |ws, cx| slugs_of(ws.lib(cx), &[t.b, t.c]));
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            sh.library.remove(t.c);
            crate::persistence::save_changes(&mut sh.library);
        })
    });
    let left = ws.read_with(cx, |ws, cx| from_slugs(ws.lib(cx), &slugs));
    assert_eq!(left, [t.b]);
}

/// Another delete in between: the first one's Undo still brings back all.
#[gpui::test]
fn an_undo_after_another_delete_still_brings_back_all_of_its_own(cx: &mut TestAppContext) {
    let (_d, ws, t, cx) = open(cx, "pick-undo-two");
    let uids: Vec<String> = [t.a1, t.a3].iter().map(|&d| crate::trash_ui::uid_of(d).unwrap()).collect();
    for ids in [vec![t.a1, t.a3], vec![t.b]] {
        ws.update_in(cx, |ws, window, cx| ws.delete_docs(&ids, window, cx));
        cx.simulate_prompt_answer("Delete");
        cx.run_until_parked();
    }
    assert_eq!(ws.update(cx, |ws, _| ws.deleted_with(uids[0].clone())), uids);
}

/// Undo leaves one that was moved since, and says so.
#[gpui::test]
fn undo_leaves_one_moved_since(cx: &mut TestAppContext) {
    let (_d, ws, t, cx) = open(cx, "pick-undo-since");
    assert!(ws.update(cx, |ws, cx| ws.move_docs_to(&[t.a1, t.a3], DropAt::Into(t.b), Slot::Tree, cx)));
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| assert!(sh.library.move_doc(t.a3, Some(t.c), 0))));
    cx.run_until_parked();
    press(cx, "notice-undo");
    assert_eq!(kids(&ws, Some(t.a), cx), [t.a1, t.a2]);
    assert_eq!(kids(&ws, Some(t.c), cx), [t.a3]);
    assert_eq!(notice(&ws, cx).as_deref(), Some("Moved back 1 of 2 notes. The other was moved or deleted since, or what it was under is gone."));
}

/// Moved under a locked note, the chats are cut as one note's move cuts.
#[gpui::test]
fn they_take_a_locked_notes_lock(cx: &mut TestAppContext) {
    let (_d, ws, t, cx) = open(cx, "pick-lock");
    crate::persistence::with_conn(|c| {
        crate::ai_lock::move_lists_in(c).unwrap();
        crate::ai_lock_ui::set_in(c, &[t.c], true).unwrap();
    });
    assert!(ws.update(cx, |ws, cx| ws.move_docs_to(&[t.a1, t.a2], DropAt::Into(t.c), Slot::Tree, cx)));
    cx.run_until_parked();
    use learning_skills_store::ai_marks::{AiLevel, levels_in};
    crate::persistence::with_conn(|c| {
        let levels = levels_in(c).unwrap();
        for d in [t.a1, t.a2, t.a2a] {
            let uid: String = c.query_row("SELECT uid FROM cards WHERE id = ?", [d.0 as i64], |r| r.get(0)).unwrap();
            assert!(levels.of(&uid) == AiLevel::Locked);
        }
    });
}

// ---- the moves themselves ----

fn lib() -> (Library, [DocId; 6]) {
    let mut lib = Library::new();
    let ids = ["a", "b", "c", "d", "e", "f"].map(|t| lib.add_for_tests(t, None));
    (lib, ids)
}

#[test]
fn placed_side_by_side_wherever_they_were() {
    // Every pick of the six, at every gap and into every other note: they
    // land together, in order, and the rest keep theirs.
    for pick in 1u32..63 {
        for gap in 0..6usize {
            for after in [false, true] {
                let (mut lib, ids) = lib();
                let moving: Vec<DocId> = ids.iter().enumerate().filter(|(i, _)| pick & (1 << i) != 0).map(|(_, &d)| d).collect();
                let cut = gap + usize::from(after);
                let rest = |r: &[DocId]| r.iter().copied().filter(|d| !moving.contains(d)).collect::<Vec<_>>();
                let mut want = rest(&ids[..cut]);
                want.extend(&moving);
                want.extend(rest(&ids[cut..]));
                let at = if after { DropAt::After(ids[gap]) } else { DropAt::Before(ids[gap]) };
                let old = Library::roots(&lib).to_vec();
                let changed = place_all(&mut lib, &moving, at);
                assert_eq!(lib.roots(), want, "{moving:?} {at:?}");
                assert_eq!(changed, want != old);
                let m = LastMoves { notes: moving.iter().map(|&d| (d, None)).collect(), lists: vec![(None, old.clone())], to: None, cut: false };
                put_back(&mut lib, &m);
                assert_eq!(lib.roots(), old, "and back");
            }
        }
    }
}

#[test]
fn never_into_one_of_themselves() {
    let (mut lib, [a, b, c, ..]) = lib();
    let under = lib.add_for_tests("under", Some(b));
    for at in [DropAt::Into(b), DropAt::Into(under), DropAt::Before(under), DropAt::After(under)] {
        assert!(!place_all(&mut lib, &[a, b], at), "{at:?}");
    }
    assert_eq!((lib.parent(a), lib.parent(under)), (None, Some(b)));
    assert_eq!(tops(&lib, &[a, b, under, c]), [a, b, c]);
}
