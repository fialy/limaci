//! The AI's edit reaches every view of its note: the other pane, a pane
//! that isn't focused, another window. A view left with the old text
//! would save it over the AI's words at the next key. Through the real
//! `route_call` and the editor's own save, the database read on a
//! connection of its own. Made-up notes in temporary folders only.

use crate::app::Workspace;
use crate::editor::Editor;
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::format::markdown::from_markdown;
use learning_skills_core::{DocId, Pos, Sel};
use serde_json::json;

const AI: &str = "SYNC TEST the AI's line";

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    crate::ai_journal::journal().entries.clear();
    crate::ai_journal::as_at_launch();
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.run_until_parked();
    (ws, cx)
}

fn note(ws: &Entity<Workspace>, cx: &mut VisualTestContext, title: &str, md: &str) -> DocId {
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |sh, _| {
            let id = sh.library.create_note(title, None).unwrap();
            sh.library.get_mut(id).unwrap().blocks = from_markdown(md);
            crate::persistence::save_changes(&mut sh.library);
            id
        })
    })
}

/// `x` in the left pane, `front` focused on the right; the left editor.
fn two_panes(ws: &Entity<Workspace>, cx: &mut VisualTestContext, x: DocId, front: DocId) -> Entity<Editor> {
    ws.update_in(cx, |ws, window, cx| {
        ws.open(x, window, cx);
        ws.open_to_the_right(front, window, cx);
    });
    cx.run_until_parked();
    ws.read_with(cx, |ws, _| {
        assert_eq!((ws.current, ws.panes.parked[&0].current), (Some(front), Some(x)));
        ws.panes.parked[&0].editor.clone()
    })
}

/// The AI's call, through the bridge, in window `ws` (made the one in
/// front first).
fn ai(ws: &Entity<Workspace>, cx: &mut VisualTestContext, tool: &str, args: serde_json::Value) {
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let (reply, got) = std::sync::mpsc::channel();
    let tool = tool.to_string();
    let me = ws.entity_id();
    TestAppContext::update(cx, |cx| {
        let front = crate::mcp_bridge::call_window(cx).and_then(|h| h.entity(cx).ok()).map(|e| e.entity_id());
        assert_eq!(front, Some(me), "the call goes to this window");
        crate::mcp_bridge::route_call(crate::mcp_bridge::Call::new(tool, args, reply), cx)
    });
    cx.run_until_parked();
    let r = got.recv().unwrap();
    assert!(r.is_ok(), "{r:?}");
}

fn append(ws: &Entity<Workspace>, cx: &mut VisualTestContext, to: DocId) {
    ai(ws, cx, "append_to_note", json!({ "id_or_slug": to.0.to_string(), "markdown": AI }));
}

/// The note's paragraphs in the database, on a connection of its own.
fn stored(id: DocId) -> Vec<String> {
    let conn = learning_skills_store::open_at(&crate::persistence::db_path()).unwrap();
    learning_skills_store::read_doc_blocks(&conn, id.0 as i64).unwrap().into_iter().map(|b| b.text.text).collect()
}

