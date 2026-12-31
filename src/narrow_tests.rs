//! Small windows: nothing squeezed or cut off, and what the person chose
//! to have open kept.

use super::*;
use gpui::{Entity, TestAppContext, VisualTestContext};
// `gpui::*` has a `test` of its own.
use std::prelude::v1::test;

const WIDTHS: [f32; 7] = [480., 607., 608., 783., 784., 1015., 1016.];

fn shows(w: f32, side: bool, ai: bool, list: bool, front: Front) -> (bool, bool, bool, Option<Front>) {
    let f = fit(w, side.then_some(240.), list.then_some(240.), ai, 1, front);
    (f.sidebar, f.ai, f.list, f.alone)
}

/// The rule as numbers: whatever is open, what's shown fits.
#[test]
fn what_is_shown_fits_at_every_width() {
    for w in 480..1400 {
        let w = w as f32;
        for (side, ai, list) in (0..8).map(|n| (n & 1 != 0, n & 2 != 0, n & 4 != 0)) {
            for front in [Front::Note, Front::Ai, Front::List] {
                let (s, a, l, alone) = shows(w, side, ai, list, front);
                let what = format!("{w} {side} {ai} {list} {front:?}");
                assert!((!s || side) && (!a || ai) && (!l || list), "{what}: nothing that's closed");
                if alone.is_some() {
                    assert!(!s && (a ^ l) && front != Front::Note, "{what}: one panel, nothing else");
                    continue;
                }
                let sides = if s { 240. } else { 0. } + if l { 240. } else { 0. } + if a { AGENT_MIN_W + 8. } else { 0. };
                assert!(w - sides - gaps(s) >= EDITOR_MIN_W, "{what}: the note has its room");
            }
        }
    }
}

/// Notes side by side: they have 300 each while the sidebar or a second
/// panel stays, and a wider window never shows less.
#[test]
fn several_notes_keep_their_room() {
    assert_eq!([1, 2, 3].map(notes_least), [360., 607., 914.]);
    for columns in 1..=4 {
        for (side, ai, list) in (0..8).map(|n| (n & 1 != 0, n & 2 != 0, n & 4 != 0)) {
            for front in [Front::Note, Front::Ai, Front::List] {
                let mut before = (false, false);
                for w in 480..2600 {
                    let w = w as f32;
                    let f = fit(w, side.then_some(240.), list.then_some(240.), ai, columns, front);
                    let one = fit(w, side.then_some(240.), list.then_some(240.), ai, 1, front);
                    let what = format!("{w} {side} {ai} {list} {front:?}, {columns} notes: {f:?}");
                    assert_eq!(f.alone, one.alone, "{what}: covered no sooner than one note");
                    assert_eq!(f.all, f.alone.is_none() && (f.sidebar, f.ai, f.list) == (side, ai, list), "{what}");
                    let sides = if f.sidebar { 240. } else { 0. } + if f.list { 240. } else { 0. } + if f.ai { AGENT_MIN_W + 8. } else { 0. };
                    let least = if f.sidebar || f.ai && f.list { notes_least(columns) } else { EDITOR_MIN_W };
                    assert!(f.alone.is_some() || w - sides - gaps(f.sidebar) >= least, "{what}");
                    let now = (f.sidebar, f.ai && f.list);
                    assert!(now >= before && (now.1 || !before.1), "{what}: gone again");
                    before = now;
                }
            }
        }
    }
}

#[test]
fn each_step_starts_at_its_width() {
    let at = |w, side, ai, list| shows(w, side, ai, list, Front::Ai);
    // The sidebar alone, then with the AI panel.
    assert_eq!(at(607., true, false, false), (false, false, false, None));
    assert_eq!(at(608., true, false, false), (true, false, false, None));
    assert_eq!(at(1015., true, true, false), (false, true, false, None));
    assert_eq!(at(1016., true, true, false), (true, true, false, None));
    assert_eq!(at(783., true, true, false), (false, true, false, Some(Front::Ai)));
    assert_eq!(at(784., true, true, false), (false, true, false, None));
    // The list, 240 wide: beside the note from 616.
    assert_eq!(at(615., false, false, true), (false, false, true, Some(Front::List)));
    assert_eq!(at(616., false, false, true), (false, false, true, None));
    // Both: one of them, the one in front.
    assert_eq!(at(800., false, true, true), (false, true, false, None));
    assert_eq!(shows(800., false, true, true, Front::List), (false, false, true, None));
    assert_eq!(shows(480., true, true, true, Front::Note), (false, false, false, None));
}

