//! Keys to move between the editor, the AI panel and the sidebars
//! (focus-keys.md): ⌘J to the AI field, ⌘0 back to the note, ⌘⌥L and ⌘⌥R
//! giving the left sidebar and the right panel the keys, and Ctrl+W in
//! Vim's Normal mode.

use crate::app::Workspace;
use gpui::{Entity, Focusable, TestAppContext, VisualTestContext};
use learning_skills_core::{Block, BlockId, BlockKind, DocId, RichText};

struct Notes {
    a: DocId,
    b: DocId,
    b1: DocId,
    c: DocId,
}

/// A window on "SYNC TEST A", with B (and B1 under it), C and D under A.
fn open<'a>(cx: &'a mut TestAppContext, name: &str) -> (crate::persistence::TestDir, Entity<Workspace>, Notes, &'a mut VisualTestContext) {
    let dir = crate::persistence::TestDir::new(name);
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    // Active, as the window you type in is: gpui tells a blur only then.
    cx.update(|window, _| window.activate_window());
    let notes = ws.update_in(cx, |ws, window, cx| {
        let n = ws.shared.update(cx, |sh, _| {
            let lib = &mut sh.library;
            let a = lib.create_note("SYNC TEST A", None).unwrap();
            let b = lib.create_note("SYNC TEST B", Some(a)).unwrap();
            let b1 = lib.create_note("SYNC TEST B1", Some(b)).unwrap();
            let c = lib.create_note("SYNC TEST C", Some(a)).unwrap();
            lib.create_note("SYNC TEST D", Some(a)).unwrap();
            let mut first = Block::new(BlockId(500), BlockKind::Text);
            first.text = RichText::plain("SYNC TEST");
            lib.get_mut(a).unwrap().blocks = vec![first];
            crate::persistence::save_changes(lib);
            Notes { a, b, b1, c }
        });
        ws.open(n.a, window, cx);
        n
    });
    cx.run_until_parked();
    (dir, ws, notes, cx)
}

fn editor_has_keys(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| ws.read(cx).editor.read(cx).focus.is_focused(window))
}

fn field_has_keys(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| ws.read(cx).agent_field.focus_handle(cx).is_focused(window))
}

/// Which panel has the keys, and its highlighted row.
fn panel(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<(crate::app::PanelKeys, Option<DocId>)> {
    cx.update(|window, cx| ws.read(cx).panel_with_keys(window).map(|p| (p, ws.read(cx).panel_row(p))))
}

fn current(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<DocId> {
    ws.read_with(cx, |ws, _| ws.current)
}

#[gpui::test]
fn cmd_j_with_the_panel_open_puts_the_cursor_in_its_field(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "focus-cmd-j");
    cx.simulate_keystrokes("cmd-j");
    assert!(field_has_keys(&ws, cx), "opened, in its field");
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
    assert!(editor_has_keys(&ws, cx));
    cx.simulate_keystrokes("cmd-j");
    assert!(field_has_keys(&ws, cx), "to the field");
    assert!(ws.read_with(cx, |ws, _| ws.agent_open), "and the panel stays open");
    cx.simulate_keystrokes("cmd-j");
    assert!(!ws.read_with(cx, |ws, _| ws.agent_open), "from the field: closed");
    assert!(editor_has_keys(&ws, cx), "back in the note");
}

#[gpui::test]
fn cmd_0_from_the_ai_field_goes_back_to_the_note_and_keeps_the_panel(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "focus-cmd-0");
    cx.simulate_keystrokes("cmd-j");
    assert!(field_has_keys(&ws, cx));
    cx.simulate_keystrokes("cmd-0");
    assert!(editor_has_keys(&ws, cx));
    assert!(ws.read_with(cx, |ws, _| ws.agent_open), "the panel is still open");
}

#[gpui::test]
fn the_right_panel_takes_the_keys_and_return_opens_the_second_row(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-right");
    ws.update(cx, |ws, cx| {
        ws.subtree_open = false;
        cx.notify();
    });
    cx.simulate_keystrokes("cmd-alt-r");
    assert!(ws.read_with(cx, |ws, _| ws.subtree_open), "opened");
    // A's children: B, B1, C, D. The ring on the first at once, as ⌘⌥L
    // rings the open note: else nothing shows the keys moved.
    assert_eq!(panel(&ws, cx), Some((crate::app::PanelKeys::Subtree, Some(n.b))));
    assert!(cx.debug_bounds("panel-key-row").is_some(), "the row with the keys has its ring");
    cx.simulate_keystrokes("j j");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.c), "B1, then C");
    assert_eq!(current(&ws, cx), Some(n.a), "j and k don't open");
    cx.simulate_keystrokes("enter");
    assert_eq!(current(&ws, cx), Some(n.c));
    assert!(editor_has_keys(&ws, cx), "the note has the keys afterwards");
    assert_eq!(panel(&ws, cx), None);
}

#[gpui::test]
fn in_the_right_panel_k_at_the_top_stays_shift_f10_opens_the_menu_and_escape_goes_back(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-right-keys");
    cx.simulate_keystrokes("cmd-alt-r");
    cx.simulate_keystrokes("j k k");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.b), "at the top it stays");
    // h folds B (B1 goes), l unfolds it.
    cx.simulate_keystrokes("h");
    assert!(ws.read_with(cx, |ws, cx| ws.sh(cx).subtree_collapsed.contains(&n.b)));
    cx.simulate_keystrokes("l");
    assert!(!ws.read_with(cx, |ws, cx| ws.sh(cx).subtree_collapsed.contains(&n.b)));
    cx.simulate_keystrokes("shift-f10");
    assert!(cx.debug_bounds("row-menu-new-tab").is_some(), "B's menu");
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("cmd-alt-r");
    cx.simulate_keystrokes("escape");
    assert!(editor_has_keys(&ws, cx));
    assert_eq!(panel(&ws, cx), None);
    let _ = n.b1;
}

#[gpui::test]
fn the_left_sidebar_takes_the_keys_the_same_way(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-left");
    ws.update(cx, |ws, cx| {
        ws.sidebar_open = false;
        cx.notify();
    });
    cx.simulate_keystrokes("cmd-alt-l");
    assert!(ws.read_with(cx, |ws, _| ws.sidebar_open), "opened");
    // On the open note's row.
    assert_eq!(panel(&ws, cx), Some((crate::app::PanelKeys::Sidebar, Some(n.a))));
    cx.simulate_keystrokes("j");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.b));
    assert_eq!(current(&ws, cx), Some(n.a), "j doesn't open");
    cx.simulate_keystrokes("shift-f10");
    assert!(cx.debug_bounds("row-menu-new-tab").is_some(), "B's menu");
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("cmd-alt-l");
    cx.simulate_keystrokes("down down enter");
    assert_eq!(current(&ws, cx), Some(n.b1), "from A, two down: A, B, B1");
    assert!(editor_has_keys(&ws, cx));
    cx.simulate_keystrokes("cmd-alt-l");
    cx.simulate_keystrokes("escape");
    assert!(editor_has_keys(&ws, cx));
}