fn shown(ed: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<String> {
    ed.read_with(cx, |ed, _| ed.core.doc.blocks.iter().map(|b| b.text.text.clone()).collect())
}

/// `text` put at the end of the editor's first paragraph, not yet told
/// to anyone (so not yet saved).
fn put(ed: &Entity<Editor>, cx: &mut VisualTestContext, text: &str) {
    ed.update(cx, |ed, _| {
        let b = &ed.core.doc.blocks[0];
        ed.core.sel = Some(Sel::caret(Pos { block: b.id, offset: b.text.text.len() }));
        ed.core.insert(text);
    });
}

/// `text` typed at the end of the editor's first paragraph, and saved as
/// typing is (the editor's notify).
fn type_in(ed: &Entity<Editor>, cx: &mut VisualTestContext, text: &str) {
    put(ed, cx, text);
    ed.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
}

/// (A) The note in both panes of one window: the pane not focused shows
/// the AI's line, and a key typed there keeps it.
#[gpui::test]
fn the_ais_edit_shows_in_the_same_notes_other_pane_and_a_key_there_keeps_it(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-views-same");
    let (ws, cx) = open(cx);
    let x = note(&ws, cx, "SYNC TEST x", "An older line.\n");
    let left = two_panes(&ws, cx, x, x);
    let right = ws.read_with(cx, |ws, _| ws.editor.clone());
    append(&ws, cx, x);
    assert_eq!(shown(&right, cx), ["An older line.", AI]);
    assert_eq!(shown(&left, cx), ["An older line.", AI], "the pane not focused shows it too");
    type_in(&left, cx, "Z");
    assert_eq!(stored(x), ["An older line.Z", AI], "the AI's line and the key are both saved");
    assert_eq!(shown(&left, cx), ["An older line.Z", AI]);
    assert_eq!(shown(&right, cx), ["An older line.Z", AI], "and the focused pane keeps both");
}

/// (B) The note only in the pane that isn't focused. Its caret stays
/// where it was.
#[gpui::test]
fn the_ais_edit_shows_in_a_pane_that_is_not_focused_and_a_key_there_keeps_it(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-views-pane");
    let (ws, cx) = open(cx);
    let x = note(&ws, cx, "SYNC TEST x", "An older line.\n\nA second line.\n");
    let y = note(&ws, cx, "SYNC TEST y", "In front.\n");
    let left = two_panes(&ws, cx, x, y);
    let caret = left.update(cx, |ed, _| {
        let caret = Sel::caret(Pos { block: ed.core.doc.blocks[1].id, offset: 4 });
        ed.core.sel = Some(caret);
        caret
    });
    append(&ws, cx, x);
    assert_eq!(shown(&left, cx), ["An older line.", "A second line.", AI], "the pane not focused shows it");
    assert_eq!(left.read_with(cx, |ed, _| ed.core.sel), Some(caret), "its caret is where it was");
    type_in(&left, cx, "Z");
    assert_eq!(stored(x), ["An older line.Z", "A second line.", AI], "the AI's line and the key are both saved");
    // ⌘Z there takes the key back, then the AI's line: one step each.
    left.update(cx, |ed, cx| {
        assert!(ed.core.undo() && ed.core.undo());
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(stored(x), ["An older line.", "A second line."]);
}

/// (C) The note in a second window.
#[gpui::test]
fn the_ais_edit_shows_in_a_second_window_and_a_key_there_keeps_it(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-views-window");
    let mut second = cx.clone();
    let (a, acx) = open(cx);
    let x = note(&a, acx, "SYNC TEST x", "An older line.\n");
    let y = note(&a, acx, "SYNC TEST y", "In front.\n");
    // X in both panes of the second window; Y in the first, where the
    // AI's call goes.
    let (b, bcx) = second.add_window_view(|window, cx| Workspace::new_window_in(Some(x), window, cx));
    bcx.run_until_parked();
    let b_left = two_panes(&b, bcx, x, x);
    let b_right = b.read_with(bcx, |ws, _| ws.editor.clone());
    a.update_in(acx, |ws, window, cx| ws.open(y, window, cx));
    acx.run_until_parked();
    append(&a, acx, x);
    bcx.run_until_parked();
    assert_eq!(shown(&b_right, bcx), ["An older line.", AI], "the second window shows it");
    assert_eq!(shown(&b_left, bcx), ["An older line.", AI], "in its pane that isn't focused too");
    type_in(&b_right, bcx, "Z");
    acx.run_until_parked();
    assert_eq!(stored(x), ["An older line.Z", AI], "the AI's line and the key are both saved");
    assert_eq!(shown(&b_left, bcx), ["An older line.Z", AI]);
    // The note open in the window the call went to, and in the other.
    a.update_in(acx, |ws, window, cx| ws.open(x, window, cx));
    acx.run_until_parked();
    ai(&a, acx, "append_to_note", json!({ "id_or_slug": x.0.to_string(), "markdown": "A second one." }));
    bcx.run_until_parked();
    assert_eq!(shown(&b_right, bcx), ["An older line.Z", AI, "A second one."]);
    type_in(&b_right, bcx, "Y");
    acx.run_until_parked();
    assert_eq!(stored(x), ["An older line.ZY", AI, "A second one."]);
    assert_eq!(shown(&a.read_with(acx, |ws, _| ws.editor.clone()), acx), ["An older line.ZY", AI, "A second one."]);
}

/// The AI's edit undone (the activity list's Undo) while its note is in
/// a pane that isn't focused, and in a second window: both show the note
/// without it, and a key typed there doesn't bring it back.
#[gpui::test]
fn an_ai_edit_undone_leaves_every_view_and_a_key_there_does_not_bring_it_back(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-views-undo");
    let mut second = cx.clone();
    let (a, acx) = open(cx);
    let x = note(&a, acx, "SYNC TEST x", "An older line.\n");
    let y = note(&a, acx, "SYNC TEST y", "In front.\n");
    let left = two_panes(&a, acx, x, y);
    let (b, bcx) = second.add_window_view(|window, cx| Workspace::new_window_in(Some(x), window, cx));
    bcx.run_until_parked();
    let there = b.read_with(bcx, |ws, _| ws.editor.clone());
    append(&a, acx, x);
    bcx.run_until_parked();
    assert_eq!(stored(x), ["An older line.", AI]);
    assert_eq!((shown(&left, acx), shown(&there, bcx)), (stored(x), stored(x)), "both show the AI's line");
    let id = crate::ai_journal::journal().entries.last().unwrap().id;
    assert!(a.update(acx, |ws, cx| ws.undo_ai_entry(id, cx)).is_some());
    acx.run_until_parked();
    bcx.run_until_parked();
    assert_eq!(stored(x), ["An older line."]);
    assert_eq!(shown(&left, acx), ["An older line."], "the pane not focused shows it undone");
    assert_eq!(shown(&there, bcx), ["An older line."], "the second window too");
    type_in(&left, acx, "Z");
    bcx.run_until_parked();
    assert_eq!(stored(x), ["An older line.Z"], "the undone line isn't back");
    type_in(&there, bcx, "Y");
    acx.run_until_parked();
    assert_eq!(stored(x), ["An older line.ZY"]);
}

/// A view with typing of its own not yet saved when the AI's call comes
/// (a pane that isn't focused; a second window): what was typed is saved
/// first, as the focused pane's is, then the call; both are kept.
#[gpui::test]
fn typing_not_yet_saved_in_another_view_is_saved_before_the_ais_edit_and_both_are_kept(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-views-unsaved");
    let mut second = cx.clone();
    let (a, acx) = open(cx);
    let x = note(&a, acx, "SYNC TEST x", "An older line.\n");
    let w = note(&a, acx, "SYNC TEST w", "Another older line.\n");
    let y = note(&a, acx, "SYNC TEST y", "In front.\n");
    let left = two_panes(&a, acx, x, y);
    let (b, bcx) = second.add_window_view(|window, cx| Workspace::new_window_in(Some(w), window, cx));
    bcx.run_until_parked();
    let there = b.read_with(bcx, |ws, _| ws.editor.clone());
    // Typed, and no save yet.
    put(&left, acx, " mine");
    put(&there, bcx, " mine too");
    assert_eq!((stored(x), stored(w)), (vec!["An older line.".to_string()], vec!["Another older line.".to_string()]));
    append(&a, acx, x);
    append(&a, acx, w);
    bcx.run_until_parked();
    assert_eq!(stored(x), ["An older line. mine", AI], "what was typed and the AI's line");
    assert_eq!(shown(&left, acx), ["An older line. mine", AI]);
    assert_eq!(stored(w), ["Another older line. mine too", AI], "the same in a second window");
    assert_eq!(shown(&there, bcx), ["Another older line. mine too", AI]);
    type_in(&left, acx, "Z");
    type_in(&there, bcx, "Z");
    acx.run_until_parked();
    assert_eq!(stored(x), ["An older line. mineZ", AI]);
    assert_eq!(stored(w), ["Another older line. mine tooZ", AI]);
}

/// `write_note` (the whole body) on a note in a pane that isn't focused.
#[gpui::test]
fn a_note_the_ai_wrote_whole_shows_in_a_pane_that_is_not_focused(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-views-write");
    let (ws, cx) = open(cx);
    let x = note(&ws, cx, "SYNC TEST x", "An older line.\n\nAnother.\n");
    let y = note(&ws, cx, "SYNC TEST y", "In front.\n");
    let left = two_panes(&ws, cx, x, y);
    ai(&ws, cx, "write_note", json!({ "id_or_slug": x.0.to_string(), "markdown": format!("{AI}\n\nAnd one more.") }));
    assert_eq!(shown(&left, cx), [AI, "And one more."], "the pane not focused shows the new body");
    type_in(&left, cx, "Z");
    assert_eq!(stored(x), [format!("{AI}Z"), "And one more.".to_string()], "the new body and the key are saved");
}

/// `run_command`'s rename of a note in a pane that isn't focused: the
/// pane has the new title, and a key typed there keeps it.
#[gpui::test]
fn a_note_the_ai_renamed_keeps_its_new_title_in_a_pane_that_is_not_focused(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("ai-views-rename");
    let (ws, cx) = open(cx);
    let x = note(&ws, cx, "SYNC TEST x", "An older line.\n");
    let y = note(&ws, cx, "SYNC TEST y", "In front.\n");
    let left = two_panes(&ws, cx, x, y);
    ai(&ws, cx, "run_command", json!({ "id": "note.rename", "args": { "note": x.0.to_string(), "title": "SYNC TEST renamed" } }));
    assert_eq!(left.read_with(cx, |ed, _| ed.core.doc.title.text.clone()), "SYNC TEST renamed", "the pane not focused has the new title");
    type_in(&left, cx, "Z");
    assert_eq!(stored(x), ["An older line.Z"]);
    assert_eq!(crate::persistence::load().unwrap().get(x).unwrap().title.text, "SYNC TEST renamed", "the new title is still the saved one");
}

/// The whole note selected and replaced with nothing: it asks first, as a
/// delete does, and without a yes nothing changes. A word replaced goes
/// ahead (`emptying`).
#[gpui::test]
fn replacing_the_whole_selection_with_nothing_asks_first(cx: &mut TestAppContext) {
    // (It holds the app's one question too, `ai_ask::tests::turn`.)
    let _g = crate::persistence::held_test_dir("ai-views-empties");
    let (ws, cx) = open(cx);
    let x = note(&ws, cx, "SYNC TEST x", "The first line of it.\n\nThe second line of it.\n");
    ws.update_in(cx, |ws, window, cx| ws.open(x, window, cx));
    cx.run_until_parked();
    let select = |cx: &mut VisualTestContext, to_block: usize, to: usize| {
        ws.update(cx, |ws, cx| {
            ws.editor.update(cx, |ed, _| {
                let b = &ed.core.doc.blocks;
                ed.core.sel = Some(Sel { anchor: Pos { block: b[0].id, offset: 0 }, caret: Pos { block: b[to_block].id, offset: to } });
            })
        })
    };
    select(cx, 0, 3);
    ai(&ws, cx, "run_command", json!({ "id": "edit.replace_selection", "args": { "markdown": "Its" } }));
    assert_eq!(stored(x)[0], "Its first line of it.");
    // Markdown that no text comes from isn't taken as nothing.
    select(cx, 0, 3);
    let (reply, got) = std::sync::mpsc::channel();
    let args = json!({ "id": "edit.replace_selection", "args": { "markdown": "&nbsp;" } });
    TestAppContext::update(cx, |cx| crate::mcp_bridge::route_call(crate::mcp_bridge::Call::new("run_command".to_string(), args, reply), cx));
    cx.run_until_parked();
    assert_eq!(got.recv().unwrap().unwrap_err(), crate::mcp::NOTHING_IN_IT);
    assert_eq!(stored(x)[0], "Its first line of it.");
    let end = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks[1].text.text.len());
    select(cx, 1, end);
    let (reply, got) = std::sync::mpsc::channel();
    let args = json!({ "id": "edit.replace_selection", "args": { "markdown": "" } });
    TestAppContext::update(cx, |cx| crate::mcp_bridge::route_call(crate::mcp_bridge::Call::new("run_command".to_string(), args.clone(), reply), cx));
    cx.run_until_parked();
    let (id, q, _) = crate::ai_ask::question().expect("it asks");
    assert_eq!(q, "Let the assistant empty \u{201C}SYNC TEST x\u{201D}?");
    assert_eq!(stored(x).len(), 2, "nothing changed while it asks");
    crate::ai_ask::time_out(id);
    assert_eq!(got.recv().unwrap().unwrap()[0]["text"], crate::ai_ask::NO_ANSWER);
    assert_eq!(stored(x), ["Its first line of it.", "The second line of it."]);

    // Asked again, another note opened, then a yes: it was for the first.
    let (reply, got) = std::sync::mpsc::channel();
    TestAppContext::update(cx, |cx| crate::mcp_bridge::route_call(crate::mcp_bridge::Call::new("run_command".to_string(), args, reply), cx));
    let (id, ..) = crate::ai_ask::question().expect("it asks");
    let y = note(&ws, cx, "SYNC TEST y", "Another line.\n\nAnd one more.\n");
    ws.update_in(cx, |ws, window, cx| ws.open(y, window, cx));
    cx.run_until_parked();
    let end = ws.read_with(cx, |ws, cx| ws.editor.read(cx).core.doc.blocks[1].text.text.len());
    select(cx, 1, end);
    ws.update_in(cx, |ws, window, cx| {
        use crate::ai_ask::AskHost;
        crate::ai_ask::settle(id, crate::ai_ask::Answer::Yes, |tool, args| ws.apply_answered(tool, args, window, cx))
    });
    cx.run_until_parked();
    assert!(got.recv().unwrap().unwrap_err().contains("Another note is open"));
    assert_eq!((stored(x).len(), stored(y).len()), (2, 2), "neither changed");
}