fn open<'a>(cx: &'a mut TestAppContext, name: &str) -> (persistence::TestDir, Entity<Workspace>, &'a mut VisualTestContext) {
    let dir = persistence::TestDir::new(name);
    persistence::write_meta(crate::update_check::CHECKED_KEY, &persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.update(|window, _| window.activate_window());
    ws.update_in(cx, |ws, window, cx| {
        let a = ws.shared.update(cx, |sh, _| {
            let a = sh.library.create_note("SYNC TEST A", None).unwrap();
            sh.library.create_note("SYNC TEST B", Some(a)).unwrap();
            persistence::save_changes(&mut sh.library);
            a
        });
        ws.open(a, window, cx);
        ws.sidebar_width = 240.;
        ws.right_width = 240.;
    });
    set(&ws, 1400., true, false, false, cx);
    (dir, ws, cx)
}

fn next(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
}

/// The window wide, these open, then `w` wide.
fn set(ws: &Entity<Workspace>, w: f32, side: bool, ai: bool, list: bool, cx: &mut VisualTestContext) {
    cx.simulate_resize(size(px(1400.), px(700.)));
    ws.update(cx, |ws, cx| {
        (ws.sidebar_open, ws.agent_open, ws.subtree_open) = (side, ai, list);
        cx.notify();
    });
    next(cx);
    cx.simulate_resize(size(px(w), px(700.)));
    next(cx);
}

fn w(at: &'static str, cx: &mut VisualTestContext) -> Option<f32> {
    cx.debug_bounds(at).map(|b| f32::from(b.size.width))
}

fn click(at: &'static str, cx: &mut VisualTestContext) {
    let b = cx.debug_bounds(at).unwrap_or_else(|| panic!("{at} is drawn"));
    cx.simulate_click(b.center(), Modifiers::none());
    next(cx);
}

fn prefs(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (bool, bool, bool) {
    ws.read_with(cx, |ws, _| (ws.sidebar_open, ws.agent_open, ws.subtree_open))
}

fn note_has_keys(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| ws.read(cx).editor.read(cx).focus.is_focused(window))
}

/// As drawn, at the seven widths with each open and closed: the note and
/// the panels have their room, nothing is past the window's edge, and
/// what's open is still what the person chose.
#[gpui::test]
fn nothing_is_squeezed_or_cut_off(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = open(cx, "narrow-all");
    for total in WIDTHS {
        for (side, ai, list) in (0..8).map(|n| (n & 1 != 0, n & 2 != 0, n & 4 != 0)) {
            let what = format!("{total} sidebar {side} ai {ai} list {list}");
            set(&ws, total, side, ai, list, cx);
            let note = w("note-sheet", cx);
            assert!(note.is_none_or(|n| n >= EDITOR_MIN_W), "{what}: the note is {note:?}");
            let panel = w("agent-panel", cx);
            assert!(panel.is_none_or(|n| n >= AGENT_MIN_W), "{what}: the AI panel is {panel:?}");
            for at in ["note-sheet", "agent-panel", "right-column", "sidebar", "title-panels", "toggle-subtree", "toggle-agent", "toggle-sidebar"] {
                if let Some(b) = cx.debug_bounds(at) {
                    assert!(b.left() >= px(0.) && b.right() <= px(total + 0.01), "{what}: {at} is cut off: {b:?}");
                }
            }
            if ai && total < 784. {
                assert_eq!((panel, note), (Some(total - 16.), None), "{what}: the AI panel has the window");
                assert!(cx.debug_bounds("agent-panel").unwrap().top() >= px(HEADER_H), "{what}: under the title row");
            }
            assert_eq!(prefs(&ws, cx), (side, ai, list), "{what}: as chosen");
            assert_ne!(persistence::read_meta("sidebar.open").as_deref(), Some("0"), "{what}");
            cx.simulate_resize(size(px(1400.), px(700.)));
            next(cx);
            assert_eq!((w("sidebar", cx).is_some(), w("agent-panel", cx).is_some(), w("right-column", cx).is_some()), (side, ai, list), "{what}: all back when it's wide");
        }
    }
}

/// The panel with the window to itself: its button closes it, and the
/// note is back with the keys.
#[gpui::test]
fn a_panel_alone_closes_and_the_note_is_back(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = open(cx, "narrow-alone");
    set(&ws, 480., true, false, false, cx);
    for (button, panel) in [("toggle-agent", "agent-panel"), ("toggle-subtree", "right-column")] {
        click(button, cx);
        assert_eq!(w(panel, cx), Some(if panel == "agent-panel" { 464. } else { 480. }), "{panel}");
        assert!(w("note-sheet", cx).is_none(), "{panel}: alone");
        assert!(!note_has_keys(&ws, cx), "{panel}: no typing into a note that isn't there");
        click(button, cx);
        assert!(w(panel, cx).is_none(), "{panel}: closed");
        assert!(w("note-sheet", cx).is_some_and(|n| n >= EDITOR_MIN_W));
        assert!(note_has_keys(&ws, cx), "{panel}: the note has the keys");
    }
    // Both open: the button of the one behind brings it, and closing it
    // brings the note, not the other.
    click("toggle-agent", cx);
    click("toggle-subtree", cx);
    assert!(w("agent-panel", cx).is_none() && w("right-column", cx).is_some());
    click("toggle-subtree", cx);
    assert!(w("note-sheet", cx).is_some(), "the note");
    click("toggle-agent", cx);
    assert!(w("agent-panel", cx).is_some(), "still open: its button brings it");
    // ⌘0: the note, the panel still open for a wider window.
    ws.update_in(cx, |ws, window, cx| ws.keys_to_note(window, cx));
    next(cx);
    assert!(w("note-sheet", cx).is_some() && ws.read_with(cx, |ws, _| ws.agent_open));
    cx.simulate_keystrokes("cmd-j");
    next(cx);
    assert!(w("agent-panel", cx).is_some(), "\u{2318}J brings it back");
}

/// The sidebar's button in a narrow window: over the note, which keeps its
/// width; a press beside it, Escape, the button and a note picked close it.
/// `sidebar.open` isn't written.
#[gpui::test]
fn the_sidebar_opens_over_the_note(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = open(cx, "narrow-over");
    persistence::write_meta("sidebar.open", "1");
    for side in [true, false] {
        set(&ws, 480., side, false, false, cx);
        let note = w("note-sheet", cx);
        assert!(w("sidebar", cx).is_none());
        for close in ["beside", "escape", "button", "note"] {
            click("toggle-sidebar", cx);
            assert!(cx.debug_bounds("sidebar-over").is_some(), "{close}: open");
            assert_eq!(w("note-sheet", cx), note, "{close}: the note stays as it is");
            match close {
                "beside" => {
                    cx.simulate_click(point(px(460.), px(400.)), Modifiers::none());
                    next(cx);
                }
                "escape" => {
                    cx.simulate_keystrokes("escape");
                    next(cx);
                }
                "button" => click("toggle-sidebar", cx),
                _ => {
                    let list = ws.read_with(cx, |ws, _| ws.drop_zones.notes.get()).expect("the list of notes");
                    cx.simulate_click(list.origin + point(px(60.), px(crate::sidebar::ROW_H / 2.)), Modifiers::none());
                    next(cx);
                }
            }
            assert!(cx.debug_bounds("sidebar-over").is_none(), "{close}: closed");
            assert!(note_has_keys(&ws, cx), "{close}: the note has the keys");
            assert_eq!(ws.read_with(cx, |ws, _| ws.sidebar_open), side, "{close}: the choice is kept");
        }
        assert_eq!(persistence::read_meta("sidebar.open").as_deref(), Some("1"), "not written");
    }
}

/// A side panel's edge dragged as far as it goes: the others stay.
#[gpui::test]
fn a_drag_never_pushes_a_panel_out(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = open(cx, "narrow-drag");
    set(&ws, 1100., true, true, false, cx);
    let at = cx.debug_bounds("sidebar-resize").unwrap().center();
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(px(700.), at.y), MouseButton::Left, Modifiers::none());
    next(cx);
    assert_eq!(w("sidebar", cx), Some(324.), "1100 - 8 - 360 - 408");
    assert!(w("agent-panel", cx).is_some());
    cx.simulate_mouse_up(point(px(700.), at.y), MouseButton::Left, Modifiers::none());
}

