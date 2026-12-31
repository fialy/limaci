//! What's said out loud: a quiz's turns, with a recorder in place of the
//! voice (nothing is heard in tests); and that no other answer is, in a
//! whole `Workspace` on a temporary library, with fake `claude` runs.

use super::*;
use crate::agent_panel::ClaudeEvent;
use crate::app::Workspace;
use crate::chat::RunEvent;
use gpui::{Entity, TestAppContext, VisualTestContext};
use learning_skills_core::format::spoken::THE_REST;

/// Where "Speak replies to spoken questions" was saved: never read now.
const OLD_KEY: &str = "ai.speak_replies";

/// What every window test holds: the look, a temporary data folder (never
/// the real library), and the AI's turn.
fn guard(name: &str) -> impl Sized {
    crate::persistence::held_test_dir(&format!("spoken-{name}"))
}

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    // As saved by a version that had "Speak replies to spoken questions".
    crate::persistence::write_meta(OLD_KEY, "1");
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    cx.run_until_parked();
    (ws, cx)
}

/// Send `text`, heard by the composer's mic, to a faked `claude`: what's
/// sent on the channel is what it reads.
fn say(ws: &Entity<Workspace>, cx: &mut VisualTestContext, text: &str) -> async_channel::Sender<RunEvent> {
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx)));
    record(ws, cx, text);
    ws.update_in(cx, |ws, window, cx| ws.send_agent_message(window, cx));
    cx.run_until_parked();
    tx
}

/// The composer's mic hears `text`, and is done.
fn record(ws: &Entity<Workspace>, cx: &mut VisualTestContext, text: &str) {
    let (heard, words) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.dictate(None, words, cx));
    heard.send_blocking(learning_skills_speech::Transcript { text: text.into(), is_final: true }).unwrap();
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.agent_text(cx)), text);
}

fn delta(tx: &async_channel::Sender<RunEvent>, cx: &mut VisualTestContext, t: &str) {
    tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta(t.into()))).unwrap();
    cx.run_until_parked();
}

fn done(tx: &async_channel::Sender<RunEvent>, cx: &mut VisualTestContext) {
    tx.send_blocking(RunEvent::Done).unwrap();
    cx.run_until_parked();
}

fn heard(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).voice.heard.borrow().clone())
}

fn last_prompt(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> String {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).prompts.last().cloned().unwrap_or_default())
}

/// A saved "on" speaks nothing: a question said to the mic is sent as any
/// other, and its answer is text only.
#[gpui::test]
fn no_answer_is_spoken_whatever_was_saved(cx: &mut TestAppContext) {
    let _guard = guard("never");
    let (ws, cx) = open(cx);
    let tx = say(&ws, cx, "what is a b-tree");
    let prompt = last_prompt(&ws, cx);
    assert!(prompt.contains("what is a b-tree") && !prompt.contains("out loud"), "{prompt}");
    delta(&tx, cx, "A B-tree is a balanced tree. It keeps keys sorted.");
    assert!(!ws.read_with(cx, |ws, cx| ws.chat.read(cx).voice.speaking()));
    // One said while it answers waits, and goes by itself after it.
    record(&ws, cx, "and a red-black tree");
    ws.update_in(cx, |ws, window, cx| ws.send_agent_message(window, cx));
    let (next, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx)));
    done(&tx, cx);
    let prompt = last_prompt(&ws, cx);
    assert!(prompt.contains("and a red-black tree") && !prompt.contains("out loud"), "{prompt}");
    delta(&next, cx, "Also balanced. Yes.");
    done(&next, cx);
    assert!(heard(&ws, cx).is_empty(), "{:?}", heard(&ws, cx));
    assert_eq!(crate::persistence::read_meta(OLD_KEY).as_deref(), Some("1"), "the old value stays as it was");
}

fn said(v: &Voice) -> Vec<String> {
    v.heard.borrow().clone()
}

#[test]
fn a_quizs_turn_is_said_as_it_streams_and_stops() {
    let mut v = Voice::new();
    v.text("Not a quiz. No.");
    v.finish("Not a quiz. No.");
    assert!(said(&v).is_empty() && !v.speaking(), "nothing outside a quiz's turn");
    v.begin();
    v.text("Right. Next");
    assert_eq!(said(&v), ["say en: Right."], "before the reply is done");
    v.tool("Right. Next.");
    v.finish("Why balanced?");
    assert_eq!(said(&v), ["say en: Right.", "say en: Next.", "say en: Why balanced?"]);
    assert!(v.speaking() && v.stop());
    assert_eq!(said(&v).last().map(String::as_str), Some("stop"));
    v.text("More. And more.");
    assert_eq!(said(&v).len(), 4, "nothing more after the stop");
}

/// In the first sentence's language; the closing line in it too when it's
/// written in it (Dutch), else in English.
#[test]
fn it_speaks_in_the_replys_language() {
    let of = |text: &str| {
        let mut v = Voice::new();
        v.begin();
        v.finish(text);
        said(&v)
    };
    let code = "\n\n```\nx\n```";
    assert_eq!(of(&format!("Een B-boom is een boom.{code}")), ["say nl: Een B-boom is een boom.", "say nl: De rest staat in het paneel."]);
    assert_eq!(of(&format!("Un arbre B est un arbre.{code}")), ["say fr: Un arbre B est un arbre.", &format!("say en: {THE_REST}")]);
}
