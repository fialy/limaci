//! The pin in the right panel's header: the panel stays on its top note
//! while the notes under it open in the editor.

use super::Workspace;
use crate::sidebar::Slot;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use learning_skills_core::DocId;

struct Notes {
    top: DocId,
    kid: DocId,
    grandkid: DocId,
    other: DocId,
}

/// A window on "Top" (Kid under it, Grandkid under that), its right panel
/// open; "Other" is a root of its own.
fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, Notes, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        super::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.update(|window, _| window.activate_window());
    let n = ws.update_in(cx, |ws, window, cx| {
        let n = ws.shared.update(cx, |sh, _| {
            let lib = &mut sh.library;
            let top = lib.create_note("Top", None).unwrap();
            let kid = lib.create_note("Kid", Some(top)).unwrap();
            let grandkid = lib.create_note("Grandkid", Some(kid)).unwrap();
            let other = lib.create_note("Other", None).unwrap();
            crate::persistence::save_changes(lib);
            Notes { top, kid, grandkid, other }
        });
        ws.subtree_open = true;
        ws.subtree_outline = false;
        ws.open(n.top, window, cx);
        n
    });
    cx.run_until_parked();
    (ws, n, cx)
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let at = cx.debug_bounds(selector).unwrap_or_else(|| panic!("{selector} is drawn")).center();
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

fn go(ws: &Entity<Workspace>, cx: &mut VisualTestContext, id: DocId) {
    ws.update_in(cx, |ws, window, cx| ws.open(id, window, cx));
    cx.run_until_parked();
}

