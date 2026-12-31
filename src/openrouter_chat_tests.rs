//! OpenRouter in a whole `Workspace` on a temporary library, its turns
//! faked (`Chat::fake_openrouter`): what each turn would send is kept in
//! `openrouter_sent`, and nothing is sent anywhere.

use crate::agent_panel::Line;
use crate::app::{Provider, Workspace};
use crate::openrouter::{Event, Spent};
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::DocId;
use learning_skills_core::format::markdown::from_markdown;
use serde_json::{Value, json};

fn guard(name: &str) -> impl Sized {
    crate::persistence::held_test_dir(&format!("openrouter-{name}"))
}

/// A window with "SYNC TEST open" open and "SYNC TEST other" beside it,
/// OpenRouter chosen.
fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, DocId, DocId, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.run_until_parked();
    let one = note(&ws, "SYNC TEST open", "the open body", cx);
    let other = note(&ws, "SYNC TEST other", "the other body", cx);
    ws.update_in(cx, |ws, window, cx| {
        ws.open(one, window, cx);
        ws.agent_open = true;
        ws.chat.update(cx, |c, _| c.provider = Provider::OpenRouter);
    });
    cx.run_until_parked();
    (ws, one, other, cx)
}

fn note(ws: &Entity<Workspace>, title: &str, body: &str, cx: &mut VisualTestContext) -> DocId {
    let id = ws.update(cx, |ws, cx| ws.shared.update(cx, |s, _| s.library.create_note(title, None).unwrap()));
    ws.update(cx, |ws, cx| {
        ws.shared.update(cx, |s, _| {
            s.library.get_mut(id).unwrap().blocks = from_markdown(body);
            crate::persistence::save_changes(&mut s.library)
        })
    });
    id
}

/// Sends `text` with `events` as OpenRouter's turn; what was sent.
fn send(ws: &Entity<Workspace>, text: &str, events: Vec<Event>, cx: &mut VisualTestContext) -> Vec<Value> {
    let (tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_openrouter.push_back(rx));
        ws.set_agent_text(text, cx);
        ws.send_agent_message(window, cx);
    });
    for e in events {
        tx.send_blocking(e).unwrap();
    }
    cx.run_until_parked();
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).openrouter_sent.last().cloned().unwrap_or_default())
}

fn answer(text: &str, cost: Option<f64>) -> Vec<Event> {
    vec![Event::Text(text.into()), Event::Done(Spent { model: "DeepSeek V4.1 Flash 1214".into(), cost, tokens_in: 120, tokens_out: 30, ..Default::default() })]
}

fn body_of(sent: &[Value]) -> String {
    serde_json::to_string(sent).unwrap()
}

fn lock(id: DocId) {
    crate::persistence::with_conn(|c| _ = crate::ai_lock_ui::set_in(c, &[id], true).unwrap());
}

