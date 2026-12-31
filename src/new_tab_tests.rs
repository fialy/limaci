//! The new tab page (`new_tab`).

// Not `super::*`: it would bring in `gpui::test` in place of `test`.
use super::{BLOCK_W, ROW_H};
use crate::app::{CloseTab, OpenSearch, ReopenClosedTab, Workspace};
use crate::persistence;
use crate::tabs::NEW_TAB;
use gpui::{ClipboardItem, Entity, EntityInputHandler, Focusable, Modifiers, TestAppContext, VisualTestContext, point, px};
use learning_skills_core::DocId;

fn init(cx: &mut TestAppContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
}

fn launch(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.run_until_parked();
    (ws, cx)
}

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    init(cx);
    launch(cx)
}

/// The open note, and two more.
fn notes(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> [DocId; 3] {
    ws.read_with(cx, |ws, cx| {
        let lib = ws.lib(cx);
        let first = ws.current.unwrap();
        let mut more = lib.roots().iter().chain(lib.children(first)).copied().filter(|&d| d != first);
        [first, more.next().unwrap(), more.next().unwrap()]
    })
}

fn recent(ws: &Entity<Workspace>, cx: &mut VisualTestContext, ids: &[DocId]) {
    ws.update(cx, |ws, _| ids.iter().for_each(|&id| ws.search.recent.push(id)));
}

fn keys(cx: &mut VisualTestContext, k: &str) {
    cx.simulate_keystrokes(k);
    cx.run_until_parked();
}

fn typed(cx: &mut VisualTestContext, t: &str) {
    cx.simulate_input(t);
    cx.run_until_parked();
}

fn count(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> usize {
    ws.read_with(cx, |ws, cx| ws.lib(cx).len())
}

fn listed(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("new-tab-list").is_some()
}

fn in_title(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    ws.update_in(cx, |ws, window, cx| ws.rename_field.focus_handle(cx).is_focused(window))
}

fn in_text(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    ws.update_in(cx, |ws, window, cx| ws.editor.focus_handle(cx).is_focused(window))
}

fn ids(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<DocId> {
    ws.read_with(cx, |ws, _| ws.tabs.tabs().iter().map(|t| t.id).collect())
}

fn title_of(ws: &Entity<Workspace>, cx: &mut VisualTestContext, id: DocId) -> String {
    ws.read_with(cx, |ws, cx| ws.lib(cx).get(id).unwrap().title.text.clone())
}

#[gpui::test]
fn plus_and_cmd_t_open_the_page_and_make_no_note(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-none");
    let (ws, cx) = open(cx);
    let [first, ..] = notes(&ws, cx);
    let n = count(&ws, cx);
    keys(cx, "cmd-t");
    assert!(ws.read_with(cx, |ws, _| ws.on_new_tab() && ws.current.is_none()));
    assert!(listed(cx) && in_title(&ws, cx));
    assert!(!ws.read_with(cx, |ws, _| ws.search.open), "no search");
    assert_eq!(ids(&ws, cx), [first, NEW_TAB]);
    // One empty tab in a group: + goes to it, also from another tab.
    ws.update_in(cx, |ws, window, cx| ws.switch_tab(0, window, cx));
    cx.run_until_parked();
    assert!(!listed(cx));
    let at = cx.debug_bounds("tab-new-0").unwrap().center();
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(ids(&ws, cx), [first, NEW_TAB]);
    assert!(listed(cx) && in_title(&ws, cx));
    keys(cx, "cmd-t");
    assert_eq!(ids(&ws, cx), [first, NEW_TAB]);
    // Closed: nothing left, and nothing to bring back.
    cx.dispatch_action(CloseTab);
    cx.run_until_parked();
    assert_eq!(ids(&ws, cx), [first]);
    assert_eq!(ws.read_with(cx, |ws, _| ws.current), Some(first));
    cx.dispatch_action(ReopenClosedTab);
    cx.run_until_parked();
    assert_eq!(ids(&ws, cx), [first]);
    assert_eq!(count(&ws, cx), n);
    assert_eq!(persistence::load().unwrap().len(), n, "nor on disk");
}

#[gpui::test]
fn the_first_character_of_the_title_makes_the_note(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-title");
    let (ws, cx) = open(cx);
    let n = count(&ws, cx);
    keys(cx, "cmd-t");
    typed(cx, "R");
    let id = ws.read_with(cx, |ws, _| ws.current).expect("a note");
    assert_eq!(count(&ws, cx), n + 1);
    assert!(!listed(cx) && in_title(&ws, cx));
    ws.read_with(cx, |ws, cx| {
        assert!(ws.lib(cx).roots().contains(&id), "at the top level");
        assert!(ws.sh(cx).made_here.contains(&id));
        assert_eq!(ws.tabs.active_tab().map(|t| t.id), Some(id), "in the same tab");
        assert_eq!(ws.tabs.len(), 2);
    });
    typed(cx, "ust notes");
    assert_eq!(title_of(&ws, cx, id), "Rust notes");
    assert_eq!(persistence::load().unwrap().get(id).unwrap().title.text, "Rust notes", "on disk");
    // Return: on to the text.
    keys(cx, "enter");
    assert!(in_text(&ws, cx));
    typed(cx, "Body");
    let lib = persistence::load().unwrap();
    assert_eq!(lib.get(id).unwrap().title.text, "Rust notes");
    assert!(lib.get(id).unwrap().blocks.iter().any(|b| b.text.text == "Body"));
}

#[gpui::test]
fn the_first_character_of_the_text_makes_the_note_and_undo_goes_on(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-text");
    let (ws, cx) = open(cx);
    let n = count(&ws, cx);
    keys(cx, "cmd-t enter");
    assert!(!listed(cx) && in_text(&ws, cx), "the caret in the text, the list gone");
    assert_eq!(count(&ws, cx), n, "still no note");
    typed(cx, "Hello");
    let id = ws.read_with(cx, |ws, _| ws.current).expect("a note");
    let text = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.lib(cx).get(id).unwrap().blocks.iter().map(|b| b.text.text.clone()).collect::<String>());
    assert_eq!(text(&ws, cx), "Hello");
    assert_eq!(count(&ws, cx), n + 1);
    assert!(in_text(&ws, cx));
    ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.get_mut(id).unwrap().created_at = 1000));
    keys(cx, "cmd-z");
    assert_eq!(text(&ws, cx), "", "undone, back to before the note was made");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.lib(cx).get(id).unwrap().created_at), 1000, "made when it was");
    keys(cx, "cmd-shift-z");
    assert_eq!(text(&ws, cx), "Hello");
}