#[gpui::test]
fn ctrl_w_in_vims_normal_mode_moves_the_keys_along_the_open_panels(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "focus-ctrl-w");
    ws.update(cx, |ws, cx| {
        ws.sidebar_open = true;
        ws.subtree_open = true;
        ws.agent_open = true;
        ws.editor.update(cx, |ed, cx| ed.set_vim(true, false, cx));
        cx.notify();
    });
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-w h");
    assert_eq!(panel(&ws, cx).map(|p| p.0), Some(crate::app::PanelKeys::Sidebar), "left of the note: the sidebar");
    cx.simulate_keystrokes("ctrl-w l");
    assert!(editor_has_keys(&ws, cx), "then the note");
    cx.simulate_keystrokes("ctrl-w l");
    assert_eq!(panel(&ws, cx).map(|p| p.0), Some(crate::app::PanelKeys::Subtree));
    cx.simulate_keystrokes("ctrl-w l");
    assert!(field_has_keys(&ws, cx), "then the AI field");
    cx.simulate_keystrokes("cmd-0");
    cx.simulate_keystrokes("ctrl-w w");
    assert_eq!(panel(&ws, cx).map(|p| p.0), Some(crate::app::PanelKeys::Subtree), "w: the next one");
    // Only open panels count.
    ws.update(cx, |ws, cx| {
        ws.subtree_open = false;
        cx.notify();
    });
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("ctrl-w l");
    assert!(field_has_keys(&ws, cx), "past the closed panel");
}

#[gpui::test]
fn the_ring_goes_when_the_keys_go_elsewhere(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-ring-gone");
    cx.simulate_keystrokes("cmd-alt-r");
    assert!(cx.debug_bounds("panel-key-row").is_some());
    // As a click in the note does.
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
    // The next frame (a test window draws only when asked).
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(cx.debug_bounds("panel-key-row").is_none(), "no ring left behind");
    assert_eq!(ws.read_with(cx, |ws, _| ws.subtree_highlight), None, "nor a second selected row");
    assert_eq!(current(&ws, cx), Some(n.a));
}

/// The View menu's item, the title bar's AI button, a voice command and
/// the AI's own command only show or hide the panel: ⌘J's "to the field
/// first" is the key's own ("Go to AI Panel").
#[gpui::test]
fn the_ai_button_still_hides_the_panel_with_the_cursor_in_the_note(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "focus-ai-button");
    cx.simulate_keystrokes("cmd-j cmd-0");
    assert!(editor_has_keys(&ws, cx));
    ws.update_in(cx, |ws, window, cx| ws.toggle_agent(window, cx));
    assert!(!ws.read_with(cx, |ws, _| ws.agent_open), "hidden");
    ws.update_in(cx, |ws, window, cx| ws.toggle_agent(window, cx));
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    let r = ws.update_in(cx, |ws, window, cx| ws.run_command("panel.agent", &serde_json::json!({}), crate::app::commands::By::Ai, window, cx));
    assert!(r.is_ok(), "{r:?}");
    assert!(!ws.read_with(cx, |ws, _| ws.agent_open), "the AI's command hides it too");
    // The View menu's "Hide AI Panel" (its action, as the menu sends it).
    cx.simulate_keystrokes("cmd-j cmd-0");
    cx.dispatch_action(crate::app::ToggleAgent);
    assert!(!ws.read_with(cx, |ws, _| ws.agent_open), "the menu item that says Hide hides");
}

fn vim_on(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| ed.set_vim(true, false, cx)));
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
}

/// The plugin's `]n` `[n` `]N` `[N` in Vim's Normal mode: by the tree.
#[gpui::test]
fn brackets_n_open_the_sibling_notes_in_vim(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-siblings");
    ws.update_in(cx, |ws, window, cx| ws.open(n.b, window, cx));
    vim_on(&ws, cx);
    cx.simulate_keystrokes("] n");
    assert_eq!(current(&ws, cx), Some(n.c), "B's next sibling");
    cx.simulate_keystrokes("] N");
    let d = ws.read_with(cx, |ws, cx| *ws.lib(cx).children(n.a).last().unwrap());
    assert_eq!(current(&ws, cx), Some(d), "the last one under A");
    cx.simulate_keystrokes("[ N");
    assert_eq!(current(&ws, cx), Some(n.b), "the first one");
    cx.simulate_keystrokes("[ n");
    assert_eq!(current(&ws, cx), Some(n.a), "the first child: back to its parent");
    assert!(editor_has_keys(&ws, cx), "the note keeps the keys");
}

/// In a panel with the keys, `]n` and friends move its highlight along
/// the same tree, without opening; `q` goes back as Escape does.
#[gpui::test]
fn in_a_panel_brackets_move_the_highlight_and_q_goes_back(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-panel-siblings");
    cx.simulate_keystrokes("cmd-alt-r");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.b));
    cx.simulate_keystrokes("] n");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.c), "past B1, to C");
    cx.simulate_keystrokes("[ shift-n");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.b));
    assert_eq!(current(&ws, cx), Some(n.a), "nothing opened");
    cx.simulate_keystrokes("q");
    assert!(editor_has_keys(&ws, cx));
    assert_eq!(panel(&ws, cx), None);
}

/// ⌥h, as his Neovim maps it to Ctrl+W h: in Vim's Normal mode and in a
/// panel, never while typing. ⌥l goes right and comes back.
#[gpui::test]
fn alt_h_and_l_move_along_the_panels_as_ctrl_w_does(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "focus-alt-hl");
    ws.update(cx, |ws, cx| {
        ws.sidebar_open = true;
        ws.subtree_open = true;
        cx.notify();
    });
    vim_on(&ws, cx);
    cx.simulate_keystrokes("alt-l");
    assert_eq!(panel(&ws, cx).map(|p| p.0), Some(crate::app::PanelKeys::Subtree));
    cx.simulate_keystrokes("alt-h");
    assert!(editor_has_keys(&ws, cx));
    cx.simulate_keystrokes("alt-h");
    assert_eq!(panel(&ws, cx).map(|p| p.0), Some(crate::app::PanelKeys::Sidebar));
    cx.simulate_keystrokes("alt-l");
    assert!(editor_has_keys(&ws, cx), "from the left sidebar: the note");
    // In Insert mode ⌥h types its character, as always.
    cx.simulate_keystrokes("i alt-h");
    assert!(editor_has_keys(&ws, cx), "still in the note");
}

/// A note with nothing under it (the owner, on 1019: "no need to select
/// anything to show that box"): the panel's "No children" stays quiet
/// text, with no ring round it, by ⌘⌥R or a click. The keys still go to
/// the panel; the ring is on the header's + (after a click, from the
/// first key pressed), and Enter adds a child.
#[gpui::test]
fn on_a_note_with_no_children_the_ring_is_on_the_plus(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-right-empty");
    if !ws.read_with(cx, |ws, _| ws.subtree_open) {
        ws.update_in(cx, |ws, window, cx| ws.toggle_subtree(window, cx));
    }
    ws.update_in(cx, |ws, window, cx| ws.open(n.c, window, cx));
    cx.run_until_parked();
    assert!(!ring(cx));
    let panel_box = cx.debug_bounds("subtree-panel").expect("the right panel");
    let below = gpui::point(panel_box.center().x, panel_box.bottom() - gpui::px(20.));
    for how in ["cmd-alt-r", "a click"] {
        ws.update_in(cx, |ws, window, cx| ws.keys_to_note(window, cx));
        cx.run_until_parked();
        if how == "a click" {
            // A click alone draws no ring (the owner, 2026-12-24); the
            // first key there does (j: nothing to move to).
            click(below, cx);
            assert!(!ring(cx), "a click: no ring until a key");
            cx.simulate_keystrokes("j");
        } else {
            cx.simulate_keystrokes(how);
        }
        cx.run_until_parked();
        assert_eq!(panel(&ws, cx), Some((crate::app::PanelKeys::Subtree, None)), "{how}: the keys here, no row");
        assert!(ring(cx), "{how}: focus is seen");
        let ring_at = cx.debug_bounds("panel-key-row").unwrap();
        let words = cx.debug_bounds("subtree-empty").expect("the words stay");
        let plus = cx.debug_bounds("subtree-add-child-box").expect("the +");
        assert!(!ring_at.intersects(&words), "{how}: no ring round \"No children\"");
        assert!(plus.contains(&ring_at.center()), "{how}: the ring on the +");
    }
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let kids = ws.read_with(cx, |ws, cx| ws.lib(cx).children(n.c).to_vec());
    assert_eq!(kids.len(), 1, "Enter adds a child");
    assert_eq!(ws.read_with(cx, |ws, _| ws.renaming), Some(kids[0]), "named in its row");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
}