/// The cost shown for the last question, and for the chat.
fn used(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (String, String) {
    let [_, _, [_, last, all]] = ws.read_with(cx, |ws, cx| crate::chat_usage::rows(&ws.chat.read(cx).usage));
    (last, all)
}

/// A turn: its step, its answer, what it used behind the quiet button and
/// not under the answer, and the AI's change undone as Ollama's are.
#[gpui::test]
fn a_turn_shows_its_step_its_answer_and_what_it_cost(cx: &mut TestAppContext) {
    let _g = guard("turn");
    crate::persistence::write_meta(crate::ai_lock::TRUST_KEY, "edits");
    let (ws, _, _, cx) = open(cx);
    let (tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_openrouter.push_back(rx));
        ws.set_agent_text("Make me a note.", cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    let args = json!({ "title": "SYNC TEST made by OpenRouter", "markdown": "hello" });
    tx.send_blocking(Event::ToolCall("create_note".into(), args.clone())).unwrap();
    cx.run_until_parked();
    // The call reaches the app as the real turn's does (`dispatch_pub`).
    let (reply, got) = std::sync::mpsc::channel();
    gpui::TestAppContext::update(cx, |cx| crate::mcp_bridge::route_call(crate::mcp_bridge::Call::new("create_note", args, reply), cx));
    cx.run_until_parked();
    assert!(got.recv().unwrap().is_ok());
    for e in answer("Made it.", Some(0.0012)) {
        tx.send_blocking(e).unwrap();
    }
    cx.run_until_parked();
    let (log, notes, steps) = ws.read_with(cx, |ws, cx| {
        let c = ws.chat.read(cx);
        (c.agent_log.clone(), c.line_notes.clone(), c.steps.len())
    });
    let i = log.iter().rposition(|l| matches!(l, Line::Assistant(t) if t == "Made it.")).expect("the answer");
    assert!(notes.is_empty() && i > 0, "nothing is under the answer");
    assert!(steps >= 1, "its step is shown");
    assert_eq!(used(&ws, cx), ("$0.0012".into(), "$0.0012".into()));
    let b = cx.debug_bounds("ai-usage").expect("the quiet button");
    assert!(cx.debug_bounds("ai-usage-card").is_none());
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("ai-usage-card").is_some(), "a click shows the numbers");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(cx.debug_bounds("ai-usage-card").is_none(), "Esc closes it");
    let made = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| ws.read_with(cx, |ws, cx| ws.lib(cx).roots().iter().any(|&r| ws.lib(cx).get(r).unwrap().title.text == "SYNC TEST made by OpenRouter"));
    assert!(made(&ws, cx));
    ws.update(cx, |ws, cx| ws.undo_ai_action(cx)).expect("undone");
    cx.run_until_parked();
    assert!(!made(&ws, cx), "Undo takes it away");
}

/// No cost reported, or stopped before it came: said so, never a guess;
/// and each chat has its own.
#[gpui::test]
fn without_a_cost_it_says_so(cx: &mut TestAppContext) {
    let _g = guard("tokens");
    let (ws, _, _, cx) = open(cx);
    assert!(cx.debug_bounds("ai-usage").is_none(), "nothing to show yet");
    send(&ws, "Hi", answer("Hello.", Some(0.0007)), cx);
    send(&ws, "Hi", answer("Hello.", None), cx);
    assert_eq!(used(&ws, cx), ("Not known".into(), "$0.0007 or more".into()));
    let (chat, before) = ws.read_with(cx, |ws, cx| (ws.chat.read(cx).current_chat, ws.chat.read(cx).usage.clone()));
    assert!(chat.is_some());
    let (_tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.show_chat(None, Vec::new(), None)));
    assert_eq!(used(&ws, cx), ("\u{2013}".into(), "Free".into()), "a new chat used nothing");
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_openrouter.push_back(rx));
        ws.set_agent_text("Stop this.", cx);
        ws.send_agent_message(window, cx);
    });
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| c.stop(cx)));
    assert_eq!(used(&ws, cx), ("\u{2013}".into(), "Not known".into()));
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.show_chat(chat, Vec::new(), None)));
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).usage.clone()), before);
}

/// The open note locked: its body isn't sent, only that it's locked.
#[gpui::test]
fn a_locked_open_note_is_never_sent(cx: &mut TestAppContext) {
    let _g = guard("locked-open");
    let (ws, one, _, cx) = open(cx);
    lock(one);
    let body = body_of(&send(&ws, "What does this note say?", answer("I can't see it.", Some(0.0001)), cx));
    assert!(!body.contains("the open body") && !body.contains("SYNC TEST open"), "{body}");
    assert!(body.contains(&crate::ai_lock::LOCKED_OPEN.replace('"', "\\\"")) || body.contains("(locked)"), "{body}");
}

/// Asking about a locked note: its body isn't sent.
#[gpui::test]
fn asking_about_a_locked_note_never_sends_it(cx: &mut TestAppContext) {
    let _g = guard("locked-about");
    let (ws, _, other, cx) = open(cx);
    lock(other);
    ws.update_in(cx, |ws, window, cx| ws.ask_about(other, window, cx));
    cx.run_until_parked();
    let body = body_of(&send(&ws, "Summarise it", answer("ok", Some(0.0001)), cx));
    assert!(!body.contains("the other body"), "{body}");
}

/// A selection in a locked note: never sent.
#[gpui::test]
fn a_selection_in_a_locked_note_is_never_sent(cx: &mut TestAppContext) {
    let _g = guard("locked-selection");
    let (ws, one, _, cx) = open(cx);
    ws.update(cx, |ws, cx| {
        ws.editor.update(cx, |ed, _| {
            use learning_skills_core::editor::{Pos, Sel};
            let b = ed.core.doc.blocks.iter().find(|b| b.text.text.contains("the open body")).expect("the body's block").id;
            ed.core.sel = Some(Sel { anchor: Pos { block: b, offset: 0 }, caret: Pos { block: b, offset: 8 } });
        })
    });
    lock(one);
    cx.run_until_parked();
    let body = body_of(&send(&ws, "Fix the selected words", answer("ok", Some(0.0001)), cx));
    assert!(!body.contains("the open body"), "{body}");
}

