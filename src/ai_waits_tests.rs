//! The AI's commands wait while he types (`ai_waits`).

use super::{AT_MOST, QUIET, take};
use crate::app::Workspace;
use crate::mcp_bridge::Call;
use crate::persistence;
use gpui::{Entity, Focusable, TestAppContext, VisualTestContext};
use learning_skills_core::DocId;
use serde_json::{Value, json};
use std::sync::mpsc::Receiver;
use std::time::Duration;

type Answer = Receiver<Result<Vec<Value>, String>>;

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    persistence::write_meta(crate::update_check::CHECKED_KEY, &persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| ws.refocus_editor(window, cx));
    cx.run_until_parked();
    (ws, cx)
}

fn two(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (DocId, DocId) {
    ws.read_with(cx, |ws, cx| {
        let lib = ws.lib(cx);
        let first = ws.current.unwrap();
        (first, lib.roots().iter().chain(lib.children(first)).copied().find(|&d| d != first).unwrap())
    })
}

fn typed(cx: &mut VisualTestContext, t: &str) {
    cx.simulate_input(t);
    cx.run_until_parked();
}

fn after(cx: &mut VisualTestContext, d: Duration) {
    cx.executor().advance_clock(d);
    cx.run_until_parked();
}

fn send(cx: &mut VisualTestContext, tool: &str, args: Value, turn: Option<u64>) -> Answer {
    let (reply, answer) = std::sync::mpsc::channel();
    let call = Call { turn, ..Call::new(tool, args, reply) };
    TestAppContext::update(cx, |cx| take(call, cx));
    cx.run_until_parked();
    answer
}

fn command(cx: &mut VisualTestContext, id: &str, args: Value) -> Answer {
    send(cx, "run_command", json!({ "id": id, "args": args }), None)
}

fn said(a: &Answer) -> String {
    let parts = a.try_recv().expect("an answer").expect("never an error");
    parts[0]["text"].as_str().unwrap().to_string()
}

fn current(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<DocId> {
    ws.read_with(cx, |ws, _| ws.current)
}

fn note_text(ws: &Entity<Workspace>, cx: &mut VisualTestContext, id: DocId) -> String {
    ws.update(cx, |ws, cx| ws.save_current(cx));
    ws.read_with(cx, |ws, cx| format!("{:?}", ws.lib(cx).get(id).unwrap().blocks))
}

fn title(ws: &Entity<Workspace>, cx: &mut VisualTestContext, id: DocId) -> String {
    ws.read_with(cx, |ws, cx| ws.lib(cx).get(id).unwrap().title.text.clone())
}

/// Two halves of a word around the command: both are where he typed, and
/// the note opens once he has paused.
#[gpui::test]
fn it_waits_for_words_in_a_note(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("ai-waits-note");
    let (ws, cx) = open(cx);
    let (a, b) = two(&ws, cx);
    typed(cx, "zeb");
    let answer = command(cx, "note.open", json!({ "note": b.0.to_string() }));
    after(cx, QUIET / 2);
    typed(cx, "ra");
    after(cx, QUIET * 3 / 4);
    assert!(answer.try_recv().is_err(), "still waiting");
    assert_eq!(current(&ws, cx), Some(a));
    after(cx, QUIET);
    assert!(said(&answer).starts_with("Opened"));
    assert_eq!(current(&ws, cx), Some(b));
    assert!(note_text(&ws, cx, a).contains("zebra"));
}

#[gpui::test]
fn it_waits_for_a_title(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("ai-waits-title");
    let (ws, cx) = open(cx);
    let (_, b) = two(&ws, cx);
    cx.simulate_keystrokes("cmd-n");
    cx.run_until_parked();
    typed(cx, "Groc");
    let mine = current(&ws, cx).unwrap();
    let answer = command(cx, "note.open", json!({ "note": b.0.to_string() }));
    typed(cx, "eries");
    assert_eq!(current(&ws, cx), Some(mine));
    after(cx, QUIET * 2);
    said(&answer);
    assert_eq!(current(&ws, cx), Some(b));
    assert_eq!(title(&ws, cx, mine), "Groceries");
}

#[gpui::test]
fn it_waits_for_the_ai_field(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("ai-waits-field");
    let (ws, cx) = open(cx);
    let (a, _) = two(&ws, cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.agent_open = true;
        let field = ws.agent_field.focus_handle(cx);
        window.focus(&field, cx);
    });
    cx.run_until_parked();
    typed(cx, "and th");
    let answer = command(cx, "tab.new", json!({}));
    typed(cx, "en");
    assert_eq!(current(&ws, cx), Some(a));
    after(cx, QUIET * 2);
    said(&answer);
    ws.update_in(cx, |ws, window, cx| {
        assert!(ws.on_new_tab());
        assert!(ws.agent_field.focus_handle(cx).is_focused(window));
        assert_eq!(ws.agent_field.read(cx).text(), "and then");
    });
}

/// The AI hides its panel while he types in its field: once he pauses,
/// and not at all if he types on for ten seconds.
#[gpui::test]
fn its_panel_stays_while_he_types_in_it(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("ai-waits-panel");
    let (ws, cx) = open(cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.agent_open = true;
        let field = ws.agent_field.focus_handle(cx);
        window.focus(&field, cx);
    });
    cx.run_until_parked();
    typed(cx, "z");
    let answer = command(cx, "panel.agent", json!({}));
    for _ in 0..(AT_MOST.as_millis() / (QUIET / 2).as_millis()) + 1 {
        after(cx, QUIET / 2);
        typed(cx, "z");
    }
    assert!(said(&answer).starts_with("Not done"));
    let answer = command(cx, "panel.agent", json!({}));
    typed(cx, "y");
    ws.read_with(cx, |ws, cx| assert!(ws.agent_open && ws.agent_field.read(cx).text().ends_with("zzy")));
    after(cx, QUIET * 2);
    said(&answer);
    assert!(!ws.read_with(cx, |ws, _| ws.agent_open));
}