/// Space in a panel with the keys (panel-space-fold.md, his request on
/// 932): on a row with children it folds an open row and unfolds a folded
/// one. Right panel first: B has B1 under it.
#[gpui::test]
fn space_folds_and_unfolds_in_the_right_panel(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "space-fold-right");
    cx.simulate_keystrokes("cmd-alt-r");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.b));
    let folded = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.sh(cx).subtree_collapsed.contains(&n.b));
    cx.simulate_keystrokes("space");
    assert!(folded(&ws, cx), "space folds B");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.b), "the highlight stays on B");
    cx.simulate_keystrokes("space");
    assert!(!folded(&ws, cx), "space again unfolds it");
    assert_eq!(current(&ws, cx), Some(n.a), "nothing opens");
    // C has no children: nothing changes, the highlight stays (not up to
    // the parent, as h does).
    cx.simulate_keystrokes("j j");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.c));
    let before = ws.read_with(cx, |ws, cx| ws.sh(cx).subtree_collapsed.clone());
    cx.simulate_keystrokes("space");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.c), "the highlight stays on C");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.sh(cx).subtree_collapsed.clone()), before, "nothing folds");
}

/// The same in the left sidebar: A, the open note, has B, C and D.
#[gpui::test]
fn space_folds_and_unfolds_in_the_left_sidebar(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "space-fold-left");
    cx.simulate_keystrokes("cmd-alt-l");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.a));
    let folded = |id: DocId, ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.sh(cx).collapsed.contains(&id));
    let start = folded(n.a, &ws, cx);
    cx.simulate_keystrokes("space");
    assert_eq!(folded(n.a, &ws, cx), !start, "space toggles A");
    cx.simulate_keystrokes("space");
    assert_eq!(folded(n.a, &ws, cx), start, "and back");
    // B1 has nothing under it: nothing changes, the highlight stays.
    if start {
        cx.simulate_keystrokes("space");
    }
    cx.simulate_keystrokes("j j");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.b1));
    let before = ws.read_with(cx, |ws, cx| ws.sh(cx).collapsed.clone());
    cx.simulate_keystrokes("space");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.b1), "the highlight stays");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.sh(cx).collapsed.clone()), before, "nothing folds");
}

/// On the right panel's outline (headings, not notes), space does nothing.
#[gpui::test]
fn space_on_the_outline_does_nothing(cx: &mut TestAppContext) {
    let (_dir, ws, _n, cx) = open(cx, "space-fold-outline");
    ws.update(cx, |ws, cx| {
        ws.subtree_open = true;
        ws.subtree_outline = true;
        cx.notify();
    });
    cx.simulate_keystrokes("cmd-alt-r");
    let state = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        ws.read_with(cx, |ws, cx| (ws.sh(cx).subtree_collapsed.clone(), ws.sh(cx).collapsed.clone(), ws.outline_highlight, ws.subtree_outline, ws.current))
    };
    let before = state(&ws, cx);
    cx.simulate_keystrokes("space");
    assert_eq!(state(&ws, cx), before);
}

/// The owner's "G gg … next to j k": in the left sidebar, G puts the
/// highlight on the last row and scrolls it into view, gg back on the
/// first; neither opens a note.
#[gpui::test]
fn gg_and_shift_g_in_the_left_sidebar(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "gg-left");
    // Enough top-level notes that the last is far below the window.
    let last = ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let mut last = None;
            for i in 0..120 {
                last = sh.library.create_note(format!("SYNC TEST row {i}"), None);
            }
            crate::persistence::save_changes(&mut sh.library);
            last.unwrap()
        })
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-alt-l");
    cx.run_until_parked();
    let offset = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, _| f32::from(ws.sidebar_list_scroll.0.borrow().base_handle.offset().y));
    assert_eq!(offset(&ws, cx), 0.);
    cx.simulate_keystrokes("shift-g");
    cx.run_until_parked();
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(last), "G: the last row");
    assert!(offset(&ws, cx) < -1000., "scrolled down to it: {}", offset(&ws, cx));
    assert_eq!(current(&ws, cx), Some(n.a), "G doesn't open");
    cx.simulate_keystrokes("g g");
    cx.run_until_parked();
    let first = ws.read_with(cx, |ws, cx| ws.lib(cx).roots()[0]);
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(first), "gg: the first row");
    assert_eq!(offset(&ws, cx), 0., "scrolled back up");
    // j and k still step from there.
    cx.simulate_keystrokes("j");
    assert_ne!(panel(&ws, cx).and_then(|p| p.1), Some(first));
}

/// In the right panel: G on the last note under this one, gg on the first;
/// Space still folds there.
#[gpui::test]
fn gg_and_shift_g_in_the_right_panel(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "gg-right");
    cx.simulate_keystrokes("cmd-alt-r");
    cx.run_until_parked();
    let rows = ws.read_with(cx, |ws, cx| crate::subtree::flat_descendants(ws.lib(cx), &ws.sh(cx).subtree_collapsed, n.a).into_iter().map(|r| r.0).collect::<Vec<_>>());
    cx.simulate_keystrokes("shift-g");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), rows.last().copied(), "G: the last");
    cx.simulate_keystrokes("g g");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.b), "gg: the first");
    cx.simulate_keystrokes("space");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, cx| ws.sh(cx).subtree_collapsed.contains(&n.b)), "Space still folds B");
    let _ = (n.b1, n.c);
}

/// On the outline: G rings the last heading, gg the first.
#[gpui::test]
fn gg_and_shift_g_on_the_outline(cx: &mut TestAppContext) {
    let (_dir, ws, _n, cx) = open(cx, "gg-outline");
    ws.update_in(cx, |ws, window, cx| {
        let id = ws.shared.update(cx, |sh, _| {
            let id = sh.library.create_note("SYNC TEST Outline", None).unwrap();
            let mut blocks = Vec::new();
            for i in 0..30 {
                let mut h = Block::new(BlockId(900 + i), BlockKind::Heading { level: 2 });
                h.text = RichText::plain(&format!("Heading {i}"));
                blocks.push(h);
            }
            sh.library.get_mut(id).unwrap().blocks = blocks;
            crate::persistence::save_changes(&mut sh.library);
            id
        });
        ws.open(id, window, cx);
    });
    ws.update(cx, |ws, cx| {
        ws.subtree_open = true;
        ws.subtree_outline = true;
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-alt-r");
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-g");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.outline_highlight), Some(BlockId(929)), "G: the last heading");
    cx.simulate_keystrokes("g g");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.outline_highlight), Some(BlockId(900)), "gg: the first");
}

/// A lone g does nothing and breaks nothing: j after it still steps.
#[gpui::test]
fn a_lone_g_in_a_panel_waits_and_j_still_steps(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "gg-lone");
    cx.simulate_keystrokes("cmd-alt-r");
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.b));
    cx.simulate_keystrokes("g j");
    cx.run_until_parked();
    assert_eq!(panel(&ws, cx).and_then(|p| p.1), Some(n.b1), "g then j: one row down");
    assert_eq!(current(&ws, cx), Some(n.a));
}