/// Guard A: after a lock in this chat, nothing said before it is sent.
#[gpui::test]
fn after_a_lock_nothing_said_before_it_is_sent(cx: &mut TestAppContext) {
    let _g = guard("cut");
    let (ws, _, _, cx) = open(cx);
    let first = body_of(&send(&ws, "My secret plan is BLUEBIRD", answer("Noted BLUEBIRD.", Some(0.0001)), cx));
    assert!(first.contains("BLUEBIRD"));
    let second = body_of(&send(&ws, "And again?", answer("ok", Some(0.0001)), cx));
    assert!(second.contains("My secret plan is BLUEBIRD"), "the chat goes along: {second}");
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.cut_here()));
    let third = body_of(&send(&ws, "What was my plan?", answer("I don't know.", Some(0.0001)), cx));
    assert!(!third.contains("BLUEBIRD"), "{third}");
    assert!(third.contains("What was my plan?"));
}

/// Switching to OpenRouter in a chat with lines says, each time, that it
/// goes there with the next message (main's switch notice, 2n); an empty
/// chat says nothing.
#[gpui::test]
fn switching_to_openrouter_says_where_the_chat_goes(cx: &mut TestAppContext) {
    let _g = guard("switch");
    let (ws, _, _, cx) = open(cx);
    let notices = |ws: &Entity<Workspace>, cx: &mut VisualTestContext| {
        ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().filter(|l| matches!(l, Line::System(t) if *t == crate::app::switch_notice("OpenRouter"))).count())
    };
    let switch = |ws: &Entity<Workspace>, p: Provider, cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| ws.switch_provider_to(p, cx));
        cx.run_until_parked();
    };
    // Empty: nothing to say.
    switch(&ws, Provider::Ollama, cx);
    switch(&ws, Provider::OpenRouter, cx);
    assert_eq!(notices(&ws, cx), 0);
    // A chat with Ollama on this Mac only.
    switch(&ws, Provider::Ollama, cx);
    let (tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_ollama.push_back(rx));
        ws.set_agent_text("Local only", cx);
        ws.send_agent_message(window, cx);
    });
    tx.send_blocking(crate::ollama::OllamaEvent::AssistantText("ok".into())).unwrap();
    tx.send_blocking(crate::ollama::OllamaEvent::Done(Vec::new())).unwrap();
    cx.run_until_parked();
    switch(&ws, Provider::OpenRouter, cx);
    assert_eq!(notices(&ws, cx), 1, "said before the next message");
    // Away and back: said again, as for every switch.
    send(&ws, "Next", answer("ok", Some(0.0001)), cx);
    switch(&ws, Provider::Ollama, cx);
    switch(&ws, Provider::OpenRouter, cx);
    assert_eq!(notices(&ws, cx), 2);
}

/// The made-up key is in nothing the app wrote in the run: the library,
/// its settings, anything in its folder.
#[gpui::test]
fn the_key_is_in_nothing_written(cx: &mut TestAppContext) {
    const KEY: &str = "sk-or-v1-0000madeup9999writtencheck4F2A";
    let key = crate::openrouter::tests::fresh(None);
    let g = guard("written");
    let (ws, _, _, cx) = open(cx);
    crate::openrouter::set_key(KEY).unwrap();
    crate::openrouter::settle_key();
    assert_eq!(key.entry.0.kept().as_deref(), Some(KEY), "only in the Keychain (a stand-in)");
    ws.update(cx, |ws, cx| ws.check_helper(cx));
    send(&ws, "Hi", answer("Hello.", Some(0.0001)), cx);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| c.save_current_chat(cx)));
    crate::openrouter::forget_key();
    let dir = crate::persistence::db_path().parent().unwrap().to_path_buf();
    fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            if e.path().is_dir() { walk(&e.path(), out) } else { out.push(e.path()) }
        }
    }
    let mut files = Vec::new();
    walk(&dir, &mut files);
    assert!(!files.is_empty());
    for f in files {
        let bytes = std::fs::read(&f).unwrap_or_default();
        assert!(!bytes.windows(KEY.len()).any(|w| w == KEY.as_bytes()), "the key is in {}", f.display());
        assert!(!bytes.windows(10).any(|w| w == b"madeup9999"), "part of the key is in {}", f.display());
    }
    drop(g);
}

