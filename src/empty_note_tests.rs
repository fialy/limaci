//! A new note with nothing in it goes when it's left, but not while it's
//! still wanted.

use crate::app::Workspace;
use crate::persistence::{self, TestDir};
use gpui::{Entity, Focusable, TestAppContext, VisualTestContext};
use learning_skills_core::DocId;

fn open<'a>(cx: &'a mut TestAppContext, name: &str) -> (TestDir, Entity<Workspace>, &'a mut VisualTestContext) {
    let dir = TestDir::new(name);
    persistence::write_meta(crate::update_check::CHECKED_KEY, &persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (dir, ws, cx)
}

fn keys(cx: &mut VisualTestContext, k: &str) {
    cx.simulate_keystrokes(k);
    cx.run_until_parked();
}

/// ⌘N, nothing typed: the new note, and the one open before.
fn blank(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (DocId, DocId) {
    let before = ws.read_with(cx, |ws, _| ws.current).unwrap();
    keys(cx, "cmd-n");
    let new = ws.read_with(cx, |ws, _| ws.current).unwrap();
    assert_ne!(new, before);
    (new, before)
}

fn exists(id: DocId) -> bool {
    persistence::load().expect("the temporary library").contains(id)
}

/// `id`'s words, as saved.
fn words(id: DocId) -> Option<String> {
    persistence::load().expect("the temporary library").get(id).map(|d| d.blocks.iter().map(|b| b.text.text.as_str()).collect())
}

/// Typed in the text of the focused group.
fn write(ws: &Entity<Workspace>, cx: &mut VisualTestContext, text: &str) {
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| assert!(ws.editor.focus_handle(cx).is_focused(window)));
    cx.simulate_input(text);
    cx.run_until_parked();
}

/// One window, the empty note in both groups; the right one goes on to
/// another note, by opening it or by ⌘N.
fn left_in_one_group(cx: &mut TestAppContext, name: &str, by_new_note: bool) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, name);
    let (new, other) = blank(&ws, cx);
    let left = ws.read_with(cx, |ws, _| ws.panes.focused);
    ws.update_in(cx, |ws, window, cx| ws.open_to_the_right(new, window, cx));
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.current == Some(new) && ws.parked_show(new)));
    if by_new_note {
        keys(cx, "cmd-n");
    } else {
        ws.update_in(cx, |ws, window, cx| ws.open(other, window, cx));
        cx.run_until_parked();
    }
    ws.update_in(cx, |ws, window, cx| ws.focus_pane(left, window, cx));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.current), Some(new), "the left group still shows it");
    write(&ws, cx, "kept");
    assert_eq!(words(new).as_deref(), Some("kept"));
}

#[gpui::test]
fn an_empty_note_left_in_one_group_stays_in_the_other(cx: &mut TestAppContext) {
    left_in_one_group(cx, "empty-two-groups", false);
}

#[gpui::test]
fn an_empty_note_left_by_another_new_one_stays_in_the_other_group(cx: &mut TestAppContext) {
    left_in_one_group(cx, "empty-two-groups-new", true);
}

/// Two windows with the empty note: left in the second, it stays in the
/// first; left there too, it goes.
#[gpui::test]
fn an_empty_note_left_in_one_window_stays_in_the_other(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let mut second = cx.clone();
    let (_dir, ws, cx) = open(cx, "empty-two-windows");
    let (new, other) = blank(&ws, cx);
    let (b, bcx) = second.add_window_view(|window, cx| Workspace::new_window_in(Some(new), window, cx));
    bcx.run_until_parked();
    b.update_in(bcx, |ws, window, cx| ws.open(other, window, cx));
    bcx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.current), Some(new), "the first window still shows it");
    cx.update(|window, _| window.activate_window());
    write(&ws, cx, "k");
    assert_eq!(words(new).as_deref(), Some("k"));
    keys(cx, "backspace");
    ws.update_in(cx, |ws, window, cx| ws.open(other, window, cx));
    cx.run_until_parked();
    assert!(!exists(new), "left everywhere");
}

