//! A note dragged onto the AI panel, from the sidebar or a tab, makes the
//! same chip as Ask About This Note; a locked note is refused; so do
//! blocks by their grip, as Ask About Selection. The box shows that a drop
//! would be taken, for files from the Finder too.

use crate::app::Workspace;
use gpui::{Bounds, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, TestAppContext, VisualTestContext, point, px};
use learning_skills_core::{Block, BlockId, BlockKind, DocId, RichText};

fn open<'a>(cx: &'a mut TestAppContext, name: &str) -> (Entity<Workspace>, DocId, &'a mut VisualTestContext, impl Sized + use<>) {
    let dir = crate::persistence::held_test_dir(&format!("ai-drop-{name}"));
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.run_until_parked();
    let id = ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| {
            let id = s.library.create_note("SYNC TEST dragged", None).unwrap();
            crate::persistence::save_changes(&mut s.library);
            id
        })
    });
    ws.update_in(cx, |ws, window, cx| {
        ws.open(id, window, cx);
        ws.agent_open = true;
        cx.notify();
    });
    cx.run_until_parked();
    (ws, id, cx, dir)
}

fn bounds(cx: &mut VisualTestContext, s: &str) -> Bounds<Pixels> {
    cx.debug_bounds(Box::leak(s.to_string().into_boxed_str())).unwrap_or_else(|| panic!("{s} isn't drawn"))
}

fn drawn(cx: &mut VisualTestContext, s: &str) -> bool {
    cx.debug_bounds(Box::leak(s.to_string().into_boxed_str())).is_some()
}

/// Press at `from`, move past the threshold, then to `to` (held).
fn lift(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    let (modifiers, held) = (Modifiers::none(), Some(MouseButton::Left));
    cx.simulate_event(MouseDownEvent { button: MouseButton::Left, position: from, modifiers, click_count: 1, first_mouse: false });
    cx.simulate_event(MouseMoveEvent { position: from + point(px(12.), px(4.)), modifiers, pressed_button: held });
    cx.run_until_parked();
    cx.simulate_event(MouseMoveEvent { position: to, modifiers, pressed_button: held });
    cx.run_until_parked();
}

fn release(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_event(MouseUpEvent { button: MouseButton::Left, position: at, modifiers: Modifiers::none(), click_count: 1 });
    cx.run_until_parked();
}

fn chips(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, _| ws.asking_about.iter().map(|a| a.uid.clone()).collect())
}

/// What the panel's field says letting go does; the box's edge goes with it.
fn says(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<&'static str> {
    let says = ws.read_with(cx, |ws, _| ws.drop_says());
    assert_eq!(drawn(cx, "agent-drop-edge"), says.is_some());
    says
}

fn uid(ws: &Entity<Workspace>, id: DocId, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.lib(cx).slug(id).unwrap().to_string())
}

fn parent(ws: &Entity<Workspace>, id: DocId, cx: &mut VisualTestContext) -> Option<DocId> {
    ws.read_with(cx, |ws, cx| ws.lib(cx).parent(id))
}

/// A sidebar row let go on the panel: its chip, as Ask About This Note
/// makes; the sign while it's over the panel; the note stays where it is
/// in the tree. A locked note: no chip, and nothing moves.
#[gpui::test]
fn a_note_row_dropped_on_the_panel_is_asked_about(cx: &mut TestAppContext) {
    let (ws, id, cx, _dir) = open(cx, "row");
    let at = bounds(cx, "agent-panel").center();
    let was = parent(&ws, id, cx);
    let row = bounds(cx, &format!("doc-row-{}", id.0)).center();
    lift(cx, row, at);
    assert_eq!(says(&ws, cx), Some("Drop to ask about this note"));
    release(cx, at);
    assert_eq!(says(&ws, cx), None);
    assert_eq!(chips(&ws, cx), [uid(&ws, id, cx)]);
    assert_eq!(parent(&ws, id, cx), was, "not a tree move");
    // Locked: refused, as Ask About This Note is.
    ws.update(cx, |ws, _| ws.asking_about.clear());
    crate::persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[id], true).unwrap());
    let row = bounds(cx, &format!("doc-row-{}", id.0)).center();
    lift(cx, row, at);
    assert_eq!(says(&ws, cx), None, "and shows no sign");
    release(cx, at);
    assert!(chips(&ws, cx).is_empty(), "a locked note is refused");
    assert_eq!(parent(&ws, id, cx), was);
}

/// A tab let go on the panel: its chip; the tab stays where it was.
#[gpui::test]
fn a_tab_dropped_on_the_panel_is_asked_about(cx: &mut TestAppContext) {
    let (ws, id, cx, _dir) = open(cx, "tab");
    let tabs = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, _| ws.tab_strip_of(ws.panes.focused).0);
    let before = tabs(&ws, cx);
    let at = bounds(cx, "agent-panel").center();
    let tab = bounds(cx, "tab-0").center();
    lift(cx, tab, at);
    assert_eq!(says(&ws, cx), Some("Drop to ask about this note"));
    release(cx, at);
    assert_eq!(chips(&ws, cx), [uid(&ws, id, cx)]);
    assert_eq!(tabs(&ws, cx), before, "the tab stays");
    assert_eq!(says(&ws, cx), None);
}