/// A paste is one change of the field; an accent is composed first.
#[gpui::test]
fn a_paste_and_a_composed_accent_lose_nothing(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-paste");
    let (ws, cx) = open(cx);
    keys(cx, "cmd-t");
    cx.write_to_clipboard(ClipboardItem::new_string("A pasted title".into()));
    keys(cx, "cmd-v");
    let id = ws.read_with(cx, |ws, _| ws.current).expect("a note");
    assert_eq!(title_of(&ws, cx, id), "A pasted title");
    keys(cx, "cmd-t");
    ws.update_in(cx, |ws, window, cx| ws.rename_field.update(cx, |f, cx| f.replace_and_mark_text_in_range(None, "´", None, window, cx)));
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| ws.rename_field.update(cx, |f, cx| f.replace_text_in_range(None, "é", window, cx)));
    cx.run_until_parked();
    let id = ws.read_with(cx, |ws, _| ws.current).expect("a note");
    assert_eq!(title_of(&ws, cx, id), "é");
}

#[gpui::test]
fn deleting_everything_brings_the_list_back_and_the_empty_note_goes(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-emptied");
    let (ws, cx) = open(cx);
    let [first, other, _] = notes(&ws, cx);
    let n = count(&ws, cx);
    keys(cx, "cmd-t");
    typed(cx, "ab");
    keys(cx, "backspace backspace");
    assert!(listed(cx) && in_title(&ws, cx));
    // + again: this one.
    keys(cx, "cmd-t");
    assert_eq!(ids(&ws, cx).len(), 2);
    ws.update_in(cx, |ws, window, cx| ws.switch_tab(0, window, cx));
    cx.run_until_parked();
    assert_eq!((count(&ws, cx), ids(&ws, cx)), (n, vec![first]), "left: gone");
    // Named and kept first, then cleared: the same.
    keys(cx, "cmd-t");
    typed(cx, "ab");
    keys(cx, "enter");
    let made = ws.read_with(cx, |ws, _| ws.current).unwrap();
    ws.update_in(cx, |ws, window, cx| ws.start_rename(made, None, window, cx));
    keys(cx, "cmd-a backspace");
    assert!(listed(cx), "the list again");
    recent(&ws, cx, &[other]);
    keys(cx, "down down enter");
    assert_eq!(ids(&ws, cx), [first, other], "picked in this same tab");
    assert_eq!(count(&ws, cx), n, "the emptied note went");
}

#[gpui::test]
fn a_recent_note_opens_in_the_same_tab_and_open_ones_arent_listed(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-recent");
    let (ws, cx) = open(cx);
    let [first, a, b] = notes(&ws, cx);
    recent(&ws, cx, &[a, b, first]);
    keys(cx, "cmd-t");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.new_tab_notes(cx)), [b, a], "the open note isn't there");
    let row = cx.debug_bounds("new-tab-row-1").unwrap();
    assert_eq!(row.size.height, px(ROW_H));
    cx.simulate_click(row.center(), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(ids(&ws, cx), [first, b]);
    assert_eq!(ws.read_with(cx, |ws, _| (ws.current, ws.nav_history.clone())), (Some(b), vec![b]));
    // One open in the group already (from the search, the sidebar): its tab.
    keys(cx, "cmd-t");
    ws.update_in(cx, |ws, window, cx| ws.open(first, window, cx));
    cx.run_until_parked();
    assert_eq!(ids(&ws, cx), [first, b], "the empty tab went");
    assert_eq!(ws.read_with(cx, |ws, _| ws.current), Some(first));
}

#[gpui::test]
fn the_search_opened_from_the_page_opens_in_this_tab(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-search");
    let (ws, cx) = open(cx);
    let [first, a, _] = notes(&ws, cx);
    keys(cx, "cmd-t down enter");
    assert!(ws.read_with(cx, |ws, _| ws.search.open), "the first row");
    keys(cx, "escape");
    assert!(listed(cx) && in_title(&ws, cx), "back on the page");
    cx.dispatch_action(OpenSearch);
    cx.run_until_parked();
    use crate::search_overlay::SearchHost;
    ws.update_in(cx, |ws, window, cx| ws.open_hit(a, window, cx));
    cx.run_until_parked();
    assert_eq!(ids(&ws, cx), [first, a]);
}