/// A file pasted into the note shown, and that note left for `other`
/// before it's stored (`run_until_parked` stores it).
fn paste_and_leave(ws: &Entity<Workspace>, cx: &mut VisualTestContext, file: std::path::PathBuf, other: DocId) {
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            let (place, rev) = (ed.core.place_for(None), ed.core.revision());
            cx.emit(crate::editor::EditorEvent::StorePictures { paths: vec![file], place, rev });
        })
    });
    ws.update_in(cx, |ws, window, cx| ws.open(other, window, cx));
}

/// A picture on its way into an empty note is in it, also when the note was
/// left meanwhile.
#[gpui::test]
fn a_picture_goes_into_an_empty_note_that_was_left(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (dir, ws, cx) = open(cx, "empty-picture");
    let file = dir.0.join("sync-test.png");
    image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 30, 30, 255])).save(&file).unwrap();
    let (new, other) = blank(&ws, cx);
    paste_and_leave(&ws, cx, file, other);
    cx.run_until_parked();
    let lib = persistence::load().unwrap();
    let note = lib.get(new).expect("the note stayed");
    assert!(note.blocks.iter().any(|b| matches!(b.kind, learning_skills_core::BlockKind::Image { .. })), "with its picture");
}

/// One that can't be stored leaves no empty note behind.
#[gpui::test]
fn a_picture_that_cant_be_stored_leaves_no_empty_note(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (dir, ws, cx) = open(cx, "empty-picture-bad");
    let (new, other) = blank(&ws, cx);
    paste_and_leave(&ws, cx, dir.0.join("isnt-there.png"), other);
    cx.run_until_parked();
    assert!(!exists(new));
}

/// The tab of an empty note dragged to another group (or to a side, a new
/// one): the note goes along, and what's typed next is in it.
fn tab_dragged(cx: &mut TestAppContext, name: &str, split: bool) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, name);
    let first = ws.read_with(cx, |ws, _| ws.current).unwrap();
    let from = ws.read_with(cx, |ws, _| ws.panes.focused);
    let to = if split {
        from
    } else {
        ws.update_in(cx, |ws, window, cx| ws.open_to_the_right(first, window, cx));
        cx.run_until_parked();
        let to = ws.read_with(cx, |ws, _| ws.panes.focused);
        ws.update_in(cx, |ws, window, cx| ws.focus_pane(from, window, cx));
        cx.run_until_parked();
        to
    };
    // In a tab of its own, beside the first note's.
    keys(cx, "cmd-t");
    cx.simulate_input("a");
    keys(cx, "backspace");
    let (new, index) = ws.read_with(cx, |ws, _| (ws.current.unwrap(), ws.tabs.active()));
    assert!(ws.read_with(cx, |ws, _| ws.tabs.len() == 2) && new != first);
    // Let go in the group's middle, or at its right side.
    let b = ws.read_with(cx, |ws, _| ws.drop_zones.panes.borrow().iter().find(|(p, _)| *p == to).map(|(_, b)| *b)).expect("the group as drawn");
    let at = if split { gpui::point(b.right() - gpui::px(12.), b.center().y) } else { b.center() };
    ws.update_in(cx, |ws, window, cx| ws.drop_tab_on_pane(crate::app::TabDrag { pane: from, index, id: new }, to, at, window, cx));
    cx.run_until_parked();
    assert!(exists(new), "the note went along");
    ws.read_with(cx, |ws, _| {
        assert_eq!(ws.current, Some(new));
        assert_ne!(ws.panes.focused, from);
    });
    write(&ws, cx, "k");
    assert_eq!(words(new).as_deref(), Some("k"));
    // Emptied and left there, it goes as ever.
    keys(cx, "backspace");
    ws.update_in(cx, |ws, window, cx| ws.open(first, window, cx));
    cx.run_until_parked();
    assert!(!exists(new));
}

#[gpui::test]
fn an_empty_notes_tab_dragged_to_another_group(cx: &mut TestAppContext) {
    tab_dragged(cx, "empty-drag", false);
}