/// With Vim keys: the rest of what he types runs in his own note, and
/// not as commands in the one the AI opens.
#[gpui::test]
fn it_waits_for_vim_keys(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("ai-waits-vim");
    let (ws, cx) = open(cx);
    let (a, b) = two(&ws, cx);
    ws.update(cx, |ws, cx| ws.editor.update(cx, |ed, cx| ed.set_vim(true, false, cx)));
    let before = note_text(&ws, cx, b);
    cx.simulate_keystrokes("i");
    typed(cx, "ze");
    let answer = command(cx, "note.open", json!({ "note": b.0.to_string() }));
    typed(cx, "bra");
    cx.simulate_keystrokes("escape");
    after(cx, QUIET / 2);
    // Half a command counts as typing too.
    cx.simulate_keystrokes("d");
    after(cx, QUIET * 3 / 4);
    assert_eq!(current(&ws, cx), Some(a));
    cx.simulate_keystrokes("escape");
    after(cx, QUIET * 2);
    said(&answer);
    assert_eq!(current(&ws, cx), Some(b));
    assert!(note_text(&ws, cx, a).contains("zebra"));
    assert_eq!(note_text(&ws, cx, b), before);
}

#[gpui::test]
fn it_waits_to_close_a_split(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("ai-waits-split");
    let (ws, cx) = open(cx);
    let (a, b) = two(&ws, cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.split_with(b, crate::app::panes::Side::Right, window, cx);
        ws.refocus_editor(window, cx);
    });
    cx.run_until_parked();
    typed(cx, "zeb");
    let answer = command(cx, "tab.close", json!({}));
    typed(cx, "ra");
    assert_eq!(ws.read_with(cx, |ws, _| (ws.current, ws.panes.count())), (Some(b), 2));
    after(cx, QUIET * 2);
    said(&answer);
    assert_eq!(ws.read_with(cx, |ws, _| (ws.current, ws.panes.count())), (Some(a), 1));
    assert!(note_text(&ws, cx, b).contains("zebra"));
}