#[gpui::test]
fn the_keys_go_into_the_list_and_back(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-keys");
    let (ws, cx) = open(cx);
    let [_, a, b] = notes(&ws, cx);
    recent(&ws, cx, &[a, b]);
    let row = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, _| ws.new_tab.row);
    keys(cx, "cmd-t");
    keys(cx, "down down down down down");
    assert_eq!(row(&ws, cx), Some(2), "stops at the last");
    assert!(cx.debug_bounds("new-tab-picked").is_some());
    keys(cx, "up up");
    assert_eq!(row(&ws, cx), Some(0));
    keys(cx, "up");
    assert_eq!(row(&ws, cx), None, "the title");
    keys(cx, "down escape");
    assert_eq!(row(&ws, cx), None);
    keys(cx, "escape");
    assert!(listed(cx) && in_title(&ws, cx), "Escape stays in the title");
    // Vim keys: j and k in the list, letters in the title.
    ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| ed.set_vim(true, false, cx)));
    cx.run_until_parked();
    keys(cx, "down j");
    assert_eq!(row(&ws, cx), Some(1));
    keys(cx, "k");
    assert_eq!(row(&ws, cx), Some(0));
    ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| ed.set_vim(false, false, cx)));
    cx.run_until_parked();
    cx.run_until_parked();
    // Without them a letter goes to the title.
    keys(cx, "j");
    let id = ws.read_with(cx, |ws, _| ws.current).expect("a note");
    assert_eq!(title_of(&ws, cx, id), "j");
}

#[gpui::test]
fn a_click_beside_the_list_goes_to_the_text(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-click");
    let (ws, cx) = open(cx);
    keys(cx, "cmd-t");
    let (pane, list) = (cx.debug_bounds("pane-0").unwrap(), cx.debug_bounds("new-tab-list").unwrap());
    assert!(list.size.width <= px(BLOCK_W));
    let mid = f32::from(list.center().x - pane.center().x).abs();
    assert!(mid < 2., "centred across: {mid}");
    cx.simulate_click(point(pane.center().x, pane.bottom() - px(10.)), Modifiers::none());
    cx.run_until_parked();
    assert!(!listed(cx) && in_text(&ws, cx));
    assert!(ws.read_with(cx, |ws, _| ws.on_new_tab()), "still no note");
}

#[gpui::test]
fn the_next_start_has_no_empty_tab(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-restart");
    let (ws, cx) = open(cx);
    let [first, a, _] = notes(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.open_in_new_tab(a, false, window, cx));
    keys(cx, "cmd-t");
    ws.read_with(cx, |ws, cx| {
        assert!(ws.tabs.to_meta().ends_with("|1"), "{}", ws.tabs.to_meta());
        assert!(!ws.tabs.to_meta().contains(&u64::MAX.to_string()));
        let state = ws.window_state(cx);
        assert_eq!(state.panes[0].1.tabs.iter().map(|t| t.id).collect::<Vec<_>>(), [first, a]);
        assert_eq!(ws.session.note, Some(a), "the tab beside it");
    });
}

#[gpui::test]
fn two_groups_each_have_their_own_page(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-groups");
    let (ws, cx) = open(cx);
    let [first, a, _] = notes(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.open_to_the_right(a, window, cx));
    keys(cx, "cmd-t");
    ws.update_in(cx, |ws, window, cx| ws.open_new_tab(0, window, cx));
    cx.run_until_parked();
    ws.read_with(cx, |ws, _| {
        assert_eq!(ws.panes.focused, 0);
        assert!(ws.on_new_tab() && ws.panes.parked[&1].new_tab.open);
    });
    typed(cx, "Left");
    ws.read_with(cx, |ws, _| {
        assert!(!ws.on_new_tab());
        assert!(ws.panes.parked[&1].new_tab.open && ws.panes.parked[&1].current.is_none(), "the other is still empty");
    });
    // The other group's page, once its note's tab is closed.
    let n = count(&ws, cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.focus_pane(1, window, cx);
        ws.close_tab(0, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(ids(&ws, cx), [NEW_TAB]);
    assert!(listed(cx) && in_title(&ws, cx));
    // The only tab of its group: the group closes with it.
    cx.dispatch_action(CloseTab);
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.panes.count()), 1);
    assert_eq!(ids(&ws, cx)[0], first);
    assert_eq!(count(&ws, cx), n);
}

/// Deleting notes leaves the page.
#[gpui::test]
fn deleting_a_note_leaves_the_page(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-delete");
    let (ws, cx) = open(cx);
    let [first, a, _] = notes(&ws, cx);
    keys(cx, "cmd-t");
    ws.update_in(cx, |ws, window, cx| ws.delete_doc_now(a, Some(1), window, cx));
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.on_new_tab()) && listed(cx));
    // The note beside it deleted while shown: the page is what's left.
    ws.update_in(cx, |ws, window, cx| {
        ws.switch_tab(0, window, cx);
        ws.delete_doc_now(first, Some(1), window, cx);
    });
    cx.run_until_parked();
    assert_eq!(ids(&ws, cx), [NEW_TAB]);
    assert!(ws.read_with(cx, |ws, _| ws.on_new_tab()) && listed(cx) && in_title(&ws, cx));
}