/// The panel with another assistant never asks the Keychain, whose
/// question would be a surprise; choosing OpenRouter reads the key.
#[gpui::test]
fn only_with_openrouter_chosen_is_the_saved_key_read(cx: &mut TestAppContext) {
    let key = crate::openrouter::tests::fresh(Some("sk-or-v1-0000madeupsaved"));
    let _g = guard("keychain-asked");
    crate::persistence::write_meta(crate::settings::AI_OLLAMA_HOST_KEY, "http://127.0.0.1:9");
    let (ws, _, _, cx) = open(cx);
    key.entry.0.asked();
    crate::openrouter::as_at_start();
    for other in [Provider::Claude, Provider::Ollama, Provider::Local, Provider::Nobody] {
        ws.update(cx, |ws, cx| {
            ws.chat.update(cx, |c, _| c.provider = other);
            ws.check_helper(cx);
            cx.notify();
        });
        cx.run_until_parked();
    }
    assert_eq!(key.entry.0.asked(), Vec::<&str>::new());
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.provider = Provider::OpenRouter);
        ws.check_helper(cx);
    });
    cx.run_until_parked();
    assert_eq!(key.entry.0.asked(), ["read"]);
    let helper = |cx: &mut VisualTestContext| ws.read_with(cx, |ws, _| ws.helper.1.clone());
    assert_eq!(helper(cx), crate::helper_check::Helper::Ready);
    // The Keychain says no: the panel says that, not "no key", and Check
    // Again asks once more.
    crate::openrouter::as_at_start();
    key.entry.0.refuse(Some("the Keychain is locked"));
    ws.update(cx, |ws, cx| ws.check_helper(cx));
    cx.run_until_parked();
    assert_eq!(helper(cx), crate::helper_check::Helper::OpenRouterKeyRefused);
    key.entry.0.refuse(None);
    let b = cx.debug_bounds("agent-check-again").expect("Check Again");
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(helper(cx), crate::helper_check::Helper::Ready);
}

/// A turn with no reply says why in the chat, and what it cost counts too.
#[gpui::test]
fn a_turn_without_a_reply_says_so_and_counts(cx: &mut TestAppContext) {
    let _g = guard("no-reply");
    let (ws, _, _, cx) = open(cx);
    send(&ws, "first", answer("One.", Some(0.0012)), cx);
    let said = "DeepSeek V4.1 Flash 1214 ended without an answer. So far: $0.0030.";
    send(&ws, "second", vec![Event::ToolCall("read_note".into(), json!({ "id_or_slug": "1" })), Event::Error(said.into()), Event::Done(Spent { model: "DeepSeek V4.1 Flash 1214".into(), cost: Some(0.003), tokens_in: 9, tokens_out: 9, ..Default::default() })], cx);
    ws.read_with(cx, |ws, cx| {
        let c = ws.chat.read(cx);
        assert!(c.agent_log.iter().any(|l| matches!(l, Line::Error(e) if e == said)));
    });
    assert_eq!(used(&ws, cx), ("$0.0030".into(), "$0.0042".into()));
}

/// A step that was done before the turn ran out of room isn't shown as
/// failed: OpenRouter's errors come from asking the model, never from a
/// step (a step's own error goes back to the model in words).
#[gpui::test]
fn a_step_done_before_an_error_is_not_failed(cx: &mut TestAppContext) {
    let _g = guard("step-not-failed");
    let (ws, _, other, cx) = open(cx);
    let spent = Spent { model: "DeepSeek V4.1 Flash 1214".into(), cost: Some(0.0031), tokens_in: 9, tokens_out: 9, ..Default::default() };
    send(&ws, "make one like it", vec![Event::ToolCall("read_note".into(), json!({ "id_or_slug": other.0.to_string() })), Event::Error("DeepSeek V4.1 Flash 1214 ran out of room before it answered.".into()), Event::Done(spent)], cx);
    ws.read_with(cx, |ws, cx| {
        let c = ws.chat.read(cx);
        let read = c.agent_log.iter().rposition(|l| crate::live_steps::tool_of(l) == Some("read_note")).expect("the read's line");
        assert!(!c.steps.get(&read).is_some_and(|s| s.failed), "the read was done");
    });
}