/// Whether the keyboard ring is drawn, on a fresh frame.
fn ring(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    cx.debug_bounds("panel-key-row").is_some()
}

fn click(at: gpui::Point<gpui::Pixels>, cx: &mut VisualTestContext) {
    cx.simulate_click(at, gpui::Modifiers::none());
    cx.run_until_parked();
}

/// The owner, on 2026-12-24 (changing his word of 1016): a click in a
/// side panel leaves no ring: the outlined box is for the keyboard. The
/// panel still has the keys after the click, as before: on a row (its
/// note opens), on the header, below the rows, with or without the keys
/// there first.
#[gpui::test]
fn a_mouse_click_in_a_side_panel_leaves_no_ring(cx: &mut TestAppContext) {
    use crate::app::PanelKeys;
    let (_dir, ws, n, cx) = open(cx, "focus-click-ring");
    if !ws.read_with(cx, |ws, _| ws.subtree_open) {
        ws.update_in(cx, |ws, window, cx| ws.toggle_subtree(window, cx));
        cx.run_until_parked();
    }
    assert!(!ring(cx), "no ring to start with");
    let panel_box = cx.debug_bounds("subtree-panel").expect("the right panel");
    let header = gpui::point(panel_box.center().x, panel_box.top() + gpui::px(14.));
    let below = gpui::point(panel_box.center().x, panel_box.bottom() - gpui::px(20.));
    let mut ringed = Vec::new();
    let mut keys_lost = Vec::new();
    for keys_first in [false, true] {
        for place in ["a row", "the header", "below the rows"] {
            ws.update_in(cx, |ws, window, cx| {
                ws.open(n.a, window, cx);
                ws.keys_to_note(window, cx);
            });
            cx.run_until_parked();
            if keys_first {
                cx.simulate_keystrokes("cmd-alt-r");
                cx.run_until_parked();
                assert!(ring(cx), "{place}: the ring by ⌘⌥R, before the click");
            }
            let at = match place {
                // B's row in the right panel (the sidebar's tree has A
                // folded, so the only one).
                "a row" => cx.debug_bounds(Box::leak(format!("doc-row-{}", n.b.0).into_boxed_str())).expect("B's row in the right panel").center(),
                "the header" => header,
                _ => below,
            };
            click(at, cx);
            let label = format!("{place}{}", if keys_first { ", after ⌘⌥R" } else { "" });
            if ring(cx) {
                ringed.push(label.clone());
            }
            // No row of the right panel looks selected either: none of
            // them is the open note.
            if panel(&ws, cx) != Some((PanelKeys::Subtree, None)) || editor_has_keys(&ws, cx) {
                keys_lost.push(label.clone());
            }
            if place == "a row" {
                assert_eq!(current(&ws, cx), Some(n.b), "{label}: B opens");
            }
        }
    }
    assert!(ringed.is_empty(), "a ring left after a click on: {ringed:?}");
    assert!(keys_lost.is_empty(), "the keys not in the right panel (on no row) after a click on: {keys_lost:?}");

    // The left sidebar: a row (its note opens, filled as the open note,
    // not ringed), and below the rows.
    ws.update_in(cx, |ws, window, cx| ws.keys_to_note(window, cx));
    cx.run_until_parked();
    let row_a = cx.debug_bounds(Box::leak(format!("doc-row-{}", n.a.0).into_boxed_str())).expect("A's row in the sidebar").center();
    click(row_a, cx);
    assert!(!ring(cx), "no ring after a click on a sidebar row");
    assert_eq!(panel(&ws, cx), Some((PanelKeys::Sidebar, Some(n.a))), "the sidebar has the keys, on A");
    assert_eq!(current(&ws, cx), Some(n.a));
    ws.update_in(cx, |ws, window, cx| ws.keys_to_note(window, cx));
    cx.run_until_parked();
    let tab = cx.debug_bounds("notes-tab").expect("the sidebar's notes");
    click(gpui::point(tab.center().x, tab.bottom() - gpui::px(20.)), cx);
    assert!(!ring(cx), "no ring after a click below the sidebar's rows");
    assert_eq!(panel(&ws, cx).map(|(p, _)| p), Some(PanelKeys::Sidebar));

    // A double-click still renames: the keys stay in the name.
    ws.update_in(cx, |ws, window, cx| ws.keys_to_note(window, cx));
    cx.run_until_parked();
    cx.simulate_event(gpui::MouseDownEvent { position: row_a, modifiers: gpui::Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1, first_mouse: false });
    cx.simulate_event(gpui::MouseUpEvent { position: row_a, modifiers: gpui::Modifiers::none(), button: gpui::MouseButton::Left, click_count: 1 });
    cx.simulate_event(gpui::MouseDownEvent { position: row_a, modifiers: gpui::Modifiers::none(), button: gpui::MouseButton::Left, click_count: 2, first_mouse: false });
    cx.simulate_event(gpui::MouseUpEvent { position: row_a, modifiers: gpui::Modifiers::none(), button: gpui::MouseButton::Left, click_count: 2 });
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, _| ws.renaming), Some(n.a), "a double-click renames A");
    assert_eq!(panel(&ws, cx), None, "the keys are in the name, not the panel");
    // The only text field in either panel is a row's name while it's
    // typed: a click in it keeps the typing there.
    let field = cx.debug_bounds("rename-input").expect("the name field").center();
    click(field, cx);
    assert_eq!(ws.read_with(cx, |ws, _| ws.renaming), Some(n.a), "still renaming after a click in the field");
    assert_eq!(panel(&ws, cx), None, "the panel didn't take the keys");
    assert!(cx.update(|window, cx| ws.read(cx).rename_field.focus_handle(cx).is_focused(window)), "the name field has the keys");
}

/// The ring is the keyboard's: after a click on a row (no ring), the
/// first key pressed in the panel brings it back, on the row the key
/// lands on; and ⌘⌥R and ⌘⌥L after a click show it at once.
#[gpui::test]
fn after_a_click_the_first_key_in_the_panel_brings_the_ring_back(cx: &mut TestAppContext) {
    use crate::app::PanelKeys;
    let (_dir, ws, n, cx) = open(cx, "focus-click-then-keys");
    if !ws.read_with(cx, |ws, _| ws.subtree_open) {
        ws.update_in(cx, |ws, window, cx| ws.toggle_subtree(window, cx));
        cx.run_until_parked();
    }
    // The right panel: click B (it opens; B1 is its only row), then j.
    let row_b = cx.debug_bounds(Box::leak(format!("doc-row-{}", n.b.0).into_boxed_str())).expect("B's row in the right panel").center();
    click(row_b, cx);
    assert_eq!(current(&ws, cx), Some(n.b));
    assert!(!ring(cx), "no ring after the click");
    cx.simulate_keystrokes("j");
    cx.run_until_parked();
    assert!(ring(cx), "j in the panel: the ring is back");
    assert_eq!(panel(&ws, cx), Some((PanelKeys::Subtree, Some(n.b1))), "on the first row");

    // A click again takes it away; ⌘⌥R shows it at once.
    let panel_box = cx.debug_bounds("subtree-panel").expect("the right panel");
    click(gpui::point(panel_box.center().x, panel_box.bottom() - gpui::px(20.)), cx);
    assert!(!ring(cx), "no ring after a click below the rows");
    cx.simulate_keystrokes("cmd-alt-r");
    cx.run_until_parked();
    assert!(ring(cx), "⌘⌥R: the ring");
    assert_eq!(panel(&ws, cx), Some((PanelKeys::Subtree, Some(n.b1))));

    // The left sidebar: click A's row, then a key that moves nothing
    // (k on the first row): the ring is on A.
    ws.update_in(cx, |ws, window, cx| ws.keys_to_note(window, cx));
    cx.run_until_parked();
    let row_a = cx.debug_bounds(Box::leak(format!("doc-row-{}", n.a.0).into_boxed_str())).expect("A's row in the sidebar").center();
    click(row_a, cx);
    assert!(!ring(cx), "no ring after a click on a sidebar row");
    cx.simulate_keystrokes("k");
    cx.run_until_parked();
    assert!(ring(cx), "k in the sidebar: the ring is back");
    assert_eq!(panel(&ws, cx).map(|(p, _)| p), Some(PanelKeys::Sidebar));
    click(row_a, cx);
    assert!(!ring(cx));
    cx.simulate_keystrokes("cmd-alt-l");
    cx.run_until_parked();
    assert!(ring(cx), "⌘⌥L: the ring");
}