/// No note's buttons, and a tab menu with only what's a tab's.
#[gpui::test]
fn the_menu_shows_only_what_the_page_has(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-menu");
    let (ws, cx) = open(cx);
    keys(cx, "cmd-t");
    assert!(cx.debug_bounds("ed-opts").is_none(), "no menu button");
    assert_eq!(ws.read_with(cx, |ws, cx| crate::tabs::title(ws.lib(cx), NEW_TAB)), "New tab");
    ws.update(cx, |ws, cx| {
        ws.row_menu = Some(crate::sidebar::RowMenu { row: crate::sidebar::RowKey::Tab(NEW_TAB), pos: point(px(300.), px(60.)), corner: gpui::Anchor::TopLeft });
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("tab-menu-close").is_some(), "the tab's own items");
    assert!(cx.debug_bounds("tab-menu-open-right").is_none(), "none of a note's");
}

/// Another app in front and back: the title still takes what's typed.
#[gpui::test]
fn the_title_takes_the_keys_after_another_app(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-away");
    let (ws, cx) = open(cx);
    cx.update(|window, _| window.activate_window());
    keys(cx, "cmd-t");
    cx.deactivate_window();
    cx.run_until_parked();
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    typed(cx, "Back");
    let id = ws.read_with(cx, |ws, _| ws.current).expect("a note");
    assert_eq!(title_of(&ws, cx, id), "Back");
}

/// A picture or a recording makes the note: the title still has the keys.
#[gpui::test]
fn a_note_made_by_a_picture_keeps_the_keys_in_its_title(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-picture");
    let (ws, cx) = open(cx);
    keys(cx, "cmd-t");
    ws.update(cx, |ws, cx| ws.note_for_new_tab(cx));
    cx.run_until_parked();
    let id = ws.read_with(cx, |ws, _| ws.current).expect("a note");
    typed(cx, "Named");
    assert_eq!(title_of(&ws, cx, id), "Named");
}

/// A name from a sync round or the AI while the title is typed: the next
/// key goes on from that one.
#[gpui::test]
fn a_title_from_elsewhere_isnt_typed_over(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-elsewhere");
    let (ws, cx) = open(cx);
    keys(cx, "cmd-t");
    typed(cx, "Rust");
    let id = ws.read_with(cx, |ws, _| ws.current).unwrap();
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, cx| {
            sh.library.set_title(id, "Go".to_string());
            cx.notify();
        });
        ws.editor.update(cx, |ed, _| ed.core.rename("Go"));
    });
    cx.run_until_parked();
    typed(cx, "!");
    assert_eq!(title_of(&ws, cx, id), "Go!");
    keys(cx, "escape");
    assert_eq!(title_of(&ws, cx, id), "Go!", "Escape keeps a first title");
}

/// The page's tab, split off to the right.
#[gpui::test]
fn the_page_moves_to_another_group(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-move");
    let (ws, cx) = open(cx);
    let [first, ..] = notes(&ws, cx);
    let n = count(&ws, cx);
    keys(cx, "cmd-t");
    ws.update_in(cx, |ws, window, cx| {
        ws.move_tab(crate::app::TabDrag { pane: 0, index: 1, id: NEW_TAB }, 0, None, Some(crate::app::panes::Side::Right), window, cx)
    });
    cx.run_until_parked();
    ws.read_with(cx, |ws, _| {
        assert_eq!(ws.panes.count(), 2);
        assert!(ws.on_new_tab());
        assert_eq!(ws.panes.parked[&0].current, Some(first));
        assert_eq!(ws.panes.parked[&0].tabs.len(), 1);
    });
    assert!(listed(cx) && in_title(&ws, cx));
    typed(cx, "Moved");
    assert_eq!(count(&ws, cx), n + 1);
}