/// The lit line runs from the window's top edge to its bottom, for each
/// divider, and the AI's sheet ends 8pt before the list on a whole point,
/// at any width a drag leaves.
#[gpui::test]
fn the_lines_run_the_windows_height(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = open(cx, "narrow-lines");
    set(&ws, 1400., true, true, true, cx);
    for (id, lit) in [("sidebar-resize", "sidebar-resize-lit"), ("agent-resize", "agent-resize-lit"), ("right-resize", "right-resize-lit")] {
        ws.update(cx, |ws, cx| crate::divider::hover(ws, id, true, cx));
        next(cx);
        let b = cx.debug_bounds(lit).expect(id);
        assert_eq!((b.top(), b.bottom()), (px(0.), px(700.)), "{id}");
        ws.update(cx, |ws, cx| crate::divider::hover(ws, id, false, cx));
    }
    for (ai, list) in [(400., 240.), (433.4, 251.3), (410.5, 199.75), (511.9, 260.1)] {
        ws.update(cx, |ws, cx| {
            (ws.agent_width, ws.right_width) = (ai, list);
            cx.notify();
        });
        next(cx);
        let (panel, col) = (cx.debug_bounds("agent-panel").unwrap(), cx.debug_bounds("right-column").unwrap());
        assert_eq!(panel.right() + px(8.), col.left(), "{ai} {list}");
        assert_eq!(f32::from(panel.right()).fract(), 0., "{ai} {list}: on a whole point");
    }
}