#[gpui::test]
fn an_empty_notes_tab_dragged_to_a_side(cx: &mut TestAppContext) {
    tab_dragged(cx, "empty-drag-side", true);
}

/// It can't be stored, but the note is being named in the sidebar by then:
/// the note stays, and gets the title.
#[gpui::test]
fn a_title_typed_while_a_picture_fails_is_kept(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (dir, ws, cx) = open(cx, "empty-picture-title");
    let (new, other) = blank(&ws, cx);
    paste_and_leave(&ws, cx, dir.0.join("isnt-there.png"), other);
    ws.update_in(cx, |ws, window, cx| {
        ws.start_rename(new, Some(crate::sidebar::Slot::Tree), window, cx);
        ws.rename_field.update(cx, |f, cx| f.set_text("Named", cx));
    });
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| ws.commit_rename(window, cx));
    cx.run_until_parked();
    assert_eq!(persistence::load().unwrap().get(new).map(|d| d.title.text.clone()).as_deref(), Some("Named"));
}

/// The note gets another id while its picture is stored: it goes there.
#[gpui::test]
fn a_picture_follows_its_note_to_another_id(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (dir, ws, cx) = open(cx, "empty-picture-id");
    let file = dir.0.join("sync-test.png");
    image::RgbaImage::from_pixel(4, 3, image::Rgba([200, 30, 30, 255])).save(&file).unwrap();
    let (new, other) = blank(&ws, cx);
    let now = ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let id = sh.library.create_note("SYNC TEST its other id", None).unwrap();
            persistence::save_changes(&mut sh.library);
            id
        })
    });
    paste_and_leave(&ws, cx, file, other);
    ws.update(cx, |ws, _| ws.picture_jobs.follow_notes(&[(new, now)].into_iter().collect()));
    cx.run_until_parked();
    let lib = persistence::load().unwrap();
    assert!(lib.get(now).unwrap().blocks.iter().any(|b| matches!(b.kind, learning_skills_core::BlockKind::Image { .. })));
}

/// An empty new note goes with its group, however it came there: made
/// there by ⌘N, or its tab dragged there; not while another group has it.
#[gpui::test]
fn an_empty_note_goes_with_its_group(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let (_dir, ws, cx) = open(cx, "empty-group-closed");
    let first = ws.read_with(cx, |ws, _| ws.current).unwrap();
    let left = ws.read_with(cx, |ws, _| ws.panes.focused);
    let close_right = |cx: &mut VisualTestContext| {
        ws.update_in(cx, |ws, window, cx| {
            assert_ne!(ws.panes.focused, left);
            ws.close_pane(ws.panes.focused, window, cx);
            assert_eq!(ws.panes.focused, left);
        });
        cx.run_until_parked();
    };
    // By Cmd-N.
    ws.update_in(cx, |ws, window, cx| ws.open_to_the_right(first, window, cx));
    cx.run_until_parked();
    let (new, _) = blank(&ws, cx);
    close_right(cx);
    assert!(!exists(new), "made there");
    // Dragged there.
    keys(cx, "cmd-t");
    cx.simulate_input("a");
    keys(cx, "backspace");
    let (new, index) = ws.read_with(cx, |ws, _| (ws.current.unwrap(), ws.tabs.active()));
    let b = ws.read_with(cx, |ws, _| ws.drop_zones.panes.borrow()[0].1);
    let at = gpui::point(b.right() - gpui::px(12.), b.center().y);
    ws.update_in(cx, |ws, window, cx| ws.drop_tab_on_pane(crate::app::TabDrag { pane: left, index, id: new }, left, at, window, cx));
    cx.run_until_parked();
    assert!(exists(new));
    close_right(cx);
    assert!(!exists(new), "dragged there");
    // In both groups: it stays in the other.
    let (new, _) = blank(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.open_to_the_right(new, window, cx));
    cx.run_until_parked();
    close_right(cx);
    assert_eq!(ws.read_with(cx, |ws, _| ws.current), Some(new));
    write(&ws, cx, "kept");
    assert_eq!(words(new).as_deref(), Some("kept"));
}