/// A name being typed in the sidebar, then a click beside the list: kept.
#[gpui::test]
fn a_click_on_the_page_keeps_a_name_typed_in_the_sidebar(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-child");
    let (ws, cx) = open(cx);
    let [first, ..] = notes(&ws, cx);
    keys(cx, "cmd-t");
    ws.update_in(cx, |ws, window, cx| ws.start_rename(first, Some(crate::sidebar::Slot::Tree), window, cx));
    cx.run_until_parked();
    keys(cx, "cmd-a");
    typed(cx, "Homework");
    let pane = cx.debug_bounds("pane-0").unwrap();
    cx.simulate_click(point(pane.center().x, pane.bottom() - px(10.)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(title_of(&ws, cx, first), "Homework");
    assert!(ws.read_with(cx, |ws, _| ws.on_new_tab()) && in_text(&ws, cx));
}

#[gpui::test]
fn a_sidebar_row_drags_while_the_title_waits(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-drag");
    let (ws, cx) = open(cx);
    let [_, a, _] = notes(&ws, cx);
    keys(cx, "cmd-t");
    ws.update(cx, |ws, cx| ws.arm_row_drag(a, crate::sidebar::Slot::Tree, point(px(10.), px(10.)), 0, cx));
    assert!(ws.read_with(cx, |ws, _| ws.row_drag.is_some()));
}

/// Two groups on the page: a picture dropped on the one without the keys
/// makes its note, and the other's title goes on.
#[gpui::test]
fn a_note_made_in_the_other_group_leaves_this_title(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-two-titles");
    let (ws, cx) = open(cx);
    let [_, a, _] = notes(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.open_to_the_right(a, window, cx));
    keys(cx, "cmd-t");
    ws.update_in(cx, |ws, window, cx| ws.open_new_tab(0, window, cx));
    cx.run_until_parked();
    ws.update(cx, |ws, cx| {
        let other = ws.panes.parked[&1].editor.entity_id();
        ws.in_pane_of(other, cx, |ws, cx| ws.note_for_new_tab(cx));
    });
    cx.run_until_parked();
    let other = ws.read_with(cx, |ws, _| ws.panes.parked[&1].current).expect("its note");
    typed(cx, "Mine");
    let mine = ws.read_with(cx, |ws, _| ws.current).expect("a note");
    assert_ne!(mine, other);
    assert_eq!((title_of(&ws, cx, mine), title_of(&ws, cx, other)), ("Mine".into(), String::new()));
}

/// The window closed with an emptied note in the group without the keys.
#[gpui::test]
fn closing_the_window_leaves_no_emptied_note(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-quit");
    let (ws, cx) = open(cx);
    let [_, a, _] = notes(&ws, cx);
    let n = count(&ws, cx);
    keys(cx, "cmd-t");
    typed(cx, "a");
    keys(cx, "backspace");
    ws.update_in(cx, |ws, window, cx| ws.open_to_the_right(a, window, cx));
    cx.run_until_parked();
    assert_eq!(count(&ws, cx), n + 1);
    ws.update(cx, |ws, cx| ws.leave_for_good(cx));
    assert_eq!(count(&ws, cx), n);
    assert_eq!(persistence::load().unwrap().len(), n, "nor on disk");
}

/// An emptied note that got a note under it meanwhile is a note: neither
/// goes, when its tab is left, closed, or the window is.
#[gpui::test]
fn an_emptied_note_with_a_note_under_it_stays(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-keeps-child");
    let (ws, cx) = open(cx);
    let [_, a, _] = notes(&ws, cx);
    let n = count(&ws, cx);
    let emptied = |cx: &mut VisualTestContext| {
        keys(cx, "cmd-t");
        typed(cx, "a");
        let id = ws.read_with(cx, |ws, _| ws.current).expect("its note");
        let under = ws.update(cx, |ws, cx| {
            ws.shared.update(cx, |sh, cx| {
                let under = sh.library.create_note("Under it", Some(id)).unwrap();
                persistence::save_changes(&mut sh.library);
                cx.notify();
                under
            })
        });
        keys(cx, "backspace");
        assert_eq!(title_of(&ws, cx, id), "");
        (id, under)
    };
    let there = |cx: &mut VisualTestContext, (id, under): (DocId, DocId), how: &str| {
        ws.read_with(cx, |ws, cx| {
            let lib = ws.lib(cx);
            assert!(lib.get(id).is_some() && lib.children(id).contains(&under), "{how}");
        });
        let saved = persistence::load().unwrap();
        assert!(saved.get(id).is_some() && saved.children(id).contains(&under), "{how}, on disk");
    };
    let one = emptied(cx);
    ws.update_in(cx, |ws, window, cx| ws.switch_tab(0, window, cx));
    cx.run_until_parked();
    there(cx, one, "another tab picked");
    let two = emptied(cx);
    cx.dispatch_action(CloseTab);
    cx.run_until_parked();
    there(cx, two, "its tab closed");
    let three = emptied(cx);
    ws.update_in(cx, |ws, window, cx| ws.open_to_the_right(a, window, cx));
    cx.run_until_parked();
    ws.update(cx, |ws, cx| ws.leave_for_good(cx));
    for id in [one, two, three] {
        there(cx, id, "the window closed");
    }
    assert_eq!(count(&ws, cx), n + 6);
}

/// A real start again: the tabs, without the empty one.
#[gpui::test]
fn a_new_start_shows_the_tab_beside_it(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-start");
    init(cx);
    crate::app::app_windows::reset_for_test();
    let mut second = cx.clone();
    let (ws, cx) = launch(cx);
    let [first, a, _] = notes(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.open_in_new_tab(a, false, window, cx));
    keys(cx, "cmd-t");
    let me = ws.entity_id();
    ws.update(cx, |ws, cx| crate::app::app_windows::quitting(me, ws, cx));
    crate::app::app_windows::reset_for_test();
    let (again, cx) = launch(&mut second);
    assert_eq!(ids(&again, cx), [first, a]);
    assert_eq!(again.read_with(cx, |ws, _| ws.current), Some(a));
}

/// The AI's `run_command`, as a call from it comes in.
fn ai(cx: &mut VisualTestContext, id: &str, args: serde_json::Value) {
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let (reply, answer) = std::sync::mpsc::channel();
    let args = serde_json::json!({ "id": id, "args": args });
    TestAppContext::update(cx, |cx| crate::mcp_bridge::route_call(crate::mcp_bridge::Call::new("run_command".to_string(), args, reply), cx));
    cx.run_until_parked();
    answer.try_recv().expect("an answer").expect("done");
    cx.run_until_parked();
}

/// The AI opens a note while the page's title has the keys: what's typed
/// next is in that note, not lost.
#[gpui::test]
fn typing_goes_on_after_the_ai_opens_a_note(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("new-tab-ai-note");
    let (ws, cx) = open(cx);
    let [_, b, _] = notes(&ws, cx);
    keys(cx, "cmd-t");
    assert!(in_title(&ws, cx));
    let before = count(&ws, cx);
    ai(cx, "note.open", serde_json::json!({ "note": b.0.to_string() }));
    assert_eq!(ws.read_with(cx, |ws, _| (ws.current, ws.renaming)), (Some(b), None));
    assert!(in_text(&ws, cx), "the keys are in the note");
    typed(cx, "zebra");
    let text = ws.read_with(cx, |ws, cx| format!("{:?}", ws.editor.read(cx).core.doc.blocks));
    assert!(text.contains("zebra"), "{text}");
    assert_eq!(count(&ws, cx), before);
}

/// The AI opens the page while he types in a note: the keys are in its
/// title. While they're in the AI's field, they stay there, and no title
/// waits for them.
#[gpui::test]
fn the_ai_opens_the_page(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("new-tab-ai-page");
    let (ws, cx) = open(cx);
    let first = notes(&ws, cx)[0];
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
    ai(cx, "tab.new", serde_json::json!({}));
    assert!(ws.read_with(cx, |ws, _| ws.on_new_tab()) && in_title(&ws, cx));
    typed(cx, "Zebra");
    let made = ws.read_with(cx, |ws, _| ws.current).expect("a note");
    assert_eq!(title_of(&ws, cx, made), "Zebra");

    ws.update_in(cx, |ws, window, cx| ws.open(first, window, cx));
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| {
        ws.agent_open = true;
        let field = ws.agent_field.focus_handle(cx);
        window.focus(&field, cx);
    });
    cx.run_until_parked();
    ai(cx, "tab.new", serde_json::json!({}));
    ws.update_in(cx, |ws, window, cx| {
        assert!(ws.on_new_tab() && ws.renaming.is_none());
        assert!(ws.agent_field.focus_handle(cx).is_focused(window), "still in the AI's field");
    });
}

/// A new note's title is being typed when the AI opens another note, or
/// makes one: the note stays, with what was typed as its title, and
/// typing goes on where the keys are drawn.
#[gpui::test]
fn a_title_being_typed_is_kept_when_the_ai_leaves_its_note(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("new-tab-ai-title");
    let (ws, cx) = open(cx);
    let [_, b, _] = notes(&ws, cx);
    for (command, args) in [("note.open", serde_json::json!({ "note": b.0.to_string() })), ("note.new", serde_json::json!({}))] {
        keys(cx, "cmd-n");
        assert!(in_title(&ws, cx), "{command}");
        typed(cx, "Groceries");
        let mine = ws.read_with(cx, |ws, _| ws.current).expect("the new note");
        ai(cx, command, args);
        assert_ne!(ws.read_with(cx, |ws, _| ws.current), Some(mine), "{command}");
        assert!(ws.read_with(cx, |ws, cx| ws.lib(cx).contains(mine)), "{command}: the note is still there");
        assert_eq!(title_of(&ws, cx, mine), "Groceries", "{command}");
        assert!(in_text(&ws, cx), "{command}: the keys are in the note that shows");
        typed(cx, "zebra");
        let text = ws.read_with(cx, |ws, cx| format!("{:?}", ws.editor.read(cx).core.doc.blocks));
        assert!(text.contains("zebra"), "{command}: {text}");
    }
}

/// The AI closes the last tab of the split he types in: the keys are in
/// the note that's left.
#[gpui::test]
fn typing_goes_on_after_the_ai_closes_a_split(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("new-tab-ai-split");
    let (ws, cx) = open(cx);
    let [a, b, _] = notes(&ws, cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.split_with(b, crate::app::panes::Side::Right, window, cx);
        ws.refocus_editor(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| (ws.current, ws.panes.count())), (Some(b), 2));
    assert!(in_text(&ws, cx));
    ai(cx, "tab.close", serde_json::json!({}));
    assert_eq!(ws.read_with(cx, |ws, _| (ws.current, ws.panes.count())), (Some(a), 1));
    assert!(in_text(&ws, cx), "the keys are in the note that's left");
    typed(cx, "zebra");
    let text = ws.read_with(cx, |ws, cx| format!("{:?}", ws.editor.read(cx).core.doc.blocks));
    assert!(text.contains("zebra"), "{text}");
}

/// Two windows with the emptied note of a new tab in the left group, and
/// another note in the right one. The first window closes with the note
/// parked in it (`beside`), or open: the note stays, and the first letters
/// typed in the other window are in it, and saved.
fn an_emptied_note_another_window_shows_stays(cx: &mut TestAppContext, name: &str, beside: bool) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new(name);
    let mut second = cx.clone();
    let (ws, cx) = open(cx);
    let [_, a, _] = notes(&ws, cx);
    keys(cx, "cmd-t");
    typed(cx, "a");
    keys(cx, "backspace");
    let blank = ws.read_with(cx, |ws, _| ws.current).unwrap();
    if beside {
        ws.update_in(cx, |ws, window, cx| ws.open_to_the_right(a, window, cx));
        cx.run_until_parked();
    }
    let (b, bcx) = second.add_window_view(|window, cx| Workspace::new_window_in(Some(blank), window, cx));
    bcx.run_until_parked();
    let left = b.read_with(bcx, |ws, _| ws.panes.focused);
    b.update_in(bcx, |ws, window, cx| ws.open_to_the_right(a, window, cx));
    bcx.run_until_parked();
    assert!(b.read_with(bcx, |ws, _| ws.parked_show(blank)));

    ws.update(cx, |ws, cx| ws.leave_for_good(cx));
    cx.run_until_parked();
    bcx.update(|window, _| window.activate_window());
    b.update_in(bcx, |ws, window, cx| {
        ws.focus_pane(left, window, cx);
        ws.refocus_editor(window, cx);
    });
    bcx.run_until_parked();
    typed(bcx, "kept");
    let saved = persistence::load().expect("the temporary library");
    let text = saved.get(blank).map(|d| d.blocks.iter().map(|b| b.text.text.clone()).collect::<String>());
    assert_eq!(text.as_deref(), Some("kept"));
    assert_eq!(b.read_with(bcx, |ws, _| ws.current), Some(blank));
}