/// Settings closed over the chat that has the window: the chat is still
/// there. The keys are never in a list that went, nor a name half typed.
#[gpui::test]
fn the_keys_go_to_whats_shown(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = open(cx, "narrow-keys");
    ws.update_in(cx, |ws, window, cx| {
        ws.agent_open = true;
        ws.agent_keys_to_field(window, cx);
    });
    cx.simulate_resize(size(px(600.), px(700.)));
    cx.run_until_parked();
    let alone = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, _| ws.fit().alone);
    let in_field = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.update_in(cx, |ws, window, cx| ws.agent_field.focus_handle(cx).is_focused(window));
    assert_eq!(alone(&ws, cx), Some(Front::Ai));
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
    assert_eq!(alone(&ws, cx), Some(Front::Ai), "the chat stays");
    assert!(in_field(&ws, cx));
    // The sidebar has the keys, then goes.
    cx.simulate_resize(size(px(1400.), px(700.)));
    ws.update_in(cx, |ws, window, cx| ws.clicked_in_panel(PanelKeys::Sidebar, window, cx));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.panel_keys), Some(PanelKeys::Sidebar));
    cx.simulate_resize(size(px(800.), px(700.)));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.panel_keys), None);
    // A name typed in its row is kept.
    cx.simulate_resize(size(px(1400.), px(700.)));
    let id = ws.read_with(cx, |ws, _| ws.current.unwrap());
    ws.update_in(cx, |ws, window, cx| {
        ws.start_rename(id, Some(crate::sidebar::Slot::Tree), window, cx);
        ws.rename_field.update(cx, |f, cx| f.set_text("SYNC TEST named", cx));
    });
    cx.run_until_parked();
    cx.simulate_resize(size(px(800.), px(700.)));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| (ws.renaming, ws.lib(cx).get(id).unwrap().title.text.clone())), (None, "SYNC TEST named".into()));
}