/// The right panel shown.
fn right_panel_open(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    if !ws.read_with(cx, |ws, _| ws.subtree_open) {
        ws.update_in(cx, |ws, window, cx| ws.toggle_subtree(window, cx));
        cx.run_until_parked();
    }
}

/// The ring is drawn, the right panel has the keys, and both are on `id`.
#[track_caller]
fn ring_on(id: DocId, ws: &Entity<Workspace>, cx: &mut VisualTestContext, why: &str) {
    assert!(ring(cx), "{why}: the ring is drawn");
    assert_eq!(panel(ws, cx), Some((crate::app::PanelKeys::Subtree, Some(id))), "{why}: the keys' row");
    let at = cx.debug_bounds("panel-key-row").unwrap();
    let row = cx.debug_bounds(Box::leak(format!("doc-row-{}", id.0).into_boxed_str())).expect("the note's row");
    assert!(row.contains(&at.center()), "{why}: the ring is on that note's row");
}

fn below_the_right_rows(cx: &mut VisualTestContext) -> gpui::Point<gpui::Pixels> {
    let panel_box = cx.debug_bounds("subtree-panel").expect("the right panel");
    gpui::point(panel_box.center().x, panel_box.bottom() - gpui::px(20.))
}

/// The owner, 2026-12-24: "when Option-L focuses on the right sidebar and
/// opens a child, when later comes back to it it should remember where it
/// was". ⌥L, j j, Return opens the third row (C); back on A, the panel
/// takes the keys again on C, by every way in, and j carries on to D.
#[gpui::test]
fn the_right_panel_comes_back_to_the_row_it_was_on(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-right-remembers");
    right_panel_open(&ws, cx);
    vim_on(&ws, cx);
    let d = ws.read_with(cx, |ws, cx| *ws.lib(cx).children(n.a).last().unwrap());
    cx.simulate_keystrokes("alt-l");
    ring_on(n.b, &ws, cx, "nothing remembered yet: the first row");
    cx.simulate_keystrokes("j j enter");
    cx.run_until_parked();
    assert_eq!(current(&ws, cx), Some(n.c), "the third row opens");
    assert!(editor_has_keys(&ws, cx));
    ws.update_in(cx, |ws, window, cx| ws.open(n.a, window, cx));
    cx.run_until_parked();
    for how in ["alt-l", "cmd-alt-r", "ctrl-w l", "a click"] {
        ws.update_in(cx, |ws, window, cx| ws.keys_to_note(window, cx));
        cx.run_until_parked();
        if how == "a click" {
            // A click draws no ring; the first key lands on the row.
            let at = below_the_right_rows(cx);
            click(at, cx);
            assert!(!ring(cx), "a click: no ring until a key");
            cx.simulate_keystrokes("j");
        } else {
            cx.simulate_keystrokes(how);
        }
        cx.run_until_parked();
        ring_on(n.c, &ws, cx, how);
        cx.simulate_keystrokes("j");
        ring_on(d, &ws, cx, &format!("{how}, then j: the next one"));
        cx.simulate_keystrokes("k");
    }
    // A row only highlighted (not opened) is where it was too.
    cx.simulate_keystrokes("j escape");
    assert!(editor_has_keys(&ws, cx));
    cx.simulate_keystrokes("alt-l");
    ring_on(d, &ws, cx, "left on D with Escape");
}

/// C1 and C2 under C.
fn two_under_c(ws: &Entity<Workspace>, n: &Notes, cx: &mut VisualTestContext) -> (DocId, DocId) {
    let c = n.c;
    let made = ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let c1 = sh.library.create_note("SYNC TEST C1", Some(c)).unwrap();
            let c2 = sh.library.create_note("SYNC TEST C2", Some(c)).unwrap();
            crate::persistence::save_changes(&mut sh.library);
            (c1, c2)
        })
    });
    cx.run_until_parked();
    made
}

/// Return re-roots the panel on the opened child: its list starts on its
/// own first row, and the parent's row is kept for the way back (⌘[).
#[gpui::test]
fn back_on_the_parent_the_right_panel_is_on_the_child_that_was_opened(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-right-remembers-back");
    right_panel_open(&ws, cx);
    let (c1, _c2) = two_under_c(&ws, &n, cx);
    cx.simulate_keystrokes("cmd-alt-r j j enter");
    cx.run_until_parked();
    assert_eq!(current(&ws, cx), Some(n.c));
    cx.simulate_keystrokes("cmd-alt-r");
    ring_on(c1, &ws, cx, "C's own list, never visited: its first row");
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes("cmd-[");
    cx.run_until_parked();
    assert_eq!(current(&ws, cx), Some(n.a), "Back: on A again");
    cx.simulate_keystrokes("cmd-alt-r");
    ring_on(n.c, &ws, cx, "back on A");
}