#[gpui::test]
fn an_emptied_note_beside_stays_for_another_window(cx: &mut TestAppContext) {
    an_emptied_note_another_window_shows_stays(cx, "new-tab-window", true);
}

#[gpui::test]
fn an_emptied_open_note_stays_for_another_window(cx: &mut TestAppContext) {
    an_emptied_note_another_window_shows_stays(cx, "new-tab-window-open", false);
}

/// A link made to the note while its first title is being typed takes that
/// title, and it's saved at once: by Return, or by opening another note.
fn a_first_titles_links_are_saved(cx: &mut TestAppContext, name: &str, leave: bool) {
    use learning_skills_core::{Block, BlockId, BlockKind, Marks, RichText};
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new(name);
    let (ws, cx) = open(cx);
    let [first, a, _] = notes(&ws, cx);
    keys(cx, "cmd-t");
    typed(cx, "Z");
    let id = ws.read_with(cx, |ws, _| ws.current).unwrap();
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let url = learning_skills_core::links::NoteLink::note(sh.library.slug(id).unwrap()).url();
            let mut link = Block::new(BlockId(learning_skills_core::block::random_block_id()), BlockKind::Text);
            link.text = RichText::default();
            link.text.push(&learning_skills_core::links::shown_title(""), Marks { link: Some(url.into()), ..Marks::default() });
            sh.library.get_mut(a).unwrap().blocks = vec![link];
            persistence::save_changes(&mut sh.library);
        });
    });
    typed(cx, "ebra");
    if leave {
        ws.update_in(cx, |ws, window, cx| ws.open(first, window, cx));
        cx.run_until_parked();
    } else {
        keys(cx, "enter");
    }
    let saved = persistence::load().expect("the temporary library");
    assert_eq!(saved.get(a).unwrap().blocks[0].text.text, "Zebra");
}