/// The note with `texts` as its blocks (each with its depth), ids 1 ….
fn write(ws: &Entity<Workspace>, texts: &[(&str, u8)], cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| {
        ed.core.doc.blocks = texts.iter().zip(1..).map(|((t, depth), i)| {
            let mut b = Block::new(BlockId(i), BlockKind::Bullet);
            b.text = RichText::plain(*t);
            b.depth = *depth;
            b
        }).collect();
        cx.notify();
    }));
    cx.run_until_parked();
}

/// Block `ix` taken by its grip and held at `to`.
fn lift_block(cx: &mut VisualTestContext, ix: usize, to: Point<Pixels>) {
    let row = bounds(cx, &format!("editor-row-{}", ix + 1)).center();
    cx.simulate_event(MouseMoveEvent { position: row, modifiers: Modifiers::none(), pressed_button: None });
    cx.run_until_parked();
    let grip = bounds(cx, &format!("block-grip-{ix}")).center();
    lift(cx, grip, to);
}

/// Files from the Finder over the panel: the sign, until they leave. The
/// next drag, of a block inside the note, doesn't bring it back.
#[gpui::test]
fn files_dragged_over_the_panel_show_where_they_land(cx: &mut TestAppContext) {
    let (ws, _id, cx, _dir) = open(cx, "files");
    write(&ws, &[("Boil the water", 0), ("Add the salt", 0), ("Wait", 0)], cx);
    let at = bounds(cx, "agent-panel").center();
    let paths = || gpui::ExternalPaths(vec![std::env::temp_dir().join("SYNC TEST none.md")].into());
    cx.simulate_event(gpui::FileDropEvent::Entered { position: at, paths: paths() });
    cx.simulate_event(gpui::FileDropEvent::Pending { position: at });
    cx.run_until_parked();
    assert_eq!(says(&ws, cx), Some("Drop to add this file"));
    cx.simulate_event(gpui::FileDropEvent::Exited);
    cx.run_until_parked();
    assert_eq!(says(&ws, cx), None, "gone once they leave");
    let inside = bounds(cx, "editor-row-3").center();
    lift_block(cx, 0, inside);
    assert!(cx.update(|_, cx| cx.has_active_drag()));
    assert_eq!(says(&ws, cx), None, "a block moved in the note isn't over the panel");
    release(cx, inside);
}

/// A picture file that leaves the window over the note takes its line along.
#[gpui::test]
fn files_that_leave_over_the_note_leave_no_line(cx: &mut TestAppContext) {
    let (ws, _id, cx, _dir) = open(cx, "note-files");
    write(&ws, &[("Boil the water", 0), ("Add the salt", 0)], cx);
    let at = bounds(cx, "editor-row-2").center();
    cx.simulate_event(gpui::FileDropEvent::Entered { position: at, paths: gpui::ExternalPaths(vec!["/none/SYNC TEST.png".into()].into()) });
    cx.simulate_event(gpui::FileDropEvent::Pending { position: at });
    cx.run_until_parked();
    assert!(drawn(cx, "drop-line"));
    cx.simulate_event(gpui::FileDropEvent::Exited);
    cx.run_until_parked();
    assert!(!drawn(cx, "drop-line"));
}

fn parts(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, _| ws.asking_about.iter().filter_map(|a| a.part.clone()).collect())
}