/// The remembered note deleted meanwhile: the first row, as before.
#[gpui::test]
fn a_remembered_row_that_is_gone_falls_back_to_the_first(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-right-remembers-gone");
    right_panel_open(&ws, cx);
    cx.simulate_keystrokes("cmd-alt-r j j");
    ring_on(n.c, &ws, cx, "on C");
    cx.simulate_keystrokes("escape");
    let c = n.c;
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, cx| {
            sh.library.remove(c);
            crate::persistence::save_changes(&mut sh.library);
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-alt-r");
    ring_on(n.b, &ws, cx, "C is gone");
}

/// The remembered note now hidden inside a folded row: the folded row;
/// unfolded again, the note itself.
#[gpui::test]
fn a_remembered_row_inside_a_folded_one_lands_on_the_folded_row(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-right-remembers-folded");
    right_panel_open(&ws, cx);
    let (_c1, c2) = two_under_c(&ws, &n, cx);
    // A's rows: B, B1, C, C1, C2, D.
    cx.simulate_keystrokes("cmd-alt-r j j j j");
    ring_on(c2, &ws, cx, "on C2");
    cx.simulate_keystrokes("escape");
    ws.update(cx, |ws, cx| ws.toggle_subtree_folded(n.c, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-alt-r");
    ring_on(n.c, &ws, cx, "C2 is inside folded C");
    cx.simulate_keystrokes("escape");
    ws.update(cx, |ws, cx| ws.toggle_subtree_folded(n.c, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-alt-r");
    ring_on(c2, &ws, cx, "unfolded again");
}

/// Each note keeps its own row: A's on C, C's on C2.
#[gpui::test]
fn two_notes_each_remember_their_own_row(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-right-remembers-two");
    right_panel_open(&ws, cx);
    let (_c1, c2) = two_under_c(&ws, &n, cx);
    cx.simulate_keystrokes("cmd-alt-r j j enter");
    cx.run_until_parked();
    assert_eq!(current(&ws, cx), Some(n.c));
    cx.simulate_keystrokes("cmd-alt-r j enter");
    cx.run_until_parked();
    assert_eq!(current(&ws, cx), Some(c2), "C's second row");
    for _ in 0..2 {
        ws.update_in(cx, |ws, window, cx| ws.open(n.c, window, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("cmd-alt-r");
        ring_on(c2, &ws, cx, "on C: its own row");
        cx.simulate_keystrokes("escape");
        ws.update_in(cx, |ws, window, cx| ws.open(n.a, window, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("cmd-alt-r");
        ring_on(n.c, &ws, cx, "on A: its own row");
        cx.simulate_keystrokes("escape");
    }
}

/// After a click in the right panel (the keys there, no row ringed),
/// Return never opens a row that has no ring: the first Return only
/// brings the ring, on the row j and k would land on; the next opens it.
#[gpui::test]
fn return_as_the_first_key_after_a_click_only_brings_the_ring(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-right-click-return");
    right_panel_open(&ws, cx);
    let (c1, c2) = two_under_c(&ws, &n, cx);
    // A click on a child's row: it opens, the panel lists its children.
    let row_c = cx.debug_bounds(Box::leak(format!("doc-row-{}", n.c.0).into_boxed_str())).expect("C's row in the right panel").center();
    click(row_c, cx);
    assert_eq!(current(&ws, cx), Some(n.c));
    assert!(!ring(cx));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(current(&ws, cx), Some(n.c), "Return opens nothing that had no ring");
    ring_on(c1, &ws, cx, "the first Return: the ring on the start row");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(current(&ws, cx), Some(c1), "the next Return opens it");
    assert!(editor_has_keys(&ws, cx), "and the note has the keys");
    // A click on the header or below the rows, with a row remembered
    // (C2 under C, left with Escape): the same, on that row.
    ws.update_in(cx, |ws, window, cx| ws.open(n.c, window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-alt-r j escape");
    let panel_box = cx.debug_bounds("subtree-panel").expect("the right panel");
    let header = gpui::point(panel_box.center().x, panel_box.top() + gpui::px(14.));
    for (place, at) in [("the header", header), ("below the rows", below_the_right_rows(cx))] {
        ws.update_in(cx, |ws, window, cx| {
            ws.open(n.c, window, cx);
            ws.keys_to_note(window, cx);
        });
        cx.run_until_parked();
        click(at, cx);
        assert_eq!(panel(&ws, cx), Some((crate::app::PanelKeys::Subtree, None)), "{place}");
        assert!(!ring(cx), "{place}: no ring after the click");
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(current(&ws, cx), Some(n.c), "{place}: Return opens nothing yet");
        ring_on(c2, &ws, cx, place);
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(current(&ws, cx), Some(c2), "{place}: the next Return opens the ringed row");
        assert!(editor_has_keys(&ws, cx));
    }
}

/// A click moves nothing: the list doesn't jump to the remembered row
/// (it has no ring yet). The first key brings the ring and the row into
/// view; by keyboard (⌘⌥R) the row is in view at once.
#[gpui::test]
fn a_click_in_the_right_panel_does_not_scroll_its_list(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-right-click-no-scroll");
    right_panel_open(&ws, cx);
    let a = n.a;
    let last = ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let mut last = None;
            for i in 0..120 {
                last = sh.library.create_note(format!("SYNC TEST row {i}"), Some(a));
            }
            crate::persistence::save_changes(&mut sh.library);
            last.unwrap()
        })
    });
    cx.run_until_parked();
    let offset = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        ws.read_with(cx, |ws, _| f32::from(ws.subtree_list_scroll.0.borrow().base_handle.offset().y))
    };
    let to_top = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        ws.update_in(cx, |ws, window, cx| {
            ws.keys_to_note(window, cx);
            ws.subtree_list_scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
            cx.notify();
        });
        cx.run_until_parked();
    };
    // The last row remembered, far below the window.
    cx.simulate_keystrokes("cmd-alt-r shift-g");
    assert!(offset(&ws, cx) < -1000., "G scrolled down: {}", offset(&ws, cx));
    to_top(&ws, cx);
    assert_eq!(offset(&ws, cx), 0., "back at the top");
    let panel_box = cx.debug_bounds("subtree-panel").expect("the right panel");
    let header = gpui::point(panel_box.center().x, panel_box.top() + gpui::px(14.));
    click(header, cx);
    assert_eq!(panel(&ws, cx), Some((crate::app::PanelKeys::Subtree, None)), "the keys by the click");
    assert_eq!(offset(&ws, cx), 0., "a click doesn't scroll the list");
    cx.simulate_keystrokes("k");
    cx.run_until_parked();
    assert!(offset(&ws, cx) < -1000., "the first key: the remembered row in view");
    assert_eq!(panel(&ws, cx), Some((crate::app::PanelKeys::Subtree, Some(last))));
    to_top(&ws, cx);
    cx.simulate_keystrokes("cmd-alt-r");
    cx.run_until_parked();
    assert!(offset(&ws, cx) < -1000., "by keyboard: in view at once");
}

/// A row opened with a click is "where it was" too.
#[gpui::test]
fn a_clicked_row_is_remembered_as_well(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-right-click-remembered");
    right_panel_open(&ws, cx);
    let row_c = cx.debug_bounds(Box::leak(format!("doc-row-{}", n.c.0).into_boxed_str())).expect("C's row in the right panel").center();
    click(row_c, cx);
    assert_eq!(current(&ws, cx), Some(n.c), "the click opens C");
    assert!(!ring(cx), "and leaves no ring");
    ws.update_in(cx, |ws, window, cx| ws.open(n.a, window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-alt-r");
    ring_on(n.c, &ws, cx, "back on A");
}

/// The rows are kept for the last 64 notes listed, the oldest dropped.
#[gpui::test]
fn the_remembered_rows_are_bounded(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "focus-right-remembers-bound");
    ws.update(cx, |ws, cx| {
        let open = ws.current;
        for i in 0..200 {
            ws.current = Some(DocId(10_000 + i));
            ws.remember_subtree_row(n.b, cx);
            ws.remember_subtree_row(n.c, cx);
        }
        ws.current = open;
        assert_eq!(ws.subtree_rows.len(), 64);
        assert_eq!(ws.subtree_rows.last(), Some(&(DocId(10_199), n.c)), "the latest kept, one row a note");
        assert_eq!(ws.subtree_rows.first().map(|r| r.0), Some(DocId(10_136)), "the oldest dropped");
    });
}

/// The open note's text, selection, scroll and Vim mode.
fn note_state(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| {
        let ed = ws.editor.read(cx);
        let words: Vec<&str> = ed.core.doc.blocks.iter().map(|b| b.text.text.as_str()).collect();
        format!("{:?} {:?} {:?} {:?}", ed.core.sel, ed.list.logical_scroll_top(), ed.vim.mode, words)
    })
}

fn message(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.agent_field.read(cx).text().to_string())
}

/// A long note, scrolled down, with words selected in the block at the top
/// of the view.
fn selected_far_down(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| {
        ws.editor.update(cx, |ed, cx| {
            ed.core.doc.blocks = (0..120)
                .map(|i| {
                    let mut b = Block::new(BlockId(1000 + i), BlockKind::Text);
                    b.text = RichText::plain(&format!("SYNC TEST line {i}"));
                    b
                })
                .collect();
            cx.notify();
        });
        ws.refocus_editor(window, cx);
    });
    cx.run_until_parked();
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, cx| {
            let at = |offset| learning_skills_core::editor::Pos { block: BlockId(1060), offset };
            ed.core.sel = Some(learning_skills_core::editor::Sel { anchor: at(2), caret: at(7) });
            ed.list.scroll_to(gpui::ListOffset { item_ix: 58, offset_in_item: gpui::px(3.) });
            cx.notify();
        })
    });
    cx.run_until_parked();
}