/// The AI's question never takes the place of a note being written in.
#[gpui::test]
fn a_question_doesnt_cover_the_note(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = open(cx, "narrow-question");
    ws.update(cx, |ws, cx| {
        ws.agent_open = false;
        cx.notify();
    });
    cx.simulate_resize(size(px(600.), px(700.)));
    cx.run_until_parked();
    ws.update(cx, |ws, cx| ws.question_came(cx));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.fit().alone), None);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.editor.read(cx).notice_text()).as_deref(), Some(crate::mcp_bridge::QUESTION));
    ws.update_in(cx, |ws, window, cx| ws.toggle_agent(window, cx));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.fit().alone), Some(Front::Ai), "its button shows it");
}

/// The list had the keys: what brings the AI panel in its place isn't
/// undone by them.
#[gpui::test]
fn the_list_makes_way_for_the_ai(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = open(cx, "narrow-list-keys");
    ws.update(cx, |ws, cx| {
        ws.agent_open = false;
        ws.subtree_open = true;
        cx.notify();
    });
    cx.simulate_resize(size(px(800.), px(700.)));
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| ws.give_panel_keys(PanelKeys::Subtree, window, cx));
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.fit().list));
    ws.update(cx, |ws, cx| ws.question_came(cx));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| (ws.fit().ai, ws.fit().list, ws.panel_keys)), (true, false, None));
}

/// A heading picked in a list that has the window: the note is there.
#[gpui::test]
fn a_heading_brings_the_note(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = open(cx, "narrow-heading");
    ws.update_in(cx, |ws, window, cx| {
        ws.agent_open = false;
        ws.subtree_open = false;
        ws.toggle_subtree(window, cx);
    });
    cx.simulate_resize(size(px(500.), px(700.)));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.fit().alone), Some(Front::List));
    let block = ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, _| {
        ed.core.doc.blocks = learning_skills_core::format::markdown::from_markdown("## SYNC TEST heading");
        ed.core.doc.blocks[0].id
    }));
    ws.update_in(cx, |ws, window, cx| ws.go_to_heading(block, window, cx));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.fit().alone), None);
}

/// The AI's sheet has the note's measures, 8pt of ground below it and at
/// its sides, with the list or without, and alone. It starts under the
/// title row; beside the list, 8pt from the window's top.
#[gpui::test]
fn the_ais_sheet_floats_as_the_notes(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = open(cx, "narrow-ai-sheet");
    for (total, list) in [(1400., true), (1400., false), (500., false)] {
        set(&ws, total, false, true, list, cx);
        let ai = cx.debug_bounds("agent-panel").unwrap();
        assert_eq!((ai.top(), ai.bottom()), (px(if list { 8. } else { HEADER_H }), px(692.)), "{total}");
        let end = cx.debug_bounds("right-column").map_or(px(total), |c| c.left());
        assert_eq!(ai.right(), end - px(8.), "{total} {list}");
        match cx.debug_bounds("note-sheet") {
            Some(note) => assert_eq!((note.right(), note.top(), note.bottom()), (ai.left() - px(8.), px(HEADER_H), ai.bottom()), "{total} {list}"),
            None => assert_eq!(ai.left(), px(8.), "alone"),
        }
    }
}