/// While it only thinks, the line says so, also after a note was read.
#[gpui::test]
fn the_line_says_thinking_while_it_thinks(cx: &mut TestAppContext) {
    let _g = guard("thinking-line");
    let (ws, _, other, cx) = open(cx);
    let (tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_openrouter.push_back(rx));
        ws.set_agent_text("think about it", cx);
        ws.send_agent_message(window, cx);
    });
    tx.send_blocking(Event::ToolCall("read_note".into(), json!({ "id_or_slug": other.0.to_string() }))).unwrap();
    cx.run_until_parked();
    tx.send_blocking(Event::Thinking).unwrap();
    cx.run_until_parked();
    ws.read_with(cx, |ws, cx| assert_eq!(ws.chat.read(cx).activity, crate::chat::Activity::Thinking));
    for e in answer("Done.", Some(0.001)) {
        tx.send_blocking(e).unwrap();
    }
    cx.run_until_parked();
    ws.read_with(cx, |ws, cx| assert!(!ws.chat.read(cx).busy()));
}

/// A tool that really fails gets its ✕; the one before it stays done.
#[gpui::test]
fn a_tool_that_fails_is_marked_failed(cx: &mut TestAppContext) {
    let _g = guard("step-failed");
    let (ws, _, other, cx) = open(cx);
    let spent = Spent { model: "DeepSeek V4.1 Flash 1214".into(), cost: Some(0.001), tokens_in: 9, tokens_out: 9, ..Default::default() };
    let mut events = vec![Event::ToolCall("read_note".into(), json!({ "id_or_slug": other.0.to_string() })), Event::ToolCall("read_note".into(), json!({ "id_or_slug": "nope" })), Event::ToolFailed];
    events.extend(answer("Couldn't find it.", Some(0.001)));
    events.pop();
    events.push(Event::Done(spent));
    send(&ws, "read two", events, cx);
    ws.read_with(cx, |ws, cx| {
        let c = ws.chat.read(cx);
        let reads: Vec<usize> = c.agent_log.iter().enumerate().filter(|(_, l)| crate::live_steps::tool_of(l) == Some("read_note")).map(|(i, _)| i).collect();
        assert_eq!(reads.len(), 2);
        assert!(!c.steps.get(&reads[0]).is_some_and(|s| s.failed), "the first read worked");
        assert!(c.steps.get(&reads[1]).is_some_and(|s| s.failed), "the second failed");
    });
}

/// "Continue" continues: what the last turn did to notes goes with the
/// next turn (after that turn's message, as the AI's), so it knows which
/// note it was writing. Never a note's text; gone after a cut.
#[gpui::test]
fn the_next_turn_knows_which_notes_the_last_one_changed(cx: &mut TestAppContext) {
    let _g = guard("continue");
    let (ws, _, _, cx) = open(cx);
    let done = || Event::Done(Spent { model: "DeepSeek V4.1 Flash 1214".into(), cost: Some(0.001), tokens_in: 10, tokens_out: 5, ..Default::default() });
    let changed = "[In that answer you made note 1697 \u{201C}ACT test v3\u{201D}; added to note 1697 (2 times).]";
    send(&ws, "Write a long test", vec![Event::Changed(changed.into()), Event::Error("It stopped after 30 steps…".into()), done()], cx);
    let sent = send(&ws, "continue", answer("Going on in 1697.", Some(0.001)), cx);
    let i = sent.iter().position(|m| m["content"] == "Write a long test").expect("the first message");
    assert_eq!(sent[i + 1]["role"], "assistant");
    assert_eq!(sent[i + 1]["content"], changed, "{}", body_of(&sent));
    assert_eq!(sent.last().unwrap()["content"], "continue");
    // After a cut (a lock): what came before is never sent, nor this.
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.cut_here()));
    let after = send(&ws, "and now?", answer("ok", Some(0.001)), cx);
    assert!(!body_of(&after).contains("1697"), "{}", body_of(&after));
}

/// The notes a turn made go with the chat's next turns (so the same
/// title isn't made twice), and only this chat's: a new chat starts empty.
#[gpui::test]
fn the_chats_made_notes_go_with_its_next_turns(cx: &mut TestAppContext) {
    let _g = guard("made");
    let (ws, _, _, cx) = open(cx);
    let done = || Event::Done(Spent { model: "DeepSeek V4.1 Flash 1214".into(), cost: Some(0.001), tokens_in: 10, tokens_out: 5, ..Default::default() });
    send(&ws, "Write a test", vec![Event::Made(1697, "ACT test v3".into()), Event::Text("Made it.".into()), done()], cx);
    send(&ws, "continue", answer("ok", Some(0.001)), cx);
    let made = ws.read_with(cx, |ws, cx| ws.chat.read(cx).openrouter_made.clone());
    assert_eq!(made, [vec![], vec![(1697, "ACT test v3".to_string())]]);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| c.new_chat(cx)));
    send(&ws, "a new chat", answer("ok", Some(0.001)), cx);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).openrouter_made.last().cloned()), Some(vec![]));
}