/// The owner, 2026-12-27: ⌥L from the note to the right side, and there
/// ⌥L back to where the cursor was. While typing too, and it types nothing.
#[gpui::test]
fn alt_l_goes_to_the_right_panel_and_back_to_the_same_place(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "alt-l-right-panel");
    right_panel_open(&ws, cx);
    selected_far_down(&ws, cx);
    for vim in ["off", "Insert"] {
        if vim == "Insert" {
            vim_on(&ws, cx);
            cx.simulate_keystrokes("i");
        }
        let before = note_state(&ws, cx);
        cx.simulate_keystrokes("alt-l->\u{ac}");
        ring_on(n.b, &ws, cx, vim);
        cx.simulate_keystrokes("alt-l->\u{ac}");
        cx.run_until_parked();
        assert!(editor_has_keys(&ws, cx), "Vim {vim}: back in the note");
        assert_eq!(note_state(&ws, cx), before, "Vim {vim}: as it was left, nothing typed");
    }
}

#[gpui::test]
fn alt_l_goes_to_the_ai_field_and_back_and_types_in_neither(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "alt-l-ai");
    ws.update(cx, |ws, cx| {
        ws.subtree_open = false;
        ws.agent_open = true;
        cx.notify();
    });
    selected_far_down(&ws, cx);
    let before = note_state(&ws, cx);
    cx.simulate_keystrokes("alt-l->\u{ac}");
    assert!(field_has_keys(&ws, cx), "the right panel is closed: the AI field");
    cx.simulate_input("hello");
    cx.simulate_keystrokes("alt-l->\u{ac}");
    cx.run_until_parked();
    assert!(editor_has_keys(&ws, cx));
    assert_eq!(note_state(&ws, cx), before);
    assert_eq!(message(&ws, cx), "hello", "the message is kept, nothing added");
    // With both open: where it last came back from.
    right_panel_open(&ws, cx);
    cx.simulate_keystrokes("alt-l");
    assert!(field_has_keys(&ws, cx), "the AI field again");
    cx.simulate_keystrokes("alt-l cmd-alt-r alt-l alt-l");
    assert_eq!(panel(&ws, cx).map(|p| p.0), Some(crate::app::PanelKeys::Subtree), "now the right panel");
}

/// The other fields on the right come back too: a child's name typed in
/// the right panel (kept), the AI panel's search in its chats (closed).
#[gpui::test]
fn alt_l_comes_back_from_the_other_fields_on_the_right(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "alt-l-right-fields");
    right_panel_open(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.start_rename(n.b, Some(crate::sidebar::Slot::Subtree), window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("cmd-a");
    cx.simulate_input("SYNC TEST new");
    cx.simulate_keystrokes("alt-l->\u{ac}");
    cx.run_until_parked();
    assert!(editor_has_keys(&ws, cx));
    assert_eq!(ws.read_with(cx, |ws, cx| ws.lib(cx).get(n.b).unwrap().title.text.clone()), "SYNC TEST new");
    // More chats than the history lists without its search field.
    for i in 0..12 {
        crate::persistence::save_chat(None, &format!("SYNC TEST {i}"), &[crate::agent_panel::Line::User("x".into())]).unwrap();
    }
    ws.update_in(cx, |ws, window, cx| {
        ws.shared.update(cx, |sh, _| sh.chats = crate::persistence::list_chats());
        ws.open_history(window, cx);
    });
    cx.run_until_parked();
    let searching = cx.update(|window, cx| ws.read(cx).ai_header.history_field.focus_handle(cx).is_focused(window));
    assert!(searching, "its search field has the keys");
    cx.simulate_keystrokes("alt-l->\u{ac}");
    cx.run_until_parked();
    assert!(editor_has_keys(&ws, cx));
    assert!(ws.read_with(cx, |ws, _| ws.ai_header.history.is_none()), "the history closed");
    // The model menu, open: closed too.
    ws.update_in(cx, |ws, window, cx| {
        ws.ai_header.models_menu = Some(gpui::point(gpui::px(300.), gpui::px(300.)));
        let f = ws.agent_field.focus_handle(cx);
        window.focus(&f, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("alt-l->\u{ac}");
    cx.run_until_parked();
    assert!(editor_has_keys(&ws, cx));
    assert!(ws.read_with(cx, |ws, _| ws.ai_header.models_menu.is_none()), "the model menu closed");
}

/// The title being renamed and the find box are the note's: ⌥L goes from
/// them too, and a layout with a sign on it types it there, whatever
/// Vim's mode in the note.
#[gpui::test]
fn alt_l_in_the_title_and_the_find_box(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "alt-l-title");
    right_panel_open(&ws, cx);
    vim_on(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.start_rename(n.a, None, window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("end alt-l->@");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.rename_field.read(cx).text().to_string()), "SYNC TEST A@", "typed in the title");
    assert_eq!(ws.read_with(cx, |ws, _| ws.renaming), Some(n.a), "still naming it");
    cx.simulate_keystrokes("alt-l->\u{ac}");
    cx.run_until_parked();
    assert_eq!(panel(&ws, cx).map(|p| p.0), Some(crate::app::PanelKeys::Subtree), "from the title");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.lib(cx).get(n.a).unwrap().title.text.clone()), "SYNC TEST A@", "the name is kept, no \u{ac} in it");
    cx.simulate_keystrokes("alt-l cmd-f alt-l->@");
    cx.run_until_parked();
    assert!(!editor_has_keys(&ws, cx) && panel(&ws, cx).is_none(), "typed in the find box");
    cx.simulate_keystrokes("alt-l->\u{ac}");
    cx.run_until_parked();
    assert_eq!(panel(&ws, cx).map(|p| p.0), Some(crate::app::PanelKeys::Subtree), "from the find box");
}

#[gpui::test]
fn alt_l_opens_the_right_panel_and_comes_back_to_the_note_open_now(cx: &mut TestAppContext) {
    let (_dir, ws, n, cx) = open(cx, "alt-l-closed");
    ws.update(cx, |ws, cx| {
        ws.subtree_open = false;
        ws.agent_open = false;
        cx.notify();
    });
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
    cx.simulate_keystrokes("alt-l");
    assert!(ws.read_with(cx, |ws, _| ws.subtree_open), "opened");
    ring_on(n.b, &ws, cx, "with the keys");
    ws.update_in(cx, |ws, window, cx| {
        ws.open(n.c, window, cx);
        ws.give_panel_keys(crate::app::PanelKeys::Subtree, window, cx);
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("alt-l");
    assert!(editor_has_keys(&ws, cx));
    assert_eq!(current(&ws, cx), Some(n.c), "the other note stays open");
}

/// Search isn't the note or the right side: ⌥L types there. And a layout
/// that has a letter or a sign on it (German: @) keeps it while typing.
#[gpui::test]
fn alt_l_types_in_search_and_where_the_layout_needs_it(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "alt-l-types");
    right_panel_open(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.simulate_keystrokes("alt-l->@");
    cx.run_until_parked();
    assert!(editor_has_keys(&ws, cx), "German: still in the note");
    assert!(note_state(&ws, cx).contains('@'), "typed: {}", note_state(&ws, cx));
    vim_on(&ws, cx);
    cx.simulate_keystrokes("alt-l->@");
    assert_eq!(panel(&ws, cx).map(|p| p.0), Some(crate::app::PanelKeys::Subtree), "Vim's Normal mode types nothing: it goes");
    cx.simulate_keystrokes("alt-l->@ cmd-k");
    cx.run_until_parked();
    cx.simulate_keystrokes("alt-l->\u{ac}");
    assert!(ws.read_with(cx, |ws, _| ws.search.open), "search stays");
    assert!(!editor_has_keys(&ws, cx) && panel(&ws, cx).is_none(), "the keys stay in it");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.search.field.read(cx).text().to_string()), "\u{ac}", "typed there");
}

/// The chat history open from the note, with more chats than it lists
/// without its search field; the chats' ids, oldest first.
fn history_searching(ws: &Entity<Workspace>, vim: bool, cx: &mut VisualTestContext) -> Vec<i64> {
    if vim {
        vim_on(ws, cx);
    }
    let ids = (0..12)
        .map(|i| {
            let title = if i == 4 { "SYNC TEST violin 2".to_string() } else { format!("SYNC TEST {i}") };
            crate::persistence::save_chat(None, &title, &[crate::agent_panel::Line::User("x".into())]).unwrap()
        })
        .collect();
    ws.update_in(cx, |ws, window, cx| {
        ws.refocus_editor(window, cx);
        ws.shared.update(cx, |sh, _| sh.chats = crate::persistence::list_chats());
        ws.open_history(window, cx);
    });
    cx.run_until_parked();
    assert!(cx.update(|window, cx| ws.read(cx).ai_header.history_field.focus_handle(cx).is_focused(window)), "its search field has the keys");
    ids
}

fn searched(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.ai_header.history_field.read(cx).text().to_string())
}