/// The note's blocks, and whether there's anything to undo.
fn note(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (Vec<Block>, bool) {
    ws.read_with(cx, |ws, cx| {
        let core = &ws.editor.read(cx).core;
        (core.doc.blocks.clone(), core.can_undo())
    })
}

fn keys_in_field(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    ws.update_in(cx, |ws, window, cx| gpui::Focusable::focus_handle(ws.agent_field.read(cx), cx).is_focused(window))
}

const LIST: [(&str, u8); 4] = [("Boil the water", 0), ("Add the salt", 0), ("A spoon of it", 1), ("Wait", 0)];

/// A block by its grip onto the panel: the chip Ask About Selection makes,
/// with what's under it; the keys in the field; the note as it was.
#[gpui::test]
fn a_block_dropped_on_the_panel_is_asked_about(cx: &mut TestAppContext) {
    let (ws, id, cx, _dir) = open(cx, "block");
    write(&ws, &LIST, cx);
    let before = note(&ws, cx);
    let at = bounds(cx, "agent-panel").center();
    let boxed = bounds(cx, "agent-composer");
    lift_block(cx, 0, at);
    assert_eq!(says(&ws, cx), Some("Drop to ask about this block"));
    assert_eq!(bounds(cx, "agent-composer"), boxed, "nothing moves");
    release(cx, at);
    assert_eq!((says(&ws, cx), parts(&ws, cx)), (None, vec!["Boil the water".to_string()]));
    assert_eq!(chips(&ws, cx), [uid(&ws, id, cx)]);
    assert!(keys_in_field(&ws, cx));
    // One with something under it.
    lift_block(cx, 1, at);
    assert_eq!(says(&ws, cx), Some("Drop to ask about this block"));
    release(cx, at);
    assert_eq!(parts(&ws, cx)[1], "Add the salt\nA spoon of it");
    assert!(note(&ws, cx) == before, "the blocks stay, and nothing to undo");
}

/// In the flat layout the header is in the title row: it takes a drop as
/// the panel under it does.
#[gpui::test]
fn the_flat_header_takes_a_drop(cx: &mut TestAppContext) {
    let (ws, _id, cx, _dir) = open(cx, "flat");
    crate::theme::set_layout(crate::theme::Layout::Flat);
    ws.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    write(&ws, &LIST, cx);
    let head = bounds(cx, "ai-header");
    let at = head.center() + point(px(0.), px(20.));
    lift_block(cx, 0, at);
    let said = says(&ws, cx);
    release(cx, at);
    crate::theme::set_layout(crate::theme::Layout::Floating);
    assert_eq!((said, parts(&ws, cx).len()), (Some("Drop to ask about this block"), 1), "{head:?}");
}

/// Several selected blocks by one of their grips: all of them, on one chip.
#[gpui::test]
fn selected_blocks_go_together(cx: &mut TestAppContext) {
    let (ws, _id, cx, _dir) = open(cx, "blocks");
    write(&ws, &LIST, cx);
    ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| {
        let at = |block, offset| learning_skills_core::Pos { block: BlockId(block), offset };
        ed.core.sel = Some(learning_skills_core::Sel { anchor: at(1, 2), caret: at(2, 3) });
        cx.notify();
    }));
    cx.run_until_parked();
    let before = note(&ws, cx);
    let at = bounds(cx, "agent-panel").center();
    lift_block(cx, 0, at);
    assert_eq!(says(&ws, cx), Some("Drop to ask about these blocks"));
    release(cx, at);
    assert_eq!(parts(&ws, cx), ["Boil the water\nAdd the salt\nA spoon of it"]);
    assert!(note(&ws, cx) == before);
}

/// What Ask About Selection refuses is refused, with no sign: a locked
/// note, and any while Live is on. The keys stay where they were.
#[gpui::test]
fn a_block_that_cant_be_asked_about_shows_no_sign(cx: &mut TestAppContext) {
    let (ws, id, cx, _dir) = open(cx, "refused");
    write(&ws, &LIST, cx);
    let at = bounds(cx, "agent-panel").center();
    ws.update(cx, |ws, cx| { ws.live_on = true; cx.notify() });
    cx.run_until_parked();
    let notice = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.editor.read(cx).notice_text());
    lift_block(cx, 0, at);
    assert_eq!(says(&ws, cx), None);
    release(cx, at);
    assert!(parts(&ws, cx).is_empty() && !keys_in_field(&ws, cx));
    assert_eq!(notice(&ws, cx).as_deref(), Some("Stop Live first."));
    ws.update(cx, |ws, cx| { ws.live_on = false; cx.notify() });
    crate::persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[id], true).unwrap());
    lift_block(cx, 0, at);
    assert_eq!(says(&ws, cx), None);
    release(cx, at);
    assert!(parts(&ws, cx).is_empty() && !keys_in_field(&ws, cx), "nothing of a locked note is kept");
}

/// While an answer is being written: taken for the next message, as Ask
/// About Selection is. Words typed stay, and only the edge shows.
#[gpui::test]
fn a_block_is_taken_while_an_answer_runs_and_typed_words_stay(cx: &mut TestAppContext) {
    let (ws, _id, cx, _dir) = open(cx, "running");
    write(&ws, &LIST, cx);
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.agent_streaming = true);
        ws.set_agent_text("Why this", cx);
    });
    cx.run_until_parked();
    let at = bounds(cx, "agent-panel").center();
    lift_block(cx, 0, at);
    assert!(says(&ws, cx).is_some());
    release(cx, at);
    assert_eq!(parts(&ws, cx), ["Boil the water"]);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.agent_text(cx)), "Why this");
}

/// Esc, and letting go elsewhere: no chip.
#[gpui::test]
fn a_block_let_go_elsewhere_asks_nothing(cx: &mut TestAppContext) {
    let (ws, _id, cx, _dir) = open(cx, "elsewhere");
    write(&ws, &LIST, cx);
    let before = note(&ws, cx);
    let (at, row) = (bounds(cx, "agent-panel").center(), bounds(cx, "editor-row-1").center());
    ws.update_in(cx, |ws, window, cx| window.focus(&gpui::Focusable::focus_handle(ws.editor.read(cx), cx), cx));
    lift_block(cx, 0, at);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(says(&ws, cx), None);
    release(cx, at);
    lift_block(cx, 0, at);
    lift_block_on(cx, row);
    assert_eq!(says(&ws, cx), None, "over the note again");
    release(cx, row);
    assert!(parts(&ws, cx).is_empty() && note(&ws, cx) == before);
}

/// Still held, on to `to`.
fn lift_block_on(cx: &mut VisualTestContext, to: Point<Pixels>) {
    cx.simulate_event(MouseMoveEvent { position: to, modifiers: Modifiers::none(), pressed_button: Some(MouseButton::Left) });
    cx.run_until_parked();
}