/// The open note, and the note the right panel lists.
fn at(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (Option<DocId>, Option<DocId>) {
    ws.read_with(cx, |ws, cx| (ws.current, ws.subtree_root(cx)))
}

/// Clicks `id`'s row in the right panel (it's right of the sidebar's).
fn click_row(ws: &Entity<Workspace>, cx: &mut VisualTestContext, id: DocId) {
    let i = ws.read_with(cx, |ws, cx| {
        let root = ws.subtree_root(cx).unwrap();
        crate::subtree::flat_descendants(ws.lib(cx), &ws.sh(cx).subtree_collapsed, root).iter().position(|r| r.0 == id).expect("listed")
    });
    let list = ws.read_with(cx, |ws, _| ws.subtree_list_scroll.0.borrow().base_handle.bounds());
    let y = list.top() + gpui::px((i as f32 + 0.5) * crate::sidebar::PITCH);
    cx.simulate_click(gpui::point(list.center().x, y), Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn pinned_the_panel_stays_while_its_children_open_and_unpinned_it_follows(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("subtree-pin");
    let (ws, n, cx) = open(cx);
    // As before the pin: opening a child moves the panel to it.
    click_row(&ws, cx, n.kid);
    assert_eq!(at(&ws, cx), (Some(n.kid), Some(n.kid)));
    go(&ws, cx, n.top);

    click(cx, "subtree-pin-off");
    assert_eq!(at(&ws, cx), (Some(n.top), Some(n.top)));
    click_row(&ws, cx, n.kid);
    assert_eq!(at(&ws, cx), (Some(n.kid), Some(n.top)), "the child is open, the panel still on Top");
    click_row(&ws, cx, n.grandkid);
    assert_eq!(at(&ws, cx), (Some(n.grandkid), Some(n.top)), "and one further down");
    go(&ws, cx, n.other);
    assert_eq!(at(&ws, cx), (Some(n.other), Some(n.top)), "and a note from elsewhere");

    click(cx, "subtree-pin-on");
    assert_eq!(at(&ws, cx), (Some(n.other), Some(n.other)), "unpinned: the open note again");
    assert!(cx.debug_bounds("subtree-pin-off").is_some());
}

/// The panel's own work is on the note it lists, not the open one.
#[gpui::test]
fn pinned_the_plus_and_the_keys_work_on_the_pinned_note(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("subtree-pin-work");
    let (ws, n, cx) = open(cx);
    click(cx, "subtree-pin-off");
    go(&ws, cx, n.other);
    cx.simulate_keystrokes("cmd-alt-r");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.subtree_highlight), Some(n.kid), "the keys start on Top's first row");
    cx.simulate_keystrokes("j enter");
    cx.run_until_parked();
    assert_eq!(at(&ws, cx), (Some(n.grandkid), Some(n.top)));

    click(cx, "subtree-add-child-box");
    let kids = ws.read_with(cx, |ws, cx| ws.lib(cx).children(n.top).to_vec());
    assert_eq!(kids.len(), 2, "+ adds under Top");
    assert_eq!(ws.read_with(cx, |ws, _| (ws.renaming, ws.rename_slot)), (Some(kids[1]), Some(Slot::Subtree)));
}

/// The pin takes a click without taking the keys from the note.
#[gpui::test]
fn the_pin_leaves_the_keys_in_the_note(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("subtree-pin-keys");
    let (ws, _, cx) = open(cx);
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
    click(cx, "subtree-pin-off");
    assert!(cx.update(|window, cx| ws.read(cx).editor.read(cx).focus.is_focused(window)));
    assert!(ws.read_with(cx, |ws, _| ws.panel_keys.is_none()));
}

#[gpui::test]
fn a_pinned_note_deleted_lets_the_panel_follow_again(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("subtree-pin-gone");
    let (ws, n, cx) = open(cx);
    click(cx, "subtree-pin-off");
    go(&ws, cx, n.other);
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, cx| {
            sh.library.remove(n.top);
            cx.notify();
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(at(&ws, cx), (Some(n.other), Some(n.other)));
    assert_eq!(ws.read_with(cx, |ws, _| ws.subtree_pin), None, "forgotten: its id can be another note's later");
    click(cx, "subtree-pin-off");
    assert_eq!(ws.read_with(cx, |ws, _| ws.subtree_pin), Some(n.other), "the next click pins, it doesn't unpin the gone one");
}

#[gpui::test]
fn the_pin_comes_back_with_its_window(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("subtree-pin-kept");
    let (ws, n, cx) = open(cx);
    click(cx, "subtree-pin-off");
    go(&ws, cx, n.other);
    let kept = ws.read_with(cx, |ws, cx| crate::window_list::to_meta(&[ws.window_state(cx)]));
    click(cx, "subtree-pin-on");
    ws.update_in(cx, |ws, window, cx| {
        let state = crate::window_list::from_meta(&kept, ws.lib(cx)).remove(0);
        ws.apply_window_state(state, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(at(&ws, cx), (Some(n.other), Some(n.top)));
}

/// A row dropped on the header goes under the note the header names.
#[gpui::test]
fn a_row_dropped_on_the_header_goes_under_the_pinned_note(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("subtree-pin-drop");
    let (ws, n, cx) = open(cx);
    click(cx, "subtree-pin-off");
    go(&ws, cx, n.other);
    let (list, header) = ws.read_with(cx, |ws, _| (ws.subtree_list_scroll.0.borrow().base_handle.bounds(), ws.drop_zones.subtree_header.get().expect("measured")));
    // Grandkid's row, the second.
    let from = gpui::point(list.center().x, list.top() + gpui::px(1.5 * crate::sidebar::PITCH));
    let to = gpui::point(header.left() + gpui::px(40.), header.center().y);
    cx.simulate_mouse_down(from, gpui::MouseButton::Left, Modifiers::none());
    for at in [from + gpui::point(gpui::px(0.), gpui::px(-12.)), to, to] {
        cx.simulate_mouse_move(at, gpui::MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(to, gpui::MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.lib(cx).parent(n.grandkid)), Some(n.top));
    assert_eq!(at(&ws, cx), (Some(n.other), Some(n.top)));
}

/// The line over the list never moves: its arrow goes to the open note's
/// parent, by its name as it is now; without a way up it isn't there.
#[gpui::test]
fn the_arrow_goes_up_and_the_line_stays_where_it_is(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("subtree-up");
    let (ws, n, cx) = open(cx);
    let up = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.subtree_up(cx));
    let line = |cx: &mut VisualTestContext| ["subtree-line", "subtree-name", "subtree-pin-off", "subtree-add-child-box"].map(|s| cx.debug_bounds(s).expect(s));
    let was = line(cx);
    assert_eq!(was[0].size.height, gpui::px(30.));
    // The names start where the rows' titles do.
    let row = cx.debug_bounds(Box::leak(format!("doc-row-{}", n.kid.0).into_boxed_str())).unwrap();
    assert_eq!(row.size.height, was[0].size.height);
    assert_eq!(up(&ws, cx), None, "a top-level note");
    assert!(cx.debug_bounds("subtree-up").is_none(), "no arrow, grey or not");
    click(cx, "subtree-name");
    assert_eq!(at(&ws, cx).0, Some(n.top), "nor the open note's name");
    click_row(&ws, cx, n.kid);
    assert_eq!((up(&ws, cx), line(cx)), (Some(n.top), was));
    let (arrow, name) = (cx.debug_bounds("subtree-up").unwrap(), cx.debug_bounds("subtree-name").unwrap());
    assert_eq!((arrow.left(), arrow.right(), arrow.size.height), (was[0].left(), name.left(), was[0].size.height), "in its room");
    click_row(&ws, cx, n.grandkid);
    assert_eq!((at(&ws, cx), up(&ws, cx), line(cx)), ((Some(n.grandkid), Some(n.grandkid)), Some(n.kid), was), "one with no notes under it too");
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.set_title(n.kid, "Renamed")));
    cx.run_until_parked();
    click(cx, "subtree-up");
    assert_eq!(at(&ws, cx).0, Some(n.kid));
    click(cx, "subtree-up");
    assert_eq!((at(&ws, cx).0, line(cx)), (Some(n.top), was));
}

/// Back by the arrow or the name, the pin goes off and that's kept; a note
/// opened any other way leaves it.
#[gpui::test]
fn going_back_takes_the_pin_off(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("subtree-back-pin");
    let (ws, n, cx) = open(cx);
    let pin = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| (ws.subtree_pin, ws.window_state(cx).subtree_pin));
    let up = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.subtree_up(cx));
    click(cx, "subtree-pin-off");
    click_row(&ws, cx, n.kid);
    click_row(&ws, cx, n.grandkid);
    assert_eq!(pin(&ws, cx), (Some(n.top), Some(n.top)), "its rows leave the pin");
    // Under the pinned note: up is the open note's own parent.
    click(cx, "subtree-up");
    assert_eq!((at(&ws, cx), pin(&ws, cx)), ((Some(n.kid), Some(n.kid)), (None, None)));
    // The name: the pinned note itself.
    go(&ws, cx, n.top);
    click(cx, "subtree-pin-off");
    go(&ws, cx, n.grandkid);
    click(cx, "subtree-name");
    assert_eq!((at(&ws, cx), pin(&ws, cx)), ((Some(n.top), Some(n.top)), (None, None)));
    // On a note from elsewhere the arrow has no way up, the name has.
    go(&ws, cx, n.kid);
    click(cx, "subtree-pin-off");
    for other in [n.other, n.top] {
        go(&ws, cx, other);
        assert_eq!(up(&ws, cx), None);
        assert!(cx.debug_bounds("subtree-up").is_none());
        assert_eq!((at(&ws, cx), pin(&ws, cx).0), ((Some(other), Some(n.kid)), Some(n.kid)));
    }
    click(cx, "subtree-name");
    assert_eq!((at(&ws, cx), pin(&ws, cx).0), ((Some(n.kid), Some(n.kid)), None));
    // Pinned and open: up is its parent, unpinned.
    click(cx, "subtree-pin-off");
    click(cx, "subtree-up");
    assert_eq!((at(&ws, cx), pin(&ws, cx).0), ((Some(n.top), Some(n.top)), None));
}

/// The parent deleted: the arrow never names or opens a note in Deleted
/// Notes.
#[gpui::test]
fn a_deleted_parent_is_no_way_back(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("subtree-back-gone");
    let (ws, n, cx) = open(cx);
    go(&ws, cx, n.kid);
    assert!(ws.read_with(cx, |ws, cx| ws.subtree_up(cx)).is_some());
    ws.update_in(cx, |ws, window, cx| ws.remove_notes_now(&[n.top], window, cx));
    cx.run_until_parked();
    ws.read_with(cx, |ws, cx| {
        assert!(!ws.lib(cx).contains(n.top));
        assert!(ws.subtree_up(cx).is_none_or(|id| ws.lib(cx).contains(id)));
        assert!(ws.subtree_back(cx).is_none_or(|id| ws.lib(cx).contains(id)));
    });
}

/// By its keys: up from the first row is the line, Return goes back, and
/// down is the list again.
#[gpui::test]
fn the_way_back_by_the_keyboard(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("subtree-back-keys");
    let (ws, n, cx) = open(cx);
    let keys = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        ws.update_in(cx, |ws, window, cx| ws.give_panel_keys(crate::app::PanelKeys::Subtree, window, cx));
        cx.run_until_parked();
    };
    let on = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, _| ws.subtree_highlight);
    keys(&ws, cx);
    cx.simulate_keystrokes("k");
    assert_eq!(on(&ws, cx), Some(n.kid), "nowhere to go back to: the first row");
    go(&ws, cx, n.kid);
    keys(&ws, cx);
    assert_eq!(on(&ws, cx), Some(n.grandkid));
    cx.simulate_keystrokes("k");
    cx.run_until_parked();
    let (ring, line) = (cx.debug_bounds("panel-key-row").unwrap(), cx.debug_bounds("subtree-line").unwrap());
    assert_eq!(ring, line);
    cx.simulate_keystrokes("j");
    assert_eq!(on(&ws, cx), Some(n.grandkid));
    cx.simulate_keystrokes("k enter");
    cx.run_until_parked();
    assert_eq!(at(&ws, cx).0, Some(n.top));
    // From a note with none under it.
    go(&ws, cx, n.grandkid);
    keys(&ws, cx);
    cx.simulate_keystrokes("k enter");
    cx.run_until_parked();
    assert_eq!(at(&ws, cx).0, Some(n.kid));
    // Pinned, two down: a row whose note is the way up is still a row.
    go(&ws, cx, n.top);
    click(cx, "subtree-pin-off");
    go(&ws, cx, n.grandkid);
    keys(&ws, cx);
    cx.simulate_keystrokes("g g");
    assert_eq!(on(&ws, cx), Some(n.kid));
    cx.simulate_keystrokes("k enter");
    cx.run_until_parked();
    assert_eq!((at(&ws, cx), ws.read_with(cx, |ws, _| ws.subtree_pin)), ((Some(n.kid), Some(n.kid)), None));
}