fn shown(selector: String, cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds(Box::leak(selector.into_boxed_str())).is_some()
}

/// Letters, a space and a number typed in the history's search field are
/// the field's, not the menu's jump to a row; the chat it found is lit,
/// and Return opens it. The note stays as it was.
fn typing_finds_a_chat(vim: bool, name: &str, cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, name);
    let ids = history_searching(&ws, vim, cx);
    let before = note_state(&ws, cx);
    cx.simulate_input("violin 2");
    assert_eq!(searched(&ws, cx), "violin 2", "typed in the field");
    assert!(shown(format!("ai-history-{}", ids[4]), cx), "found");
    assert!(!shown(format!("ai-history-{}", ids[0]), cx), "the others are filtered out");
    assert!(shown(format!("ai-history-{}-lit", ids[4]), cx), "and lit");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat), Some(ids[4]), "Return opens it");
    assert!(ws.read_with(cx, |ws, _| ws.ai_header.history.is_none()), "the list closed");
    assert!(field_has_keys(&ws, cx), "on to the AI field");
    assert_eq!(note_state(&ws, cx), before, "the note is untouched");
}

#[gpui::test]
fn typing_in_the_chat_search_finds_a_chat(cx: &mut TestAppContext) {
    typing_finds_a_chat(false, "chat-search-types", cx);
}

#[gpui::test]
fn typing_in_the_chat_search_finds_a_chat_with_vim_keys(cx: &mut TestAppContext) {
    typing_finds_a_chat(true, "chat-search-types-vim", cx);
}

/// ↓ and ↑ go through the rows from the search field, and what's typed
/// stays. Esc closes the list, and the note has the keys again, as it was.
fn arrows_and_escape_are_the_lists(vim: bool, name: &str, cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, name);
    let ids = history_searching(&ws, vim, cx);
    let before = note_state(&ws, cx);
    cx.simulate_input("sync");
    assert!(shown(format!("ai-history-{}-lit", ids[11]), cx), "the first it found, newest first");
    cx.simulate_keystrokes("down");
    assert!(shown(format!("ai-history-{}-lit", ids[10]), cx), "the second");
    cx.simulate_keystrokes("up");
    assert!(shown(format!("ai-history-{}-lit", ids[11]), cx), "back to the first");
    assert_eq!(searched(&ws, cx), "sync", "still typed");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |ws, _| ws.ai_header.history.is_none()), "Esc closed it");
    assert!(editor_has_keys(&ws, cx), "the note has the keys again");
    assert_eq!(note_state(&ws, cx), before, "the note is untouched");
}

#[gpui::test]
fn the_chat_search_leaves_the_arrows_and_escape_to_the_list(cx: &mut TestAppContext) {
    arrows_and_escape_are_the_lists(false, "chat-search-keys", cx);
}

#[gpui::test]
fn the_chat_search_leaves_the_arrows_and_escape_to_the_list_with_vim_keys(cx: &mut TestAppContext) {
    arrows_and_escape_are_the_lists(true, "chat-search-keys-vim", cx);
}

/// ↑ from the search field goes round to the last row, past what fits:
/// the list scrolls to it, so Return never opens a chat out of sight.
#[gpui::test]
fn the_arrows_from_the_chat_search_keep_the_lit_chat_in_view(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "chat-search-scrolls");
    let ids = history_searching(&ws, false, cx);
    let bounds = |s: String, cx: &mut VisualTestContext| cx.debug_bounds(Box::leak(s.into_boxed_str())).expect("drawn");
    let oldest = format!("ai-history-{}", ids[0]);
    let menu = bounds("ai-history-menu".into(), cx);
    assert!(bounds(oldest.clone(), cx).bottom() > menu.bottom(), "more than fits");
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert!(shown(format!("{oldest}-lit"), cx), "the last is lit");
    assert!(bounds(oldest, cx).bottom() <= menu.bottom(), "and in view");
}

/// Each change of the search lights the first chat it finds, wherever the
/// highlight was, by the arrows or under a pointer at rest; with none
/// found, nothing is lit and Return opens nothing.
#[gpui::test]
fn a_changed_chat_search_lights_its_first_chat_or_none(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "chat-search-relights");
    let ids = history_searching(&ws, false, cx);
    let lit = |cx: &mut VisualTestContext| ids.iter().copied().filter(|id| shown(format!("ai-history-{id}-lit"), cx)).collect::<Vec<_>>();
    assert!(lit(cx).is_empty(), "nothing before typing or an arrow");
    cx.simulate_input("sync");
    cx.simulate_keystrokes("down down");
    assert_eq!(lit(cx), [ids[9]]);
    cx.simulate_input(" test 1");
    assert_eq!(lit(cx), [ids[11]], "the first of 11, 10 and 1");
    cx.simulate_input("x");
    assert!(lit(cx).is_empty(), "none found, none lit");
    let chat = ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat), chat, "Return opens nothing");
    assert!(ws.read_with(cx, |ws, _| ws.ai_header.history.is_some()), "and the list stays");
    cx.simulate_keystrokes("cmd-a backspace");
    assert_eq!(lit(cx), [ids[11]], "emptied: the first of them all");
    // The pointer on the one it will find, then still.
    let at = cx.debug_bounds(Box::leak(format!("ai-history-{}", ids[4]).into_boxed_str())).expect("listed").center();
    cx.simulate_mouse_move(at, None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(lit(cx), [ids[4]], "under the pointer");
    cx.simulate_input("violin");
    cx.run_until_parked();
    assert_eq!(lit(cx), [ids[4]], "found, and still lit");
}

/// Return from the search field opens the chat lit under a pointer at rest.
#[gpui::test]
fn return_in_the_chat_search_opens_the_chat_under_the_pointer(cx: &mut TestAppContext) {
    let (_dir, ws, _, cx) = open(cx, "chat-search-pointer");
    let ids = history_searching(&ws, false, cx);
    let at = cx.debug_bounds(Box::leak(format!("ai-history-{}", ids[4]).into_boxed_str())).expect("listed").center();
    cx.simulate_mouse_move(at, None, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(shown(format!("ai-history-{}-lit", ids[4]), cx), "under the pointer");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat), Some(ids[4]));
}