#[gpui::test]
fn a_first_titles_links_are_saved_by_return(cx: &mut TestAppContext) {
    a_first_titles_links_are_saved(cx, "new-tab-links", false);
}

#[gpui::test]
fn a_first_titles_links_are_saved_by_opening_another(cx: &mut TestAppContext) {
    a_first_titles_links_are_saved(cx, "new-tab-links-open", true);
}

/// Two windows show the emptied note, one of them in a group without the
/// keys: it goes once both have left, by closing one after the other or by
/// quitting, whichever is first.
fn an_emptied_note_goes_with_the_last_window(cx: &mut TestAppContext, name: &str, second_first: bool) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new(name);
    let mut second = cx.clone();
    let (ws, cx) = open(cx);
    let [_, a, _] = notes(&ws, cx);
    keys(cx, "cmd-t");
    typed(cx, "a");
    keys(cx, "backspace");
    let blank = ws.read_with(cx, |ws, _| ws.current).unwrap();
    let (b, bcx) = second.add_window_view(|window, cx| Workspace::new_window_in(Some(blank), window, cx));
    bcx.run_until_parked();
    b.update_in(bcx, |ws, window, cx| ws.open_to_the_right(a, window, cx));
    bcx.run_until_parked();
    assert!(persistence::load().unwrap().contains(blank));
    if second_first {
        b.update(bcx, |ws, cx| ws.leave_for_good(cx));
        assert!(persistence::load().unwrap().contains(blank), "the first window shows it");
        ws.update(cx, |ws, cx| ws.leave_for_good(cx));
    } else {
        ws.update(cx, |ws, cx| ws.leave_for_good(cx));
        assert!(persistence::load().unwrap().contains(blank), "the second window shows it");
        b.update(bcx, |ws, cx| ws.leave_for_good(cx));
    }
    let lib = persistence::load().unwrap();
    assert!(!lib.contains(blank) && lib.contains(a));
}

#[gpui::test]
fn an_emptied_note_goes_when_the_second_window_leaves_last(cx: &mut TestAppContext) {
    an_emptied_note_goes_with_the_last_window(cx, "new-tab-last-second", false);
}

#[gpui::test]
fn an_emptied_note_goes_when_the_first_window_leaves_last(cx: &mut TestAppContext) {
    an_emptied_note_goes_with_the_last_window(cx, "new-tab-last-first", true);
}

/// Search and the list lie on a card: its rows 8 inside, a line between
/// the search and the notes, and a press beside the rows does nothing.
#[gpui::test]
fn the_list_is_on_a_card(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-card");
    let (ws, cx) = open(cx);
    let [_, a, b] = notes(&ws, cx);
    ws.update(cx, |ws, _| ws.search.recent = Default::default());
    keys(cx, "cmd-t");
    let (card, search) = (cx.debug_bounds("new-tab-list").unwrap(), cx.debug_bounds("new-tab-row-0").unwrap());
    assert_eq!((search.left() - card.left(), search.top() - card.top(), card.right() - search.right(), card.bottom() - search.bottom()), (px(8.), px(8.), px(8.), px(8.)), "only the search");
    assert!(cx.debug_bounds("new-tab-line").is_none() && cx.debug_bounds("new-tab-recent").is_none());

    recent(&ws, cx, &[a, b]);
    ws.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let (card, search) = (cx.debug_bounds("new-tab-list").unwrap(), cx.debug_bounds("new-tab-row-0").unwrap());
    let line = cx.debug_bounds("new-tab-line").expect("a line under the search");
    assert_eq!((line.top() - search.bottom(), line.size.height), (px(6.), px(1.)));
    assert!(cx.debug_bounds("new-tab-recent").unwrap().top() >= line.bottom());
    let last = cx.debug_bounds("new-tab-row-2").unwrap();
    assert_eq!(card.bottom() - last.bottom(), px(8.));
    // On the card's edge, beside a row, and on the heading.
    for at in [point(card.left() + px(3.), last.center().y), cx.debug_bounds("new-tab-recent").unwrap().center()] {
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
        assert!(listed(cx) && in_title(&ws, cx), "nothing happens");
    }
}