const LINE: [&str; 6] = ["subtree-line", "subtree-up", "subtree-name", "subtree-empty", "subtree-pin-off", "subtree-add-child-box"];

/// Which of `LINE` are drawn.
fn drawn(cx: &mut VisualTestContext) -> Vec<&'static str> {
    LINE.into_iter().filter(|s| cx.debug_bounds(s).is_some()).collect()
}

/// The new tab page has no note: nothing in the right list. A list pinned
/// on a note stays there.
#[gpui::test]
fn the_right_list_is_empty_on_the_new_tab_page(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("subtree-new-tab");
    let (ws, n, cx) = open(cx);
    ws.update_in(cx, |ws, window, cx| ws.open_new_tab(ws.panes.focused, window, cx));
    cx.run_until_parked();
    assert_eq!(at(&ws, cx), (None, None));
    assert!(cx.debug_bounds("subtree-panel").is_some(), "the panel itself stays");
    assert_eq!(drawn(cx), Vec::<&str>::new());
    // Its keys have nothing to land on.
    ws.update_in(cx, |ws, window, cx| ws.give_panel_keys(crate::app::PanelKeys::Subtree, window, cx));
    cx.simulate_keystrokes("k j enter");
    cx.run_until_parked();
    assert_eq!(at(&ws, cx).0, None);
    assert!(cx.debug_bounds("panel-key-row").is_none());

    go(&ws, cx, n.top);
    click(cx, "subtree-pin-off");
    ws.update_in(cx, |ws, window, cx| ws.open_new_tab(ws.panes.focused, window, cx));
    cx.run_until_parked();
    assert_eq!(at(&ws, cx), (None, Some(n.top)));
    click(cx, "subtree-name");
    assert_eq!(at(&ws, cx).0, Some(n.top), "the pinned note's name is the way back");
}

