//! Where the text goes is above the field until the first message, for each
//! AI and each place of it. No AI is asked: the runs are fake.

use super::*;
use crate::agent_panel::ClaudeEvent;
use crate::ai_first::SAID;
use crate::app::Workspace;
use crate::chat::RunEvent;
use crate::helper_check::Helper;
use crate::new_chat::tests::open;
use crate::settings::{AI_OLLAMA_HOST_KEY, AI_OLLAMA_MODEL_KEY, OllamaModel};
use gpui::{Entity, Focusable, TestAppContext, VisualTestContext};

fn choose(ws: &Entity<Workspace>, p: Provider, h: Helper, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.provider = p);
        ws.helper = (p, h);
        cx.notify();
    });
    cx.run_until_parked();
}

/// Whether it's drawn, and with what sentence.
fn said(cx: &mut VisualTestContext) -> Option<String> {
    SAID.with(|s| *s.borrow_mut() = Default::default());
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    cx.debug_bounds("agent-chosen").map(|_| SAID.with(|s| s.borrow().1.clone()))
}

fn place(place: &str, model: &str) -> Place {
    Place { place: place.into(), model: model.into() }
}

/// Said again where it would go elsewhere, and not because Ollama hasn't
/// answered yet.
#[test]
fn a_place_said_covers_only_itself() {
    for (was, now, covers) in [
        (place(HERE, "a"), place(HERE, "b"), true),
        (place(HERE, "a"), place(CLOUD, "b"), false),
        (place(CLOUD, "b"), place(HERE, "a"), false),
        (place(HERE, "a"), place(UNTOLD, "a"), true),
        (place(CLOUD, "a"), place(UNTOLD, "a"), true),
        (place(HERE, "a"), place(UNTOLD, "b"), false),
        (place(UNTOLD, "a"), place(HERE, "a"), true),
        (place(UNTOLD, "a"), place(CLOUD, "a"), false),
        (place("at http://10.0.0.2:11434", "a"), place("at http://10.0.0.2:11434", "b"), true),
        (place("at http://10.0.0.2:11434", "a"), place("at http://10.0.0.3:11434", "a"), false),
        (place("at http://10.0.0.2:11434", "a"), place(UNTOLD, "a"), false),
    ] {
        assert_eq!(was.covers(&now), covers, "{was:?} {now:?}");
    }
}

/// There until the first message, the real way; not in the next new chat,
/// nor after the app starts again; another AI says its own once.
#[gpui::test]
fn it_s_said_until_the_first_message(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "where-once");
    assert!(said(cx).is_some_and(|w| w.starts_with("Your text goes to Anthropic.")));
    assert!(cx.debug_bounds("agent-claude-privacy").is_some() && cx.debug_bounds("ai-about").is_some());
    // A new chat with nothing sent: still.
    ws.update_in(cx, |ws, window, cx| ws.new_chat(window, cx));
    assert!(said(cx).is_some());
    let (tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
        ws.set_agent_text("SYNC TEST question", cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(said(cx), None, "sent");
    tx.send_blocking(RunEvent::Claude(ClaudeEvent::Delta("Done.".into()))).unwrap();
    tx.send_blocking(RunEvent::Done).unwrap();
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| ws.new_chat(window, cx));
    assert_eq!(said(cx), None, "nor in the next chat");
    assert!(cx.debug_bounds("agent-question").is_some());
    // (All it knows is in the library: a new start reads the same.)
    assert_eq!(crate::persistence::read_meta("ai.where_said.claude").as_deref(), Some("anthropic\t"));
    choose(&ws, Provider::OpenRouter, Helper::Ready, cx);
    assert!(said(cx).is_some_and(|w| w.starts_with("Your text goes to OpenRouter")), "another AI says its own");
    sent_to(Provider::OpenRouter);
    assert_eq!(said(cx), None);
    choose(&ws, Provider::Claude, Helper::Ready, cx);
    assert_eq!(said(cx), None, "Claude's was said");
    // What isn't known of it is still said, without the rest.
    for h in [Helper::Checking, Helper::ClaudeUnsure] {
        choose(&ws, Provider::Claude, h.clone(), cx);
        assert_eq!(said(cx).as_deref(), Some(""), "{h:?}");
        assert!(SAID.with(|s| s.borrow().0.starts_with("Claude Code: ")));
        assert!(cx.debug_bounds("ai-about").is_none());
    }
    // Missing: what to do instead, in the panel.
    choose(&ws, Provider::Local, Helper::LocalNotRunning, cx);
    assert_eq!(said(cx), None);
}

/// The iPhone's question through this Mac doesn't count: nobody read the
/// panel.
#[gpui::test]
fn the_iphone_s_question_leaves_it(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "where-phone");
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| {
            c.phone_asks = true;
            c.asks(Provider::Claude);
            c.phone_asks = false;
        })
    });
    assert!(said(cx).is_some());
}