/// He types on for ten seconds: a note opens in a tab behind, and the
/// rest leaves everything where it is. An edit "where he is" that was
/// sent for the note behind doesn't go into his.
#[gpui::test]
fn after_ten_seconds_his_place_stays(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("ai-waits-long");
    let (ws, cx) = open(cx);
    let (a, b) = two(&ws, cx);
    typed(cx, "z");
    let opened = command(cx, "note.open", json!({ "note": b.0.to_string() }));
    let made = command(cx, "note.new", json!({}));
    let edit = command(cx, "edit.insert_at_cursor", json!({ "markdown": "for the other note" }));
    let closed = command(cx, "tab.close", json!({}));
    let step = QUIET / 2;
    for _ in 0..(AT_MOST.as_millis() / step.as_millis()) - 1 {
        after(cx, step);
        typed(cx, "z");
    }
    assert!(opened.try_recv().is_err() && made.try_recv().is_err(), "not before ten seconds");
    let count = ws.read_with(cx, |ws, cx| ws.lib(cx).len());
    after(cx, step);
    typed(cx, "z");
    after(cx, step);
    assert!(said(&opened).contains("in a tab behind"));
    assert!(said(&made).contains("in a tab behind"));
    assert!(said(&edit).starts_with("Not done"));
    assert!(said(&closed).starts_with("Not done"));
    assert_eq!(current(&ws, cx), Some(a));
    ws.update_in(cx, |ws, window, cx| {
        assert!(ws.tabs.index_of(b).is_some(), "the note has its tab");
        assert_eq!(ws.lib(cx).len(), count + 1);
        assert!(ws.editor.focus_handle(cx).is_focused(window));
    });
    typed(cx, "y");
    let text = note_text(&ws, cx, a);
    assert!(text.contains("zzzzy") && !text.contains("for the other note"), "{text}");
}

/// As above, one call at a time, as an AI makes them: what it writes
/// "where you are" after its note opened behind isn't written in his, till
/// it opens one in front.
#[gpui::test]
fn an_edit_after_a_note_behind_stays_out_of_his(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("ai-waits-then-edit");
    let (ws, cx) = open(cx);
    let (a, b) = two(&ws, cx);
    typed(cx, "z");
    let opened = command(cx, "note.open", json!({ "note": b.0.to_string() }));
    for _ in 0..(AT_MOST.as_millis() / (QUIET / 2).as_millis()) + 1 {
        after(cx, QUIET / 2);
        typed(cx, "z");
    }
    assert!(said(&opened).contains("in a tab behind"));
    let insert = |cx: &mut VisualTestContext| command(cx, "edit.insert_at_cursor", json!({ "markdown": "for the other note" }));
    after(cx, QUIET * 2);
    assert!(said(&insert(cx)).starts_with("Not done"));
    assert!(!note_text(&ws, cx, a).contains("for the other note"));
    said(&command(cx, "note.open", json!({ "note": b.0.to_string() })));
    assert!(!said(&insert(cx)).starts_with("Not done"));
    assert!(note_text(&ws, cx, b).contains("for the other note"));
    assert!(!note_text(&ws, cx, a).contains("for the other note"));
}

/// The AI deletes the note he types in, or one it's under: not before he
/// pauses, and not at all if he types on for ten seconds.
#[gpui::test]
fn the_note_he_writes_in_isnt_deleted_under_him(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("ai-waits-delete");
    let (ws, cx) = open(cx);
    let (a, b) = two(&ws, cx);
    let child = ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.create_note("SYNC TEST under", Some(b)).unwrap()));
    ws.update_in(cx, |ws, window, cx| {
        ws.open(child, window, cx);
        ws.refocus_editor(window, cx);
    });
    cx.run_until_parked();
    let delete = |cx: &mut VisualTestContext, id: DocId| send(cx, "delete_note", json!({ "id_or_slug": id.0.to_string(), "recursive": true }), None);
    for id in [child, b] {
        typed(cx, "z");
        let answer = delete(cx, id);
        for _ in 0..(AT_MOST.as_millis() / (QUIET / 2).as_millis()) + 1 {
            after(cx, QUIET / 2);
            typed(cx, "z");
        }
        assert!(said(&answer).starts_with("Not deleted"));
        assert_eq!(current(&ws, cx), Some(child));
    }
    // The open one, once he pauses.
    typed(cx, "z");
    let answer = delete(cx, child);
    assert!(cx.update(|_, cx| cx.global::<super::Typing>().waiting.len() == 1));
    after(cx, QUIET * 2);
    assert!(cx.update(|_, cx| cx.global::<super::Typing>().waiting.is_empty()));
    // Done, or its question is open.
    assert!(!matches!(answer.try_recv(), Ok(Err(_))));
    // Another note, while he types: at once (done, or refused as that question is open).
    typed(cx, "z");
    let other = ws.update(cx, |ws, cx| ws.shared.update(cx, |sh, _| sh.library.create_note("SYNC TEST other", None).unwrap()));
    let _answer = delete(cx, other);
    assert!(cx.update(|_, cx| cx.global::<super::Typing>().waiting.is_empty()));
    assert!(ws.read_with(cx, |ws, cx| ws.lib(cx).contains(a)));
}