/// A note with no title and no parent has no name on the line; a title
/// brings it, and nothing moves.
#[gpui::test]
fn a_new_note_has_no_name_on_the_line_and_nothing_moves(cx: &mut TestAppContext) {
    let _dir = crate::persistence::TestDir::new("subtree-new-note");
    let (ws, n, cx) = open(cx);
    go(&ws, cx, n.other);
    let named = LINE.map(|s| cx.debug_bounds(s));
    let title = |ws: &Entity<Workspace>, cx: &mut VisualTestContext, id: DocId, t: &str| {
        ws.update(cx, |ws, cx| {
            ws.shared.update(cx, |sh, cx| {
                sh.library.set_title(id, t);
                cx.notify();
            });
            cx.notify();
        });
        cx.run_until_parked();
    };
    title(&ws, cx, n.other, "");
    assert_eq!(drawn(cx), ["subtree-line", "subtree-empty", "subtree-pin-off", "subtree-add-child-box"]);
    for (s, was) in LINE.into_iter().zip(named).filter(|(s, _)| *s != "subtree-name") {
        assert_eq!(cx.debug_bounds(s), was, "{s} stays");
    }
    // The keys up: the + keeps the ring, not the empty line.
    ws.update_in(cx, |ws, window, cx| ws.give_panel_keys(crate::app::PanelKeys::Subtree, window, cx));
    cx.simulate_keystrokes("k");
    cx.run_until_parked();
    let (ring, plus) = (cx.debug_bounds("panel-key-row").unwrap(), cx.debug_bounds("subtree-add-child-box").unwrap());
    assert!(plus.contains(&ring.center()));
    title(&ws, cx, n.other, "Other");
    assert_eq!(LINE.map(|s| cx.debug_bounds(s)), named, "the name at its place");

    // With notes under it: still no name, and up stays on the first row.
    go(&ws, cx, n.top);
    title(&ws, cx, n.top, "");
    assert_eq!(drawn(cx), ["subtree-line", "subtree-pin-off", "subtree-add-child-box"]);
    ws.update_in(cx, |ws, window, cx| ws.give_panel_keys(crate::app::PanelKeys::Subtree, window, cx));
    cx.simulate_keystrokes("k");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.subtree_highlight), Some(n.kid));

    // Pinned, with another note open: its name is the way back.
    click(cx, "subtree-pin-off");
    go(&ws, cx, n.other);
    click(cx, "subtree-name");
    assert_eq!(at(&ws, cx).0, Some(n.top));

    // With a parent, a note without a title keeps its line whole.
    title(&ws, cx, n.kid, "");
    go(&ws, cx, n.kid);
    assert_eq!(drawn(cx), ["subtree-line", "subtree-up", "subtree-name", "subtree-pin-off", "subtree-add-child-box"]);
}