/// Ollama on this Mac, then a cloud model, then another address: each is
/// said once.
#[gpui::test]
fn the_same_ai_elsewhere_says_it_again(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "where-ollama");
    if std::env::var("OLLAMA_HOST").is_ok() || std::env::var("OLLAMA_MODEL").is_ok() {
        return;
    }
    let (host, set) = ("http://127.0.0.1:9", crate::persistence::write_meta);
    set(AI_OLLAMA_HOST_KEY, host);
    set(AI_OLLAMA_MODEL_KEY, "where-here:8b");
    crate::ollama_where::said(host, &[OllamaModel { name: "where-here:8b".into(), cloud: false }, OllamaModel { name: "where-away:120b".into(), cloud: true }]);
    choose(&ws, Provider::Ollama, Helper::Ready, cx);
    for (key, value, words) in [
        (AI_OLLAMA_MODEL_KEY, "where-here:8b", "Your text stays on this Mac."),
        (AI_OLLAMA_MODEL_KEY, "where-away:120b", "This model runs in Ollama\u{2019}s cloud"),
        (AI_OLLAMA_HOST_KEY, "http://10.0.0.2:11434", "Your text goes to the computer at Ollama\u{2019}s address."),
        (AI_OLLAMA_HOST_KEY, "http://10.0.0.3:11434", "Your text goes to the computer at Ollama\u{2019}s address."),
    ] {
        set(key, value);
        assert!(said(cx).is_some_and(|w| w.starts_with(words)), "{value}");
        ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.asks(Provider::Ollama)));
        assert_eq!(said(cx), None, "{value}: sent");
    }
}

/// Sent before Ollama has answered: what was known stays, so it isn't said
/// once more when it does.
#[gpui::test]
fn a_message_before_ollama_answers_keeps_what_was_known(cx: &mut TestAppContext) {
    let (_ws, _cx, _dir) = open(cx, "where-untold");
    if std::env::var("OLLAMA_HOST").is_ok() || std::env::var("OLLAMA_MODEL").is_ok() {
        return;
    }
    let set = crate::persistence::write_meta;
    set(AI_OLLAMA_HOST_KEY, "http://127.0.0.1:19");
    set(AI_OLLAMA_MODEL_KEY, "where-not-heard:120b");
    crate::ollama_where::UNTOLD.set(true);
    assert_eq!(Place::now(Provider::Ollama).place, UNTOLD);
    set(&key(Provider::Ollama), "cloud\twhere-not-heard:120b");
    sent_to(Provider::Ollama);
    crate::ollama_where::UNTOLD.set(false);
    assert_eq!(Place::saved(Provider::Ollama), Some(place(CLOUD, "where-not-heard:120b")));
}

/// A click on the "i" or the link leaves the keys in the field.
#[gpui::test]
fn a_click_on_the_i_leaves_the_keys_in_the_field(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "where-click");
    ws.update_in(cx, |ws, window, cx| ws.focus_agent(window, cx));
    cx.run_until_parked();
    for name in ["ai-about", "agent-claude-privacy"] {
        let at = cx.debug_bounds(name).unwrap().center();
        cx.simulate_click(at, gpui::Modifiers::none());
        cx.run_until_parked();
        cx.simulate_input("a");
    }
    assert_eq!(ws.read_with(cx, |ws, cx| ws.agent_text(cx)), "aa");
    assert!(cx.debug_bounds("ai-about-words").is_some() && cx.opened_url().is_some());
}

/// Tab goes from the field to the link and the "i", and on to the field.
#[gpui::test]
fn the_keys_reach_the_link_and_the_i(cx: &mut TestAppContext) {
    let (ws, cx, _dir) = open(cx, "where-keys");
    ws.update_in(cx, |ws, window, cx| ws.focus_agent(window, cx));
    cx.run_until_parked();
    let press = |k: &'static str, cx: &mut VisualTestContext| {
        let stroke = gpui::Keystroke::parse(k).unwrap();
        cx.simulate_event(gpui::KeyDownEvent { keystroke: stroke.clone(), is_held: false, prefer_character_input: false });
        cx.simulate_event(gpui::KeyUpEvent { keystroke: stroke });
        cx.run_until_parked();
    };
    let mut reached = 0;
    for _ in 0..12 {
        press("tab", cx);
        if ws.update_in(cx, |ws, window, cx| ws.agent_field.focus_handle(cx).is_focused(window)) {
            break;
        }
        // (The other stops are the middle's own.)
        let on_it = ws.update_in(cx, |ws, window, cx| crate::ai_first::where_stops(ws, cx).into_iter().any(|i| ws.sent.chip_focus(i, cx).is_focused(window)));
        if on_it {
            reached += 1;
            press("enter", cx);
        }
    }
    assert_eq!(reached, 2);
    assert_eq!(cx.opened_url().as_deref(), Some(crate::assistants::CLAUDE_PRIVACY_URL));
    assert!(cx.debug_bounds("ai-about-words").is_some());
}