/// A lock's cut clears the chat's made notes too: nothing from before
/// the cut goes, so a repeated title is made, never pointed at a note
/// that may now be locked.
#[gpui::test]
fn a_cut_forgets_the_notes_made_before_it(cx: &mut TestAppContext) {
    let _g = guard("made-cut");
    let (ws, _, _, cx) = open(cx);
    let done = || Event::Done(Spent { model: "DeepSeek V4.1 Flash 1214".into(), cost: Some(0.001), tokens_in: 10, tokens_out: 5, ..Default::default() });
    send(&ws, "Write a test", vec![Event::Made(1697, "ACT test v3".into()), Event::Text("Made it.".into()), done()], cx);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.cut_here()));
    send(&ws, "again", answer("ok", Some(0.001)), cx);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).openrouter_made.last().cloned()), Some(vec![]), "nothing from before the cut");
}

/// A streamed answer's pieces grow one reply; text before a step and
/// after it are two replies around the step.
#[gpui::test]
fn streamed_pieces_grow_one_reply(cx: &mut TestAppContext) {
    let _g = guard("pieces");
    let (ws, _, _, cx) = open(cx);
    let done = || Event::Done(Spent { model: "DeepSeek V4.1 Flash 1214".into(), cost: Some(0.001), tokens_in: 10, tokens_out: 5, ..Default::default() });
    send(&ws, "hi", vec![Event::Text("Hel".into()), Event::Text("lo".into()), Event::Text(" there.".into()), done()], cx);
    send(
        &ws,
        "look",
        vec![Event::Text("Looking.".into()), Event::ToolCall("list_notes".into(), json!({})), Event::Text("Found ".into()), Event::Text("two.".into()), done()],
        cx,
    );
    let said: Vec<String> = ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().filter_map(|l| if let Line::Assistant(t) = l { Some(t.clone()) } else { None }).collect());
    assert_eq!(said, ["Hello there.", "Looking.", "Found two."]);
}

/// What he had selected for an earlier message is told again, as its chat
/// is; the saved line hasn't it.
#[gpui::test]
fn a_later_question_has_the_words_he_had_selected(cx: &mut TestAppContext) {
    let _g = crate::persistence::held_test_dir("or-selection");
    let (ws, _, other, cx) = open(cx);
    let uid = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(other).unwrap().to_string());
    ws.update(cx, |ws, _| ws.asking_about.push(crate::ask_about::About { uid, title: "SYNC TEST other".into(), part: Some("the chosen words".into()), links: None }));
    send(&ws, "Why?", answer("ok", None), cx);
    let sent = send(&ws, "And then?", answer("ok", None), cx);
    let first = sent.iter().find(|m| m["role"] == "user").unwrap()["content"].as_str().unwrap();
    assert!(first.starts_with("About: SYNC TEST other (selection)\nWhy?") && first.contains("the chosen words"), "{first}");
}

/// A selection as long as there's room for, and a turn that changed a note:
/// what the AI did is told too, and his question isn't left out for it.
#[gpui::test]
fn a_long_selection_leaves_room_for_what_the_turn_did(cx: &mut TestAppContext) {
    let _g = guard("selection-long");
    let (ws, _, other, cx) = open(cx);
    let uid = ws.read_with(cx, |ws, cx| ws.lib(cx).slug(other).unwrap().to_string());
    let part = "chosen words ".repeat(crate::agent_panel::HISTORY_BUDGET / 10);
    ws.update(cx, |ws, _| ws.asking_about.push(crate::ask_about::About { uid, title: "SYNC TEST other".into(), part: Some(part), links: None }));
    send(&ws, "Why?", answer("ok", None), cx);
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| _ = c.turn_notes.insert(0, "I changed a note.".into())));
    let sent = send(&ws, "And then?", answer("ok", None), cx);
    let first = sent[1]["content"].as_str().unwrap();
    assert!(first.starts_with("About: SYNC TEST other (selection)\nWhy?") && first.contains("chosen words"), "{}", first.chars().take(200).collect::<String>());
    assert!(body_of(&sent).contains("I changed a note."));
}