/// In a narrow window the card keeps 16 at each side; in a low one it
/// stays under the title and in the page.
#[gpui::test]
fn the_card_in_a_small_window(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-card-small");
    let (ws, cx) = open(cx);
    let [_, a, b] = notes(&ws, cx);
    recent(&ws, cx, &[a, b]);
    ws.update(cx, |ws, _| ws.sidebar_open = false);
    keys(cx, "cmd-t");
    for (w, h) in [(420., 700.), (900., 300.), (420., 260.)] {
        cx.simulate_resize(gpui::size(px(w), px(h)));
        cx.run_until_parked();
        let (pane, page, card) = (cx.debug_bounds("pane-0").unwrap(), cx.debug_bounds("new-tab-page").unwrap(), cx.debug_bounds("new-tab-list").unwrap());
        assert!(card.left() - pane.left() >= px(16.) && pane.right() - card.right() >= px(16.), "{w}x{h}: {card:?} in {pane:?}");
        assert!(card.top() >= page.top() && page.bottom() <= pane.bottom(), "{w}x{h}: {card:?} under the title, in {page:?}");
    }
}

/// Everything deleted again: a new tab once more, by its tab, the window's
/// name, and a header with no name and no buttons.
#[gpui::test]
fn an_emptied_note_is_a_new_tab_again(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = persistence::TestDir::new("new-tab-emptied-name");
    let (ws, cx) = open(cx);
    keys(cx, "cmd-t");
    let shown = |cx: &mut VisualTestContext| {
        let (id, window) = ws.read_with(cx, |ws, _| (ws.current, ws.window_title.clone()));
        // As the tab row draws it (the second tab).
        let title = ["New tab", "Untitled", "Z", "w"].into_iter().find(|t| cx.debug_bounds(Box::leak(format!("tab-title-1-{t}").into_boxed_str())).is_some());
        let crumb = id.is_some_and(|id| cx.debug_bounds(Box::leak(format!("crumb-{}", id.0).into_boxed_str())).is_some());
        (title.unwrap_or("another"), window.contains("New tab"), crumb, cx.debug_bounds("ed-opts").is_some())
    };
    assert_eq!(shown(cx), ("New tab", true, false, false));
    typed(cx, "Z");
    assert_eq!(shown(cx), ("Z", false, true, true));
    keys(cx, "backspace");
    assert!(listed(cx));
    assert_eq!(shown(cx), ("New tab", true, false, false), "emptied");
    // By way of the text too, with the caret in it.
    keys(cx, "enter");
    typed(cx, "w");
    assert_eq!(shown(cx), ("w", false, true, true));
    keys(cx, "backspace");
    assert_eq!(shown(cx), ("New tab", true, false, false), "its text emptied");
    // In the list of tabs too; and with a note under it, it's a note.
    cx.dispatch_action(crate::app::SwitchTabPicker);
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, cx| crate::tab_picker::titles(ws, cx)).contains(&"New tab".to_string()));
    keys(cx, "escape");
    ws.update(cx, |ws, cx| {
        let id = ws.current;
        ws.shared.update(cx, |sh, cx| {
            sh.library.create_note("Under it", id).unwrap();
            cx.notify();
        });
    });
    cx.run_until_parked();
    assert_eq!(shown(cx), ("Untitled", false, true, true), "with a note under it");
}

/// An empty note only kept for a picture on its way goes when the window
/// does before the picture is there.
#[gpui::test]
fn an_empty_note_waiting_for_a_picture_goes_with_the_window(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = persistence::TestDir::new("new-tab-picture-quit");
    let (ws, cx) = open(cx);
    let [_, a, _] = notes(&ws, cx);
    keys(cx, "cmd-n");
    let new = ws.read_with(cx, |ws, _| ws.current).unwrap();
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            let (place, rev) = (ed.core.place_for(None), ed.core.revision());
            cx.emit(crate::editor::EditorEvent::StorePictures { paths: vec![dir.0.join("big.png")], place, rev });
        })
    });
    ws.update_in(cx, |ws, window, cx| ws.open(a, window, cx));
    assert!(ws.read_with(cx, |ws, cx| ws.lib(cx).contains(new)), "it waits for its picture");
    ws.update(cx, |ws, cx| ws.leave_for_good(cx));
    assert!(!ws.read_with(cx, |ws, cx| ws.lib(cx).contains(new)));
    assert!(!persistence::load().unwrap().contains(new), "nor on disk");
}

/// …but not while another window is naming it.
#[gpui::test]
fn an_empty_note_named_in_another_window_stays(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let dir = persistence::TestDir::new("new-tab-picture-named");
    let mut second = cx.clone();
    let (ws, cx) = open(cx);
    let [_, a, _] = notes(&ws, cx);
    let (b, bcx) = second.add_window_view(|window, cx| Workspace::new_window_in(Some(a), window, cx));
    bcx.run_until_parked();
    cx.update(|window, _| window.activate_window());
    keys(cx, "cmd-n");
    let new = ws.read_with(cx, |ws, _| ws.current).unwrap();
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            let (place, rev) = (ed.core.place_for(None), ed.core.revision());
            cx.emit(crate::editor::EditorEvent::StorePictures { paths: vec![dir.0.join("big.png")], place, rev });
        })
    });
    ws.update_in(cx, |ws, window, cx| ws.open(a, window, cx));
    b.update_in(bcx, |ws, window, cx| {
        ws.start_rename(new, Some(crate::sidebar::Slot::Tree), window, cx);
        ws.rename_field.update(cx, |f, cx| f.set_text("Named", cx));
    });
    ws.update(cx, |ws, cx| ws.leave_for_good(cx));
    b.update_in(bcx, |ws, window, cx| ws.commit_rename(window, cx));
    assert_eq!(persistence::load().unwrap().get(new).map(|d| d.title.text.clone()).as_deref(), Some("Named"));
}