/// Beside the list the AI's sheet is over the title row: no button lies
/// under it at the list's narrowest and widest, and the title row isn't
/// pressed through it.
#[gpui::test]
fn no_button_is_under_the_ais_sheet(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = open(cx, "narrow-ai-top");
    set(&ws, 1600., true, true, true, cx);
    for list in [SIDEBAR_MIN_W, 200., 220., 240., SIDEBAR_MAX_W] {
        ws.update(cx, |ws, cx| {
            ws.right_width = list;
            cx.notify();
        });
        cx.run_until_parked();
        let ai = cx.debug_bounds("agent-panel").unwrap();
        assert_eq!(ai.top(), px(8.), "{list}");
        for b in ["toggle-phone", "toggle-live", "toggle-agent", "toggle-subtree"] {
            let b = cx.debug_bounds(b).unwrap();
            assert!(!b.intersects(&ai), "{list}: {b:?} under {ai:?}");
        }
        assert_eq!(cx.debug_bounds("note-sheet").unwrap().top(), px(HEADER_H));
        assert_eq!(cx.debug_bounds("ai-header").unwrap().size.height, px(44.));
    }
}

/// The chats' menu opens at the header's place, by its button and from
/// the menu bar.
#[gpui::test]
fn the_chats_menu_opens_where_the_header_is(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = open(cx, "narrow-ai-menu");
    for (list, top) in [(true, 8.), (false, HEADER_H)] {
        set(&ws, 1400., false, true, list, cx);
        ws.update_in(cx, |ws, window, cx| ws.open_history(window, cx));
        cx.run_until_parked();
        let at = ws.read_with(cx, |ws, _| ws.ai_header.history).expect("open");
        assert_eq!(at.y, px(top + 22.), "{list}");
        ws.update(cx, |ws, cx| { ws.ai_header.history = None; cx.notify() });
        cx.run_until_parked();
    }
}

/// Beside the list the header's free parts move the window, once a press,
/// and so do the title row's; its buttons and the chat's name don't, and a
/// double click on the name renames. Under the title row it moves nothing.
#[gpui::test]
fn the_headers_free_parts_move_the_window_in_the_title_row(cx: &mut TestAppContext) {
    let (_dir, ws, cx) = open(cx, "narrow-ai-move");
    let id = persistence::save_chat(None, "Bread", &[crate::agent_panel::Line::User("How much water?".into())]).unwrap();
    ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.chats = persistence::list_chats()));
    let moves = |cx: &mut VisualTestContext, at: Point<Pixels>| {
        crate::ui::MOVES.with(|m| m.set(0));
        cx.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
        crate::ui::MOVES.with(|m| m.get())
    };
    for (list, free) in [(false, 0), (true, 1)] {
        set(&ws, 1400., false, true, list, cx);
        ws.update_in(cx, |ws, window, cx| ws.pick_chat(id, window, cx));
        cx.run_until_parked();
        let at = |cx: &mut VisualTestContext, s: &'static str| cx.debug_bounds(s).unwrap_or_else(|| panic!("no {s}"));
        let (history, name) = (at(cx, "ai-history"), at(cx, "ai-chat-title"));
        assert_eq!(moves(cx, point((history.right() + name.left()) / 2., name.center().y)), free, "beside the name, list {list}");
        assert_eq!(moves(cx, name.center()), 0, "the name");
        let new = at(cx, "ai-new-chat").center();
        assert_eq!(moves(cx, new), 0, "New Chat");
        ws.update_in(cx, |ws, window, cx| ws.pick_chat(id, window, cx));
        cx.run_until_parked();
        if list {
            let above = point(at(cx, "right-column").left() - px(20.), px(4.));
            assert_eq!(moves(cx, above), 1, "the row above the sheet");
        }
        let name = at(cx, "ai-chat-title").center();
        for click_count in [1, 2] {
            cx.simulate_event(MouseDownEvent { button: MouseButton::Left, position: name, modifiers: Modifiers::none(), click_count, first_mouse: false });
            cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position: name, modifiers: Modifiers::none(), click_count });
        }
        cx.run_until_parked();
        assert_eq!(ws.read_with(cx, |ws, _| ws.chat_renaming), Some(id), "list {list}");
        ws.update_in(cx, |ws, window, cx| ws.cancel_rename(window, cx));
        cx.run_until_parked();
    }
}