/// Stop while one waits: it's never done, and its caller hears so at once.
#[gpui::test]
fn stop_ends_a_waiting_command(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("ai-waits-stop");
    let (ws, cx) = open(cx);
    let (a, b) = two(&ws, cx);
    const TURN: u64 = 9_441_207;
    typed(cx, "z");
    let answer = send(cx, "run_command", json!({ "id": "note.open", "args": { "note": b.0.to_string() } }), Some(TURN));
    crate::mcp_bridge::stop_turn(TURN);
    after(cx, QUIET / 10);
    assert!(answer.try_recv().expect("an answer").is_err(), "stopped");
    after(cx, AT_MOST * 2);
    assert_eq!(current(&ws, cx), Some(a));
    crate::mcp_bridge::forget_stopped(TURN);
}

/// A change by a note's id, and one that moves nothing, don't wait; nor
/// does any while nobody types.
#[gpui::test]
fn the_rest_does_not_wait(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("ai-waits-rest");
    let (ws, cx) = open(cx);
    let (_, b) = two(&ws, cx);
    typed(cx, "z");
    let context = send(cx, "get_context", json!({}), None);
    said(&context);
    said(&command(cx, "note.rename", json!({ "note": b.0.to_string(), "title": "SYNC TEST named" })));
    after(cx, QUIET * 2);
    said(&command(cx, "note.open", json!({ "note": b.0.to_string() })));
    assert_eq!(current(&ws, cx), Some(b));
}

/// The title's field is open, nothing typed in it, when the AI renames
/// the note: the new name stays, whichever way the field closes.
#[gpui::test]
fn an_untouched_title_never_takes_a_new_name_back(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("ai-waits-old-title");
    let (ws, cx) = open(cx);
    let (a, _) = two(&ws, cx);
    for (name, leave) in [("SYNC TEST one", true), ("SYNC TEST two", false)] {
        ws.update_in(cx, |ws, window, cx| {
            ws.open(a, window, cx);
            ws.start_rename(a, None, window, cx);
        });
        cx.run_until_parked();
        said(&command(cx, "note.rename", json!({ "note": a.0.to_string(), "title": name })));
        ws.update_in(cx, |ws, window, cx| if leave { _ = ws.create_doc(None, window, cx) } else { ws.commit_rename(window, cx) });
        cx.run_until_parked();
        assert_eq!(title(&ws, cx, a), name);
    }
}

/// The same for a note made on the new tab page, once it has its name.
#[gpui::test]
fn nor_for_a_note_made_on_a_new_tab(cx: &mut TestAppContext) {
    let _dir = persistence::held_test_dir("ai-waits-old-new-tab");
    let (ws, cx) = open(cx);
    cx.simulate_keystrokes("cmd-t");
    cx.run_until_parked();
    typed(cx, "Groceries");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let mine = current(&ws, cx).expect("the note");
    assert_eq!(title(&ws, cx, mine), "Groceries");
    ws.update_in(cx, |ws, window, cx| ws.start_rename(mine, None, window, cx));
    cx.run_until_parked();
    said(&command(cx, "note.rename", json!({ "note": mine.0.to_string(), "title": "SYNC TEST new" })));
    ws.update_in(cx, |ws, window, cx| ws.commit_rename(window, cx));
    cx.run_until_parked();
    assert_eq!(title(&ws, cx, mine), "SYNC TEST new");
}
