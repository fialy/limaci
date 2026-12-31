//! The chat's own small lines: which aren't drawn, the notice above the
//! message field, and what Live says as it ends. The AIs are faked.

use super::*;
use crate::ollama::OllamaEvent;
use crate::openrouter::{Event, Spent};
use learning_skills_speech::Transcript;
// (`super::*` brings gpui's `test` along.)
use std::prelude::v1::test;

fn sys(t: &str) -> Line {
    Line::System(t.into())
}

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    persistence::write_meta(crate::update_check::CHECKED_KEY, &persistence::now().to_string());
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(Workspace::new_in);
    cx.simulate_resize(size(px(1200.), px(800.)));
    ws.update(cx, |ws, cx| {
        ws.agent_open = true;
        ws.chat.update(cx, |c, _| c.provider = Provider::OpenRouter);
        cx.notify();
    });
    cx.run_until_parked();
    (ws, cx)
}

fn choose(ws: &Entity<Workspace>, p: Provider, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.switch_provider_to(p, cx));
    cx.run_until_parked();
}

/// The AI chosen, with no line of a switch (as the setting read at launch).
fn chosen_quietly(ws: &Entity<Workspace>, p: Provider, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.provider = p);
        cx.notify();
    });
    cx.run_until_parked();
}

fn typed(ws: &Entity<Workspace>, text: &str, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| {
        ws.set_agent_text(text, cx);
        ws.send_agent_message(window, cx);
    });
    cx.run_until_parked();
}

/// A question to OpenRouter, answered with `events`.
fn ask_openrouter(ws: &Entity<Workspace>, events: Vec<Event>, cx: &mut VisualTestContext) {
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_openrouter.push_back(rx)));
    typed(ws, "a question", cx);
    assert_eq!(said(ws, cx), None, "on its way: gone");
    for e in events {
        tx.send_blocking(e).unwrap();
    }
    cx.run_until_parked();
}

fn answered() -> Vec<Event> {
    vec![Event::Text("an answer".into()), Event::Done(Spent::default())]
}

fn ask_ollama(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_ollama.push_back(rx)));
    typed(ws, "a question", cx);
    tx.send_blocking(OllamaEvent::AssistantText("an answer".into())).unwrap();
    tx.send_blocking(OllamaEvent::Done(Vec::new())).unwrap();
    cx.run_until_parked();
}

fn said(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    // (A setting written by hand redraws nothing.)
    ws.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let words = ws.read_with(cx, notice);
    assert_eq!(cx.debug_bounds("chat-also-gets").is_some(), words.is_some(), "drawn as it's said");
    words
}

fn log(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<Line> {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.clone())
}

fn chat_id(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> i64 {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat).expect("saved")
}

/// Another chat, and this one again: read from what's saved, as after a
/// restart.
fn opened_again(ws: &Entity<Workspace>, id: i64, cx: &mut VisualTestContext) {
    ws.update_in(cx, |ws, window, cx| {
        assert!(ws.chat.update(cx, |c, cx| c.new_chat(cx)));
        ws.open_chat(id, window, cx);
    });
    cx.run_until_parked();
}

const OPENROUTER: &str = "OpenRouter also gets this chat when you send.";
const OLLAMA: &str = "Ollama also gets this chat when you send.";
const CLAUDE: &str = "Claude Code also gets this chat when you send.";

#[test]
fn only_these_lines_arent_drawn() {
    for t in [
        "Live started, with ai on this mac.",
        "live session stopped",
        "(recognition error: No speech detected)",
        "This chat so far goes to http://127.0.0.1:1234 with your next message.",
    ] {
        assert!(hidden(&sys(t)), "{t}");
        assert!(!hidden(&Line::User(t.into())) && !hidden(&Line::Assistant(t.into())), "said by someone: {t}");
    }
    assert!(hidden(&sys(&crate::app::switch_notice("OpenRouter"))), "as it's written now");
    for t in ["(recognition error: 1101)", crate::chat::STOPPED, "\u{2192} read_note", LIVE_LOCKED, "This model runs on Ollama\u{2019}s servers.", "Live started"] {
        assert!(!hidden(&sys(t)), "{t}");
    }
}

/// An old chat with all of them is drawn as one that never had them, and
/// keeps them. One with nothing else reads as empty.
#[gpui::test]
fn the_old_lines_leave_no_space(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-old");
    let (ws, cx) = open(cx);
    let old = [
        sys("Live started, with claude."),
        Line::User("a question".into()),
        sys("(recognition error: No speech detected)"),
        Line::Assistant("an answer".into()),
        sys("live session stopped"),
        sys("This chat so far goes to Ollama with your next message."),
        Line::User("another".into()),
        Line::Assistant("one more".into()),
        sys("live session stopped"),
    ];
    let mut places = Vec::new();
    for lines in [old.to_vec(), old.iter().filter(|l| !hidden(l)).cloned().collect()] {
        ws.update(cx, |ws, cx| {
            ws.chat.update(cx, |c, _| c.show_chat(None, lines.clone(), None));
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(log(&ws, cx), lines);
        places.push(
            (0..lines.len())
                .filter_map(|i| match lines[i] {
                    Line::User(_) => cx.debug_bounds(Box::leak(format!("agent-message-{i}").into_boxed_str())),
                    Line::Assistant(_) => cx.debug_bounds(Box::leak(format!("agent-reply-{i}").into_boxed_str())),
                    _ => None,
                })
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(places[0].len(), 4);
    assert_eq!(places[0], places[1]);
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.show_chat(None, vec![sys("live session stopped")], None));
        cx.notify();
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("agent-empty").is_some());
}

/// Shown before another AI gets the chat; gone after going back, and once
/// it's sent. The switch's own line is still written, for the phone.
#[gpui::test]
fn the_notice_comes_and_goes(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-notice");
    let (ws, cx) = open(cx);
    assert_eq!(said(&ws, cx), None, "an empty chat");
    choose(&ws, Provider::Ollama, cx);
    choose(&ws, Provider::OpenRouter, cx);
    ask_openrouter(&ws, answered(), cx);
    assert_eq!(said(&ws, cx), None, "it has had it");
    let room = cx.debug_bounds("agent-scroll").unwrap();
    choose(&ws, Provider::Ollama, cx);
    assert_eq!(said(&ws, cx).as_deref(), Some(OLLAMA));
    assert!(log(&ws, cx).contains(&sys(&crate::app::switch_notice("Ollama"))));
    let (line, field) = (cx.debug_bounds("chat-also-gets").unwrap(), cx.debug_bounds("agent-composer").unwrap());
    // (One line of 16, or two: the tests' letters are wide.)
    let high = line.size.height;
    assert_eq!((line.left() - field.left(), field.top() - line.bottom()), (px(4.), px(7.)));
    assert!(high == px(16.) || high == px(32.), "{high:?}");
    assert_eq!(room.size.height - cx.debug_bounds("agent-scroll").unwrap().size.height, high + px(7.), "the chat gives the room");
    choose(&ws, Provider::Nobody, cx);
    assert_eq!(said(&ws, cx), None, "nobody gets it");
    choose(&ws, Provider::OpenRouter, cx);
    assert_eq!(said(&ws, cx), None, "back again");
    choose(&ws, Provider::Ollama, cx);
    ask_ollama(&ws, cx);
    assert_eq!(said(&ws, cx), None, "sent");
    choose(&ws, Provider::OpenRouter, cx);
    assert_eq!(said(&ws, cx).as_deref(), Some(OPENROUTER), "what Ollama said since is new to it");
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.quiz = Some(crate::quiz::Quiz::new("sync-test".into(), "SYNC TEST".into(), None)));
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(said(&ws, cx).as_deref(), Some(OPENROUTER), "a quiz's next answer takes the chat along too");
    chosen_quietly(&ws, Provider::Ollama, cx);
    assert_eq!(said(&ws, cx), None, "the quiz's own AI");
    chosen_quietly(&ws, Provider::OpenRouter, cx);
    // What's before a lock isn't sent any more.
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| {
            c.quiz = None;
            c.cut_here();
        });
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(said(&ws, cx), None, "cut");
}

/// A question that nothing came back for didn't get there: the notice is
/// back, and nothing is kept. A step alone shows that it did.
#[gpui::test]
fn a_question_that_failed_doesnt_count(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-failed");
    let (ws, cx) = open(cx);
    // A new chat's first one: the AI asked isn't "another" one.
    ask_openrouter(&ws, vec![Event::Error("no key".into()), Event::Done(Spent::default())], cx);
    assert_eq!(said(&ws, cx), None);
    let id = chat_id(&ws, cx);
    assert_eq!(persistence::chat_last_ai(id), None);
    choose(&ws, Provider::Ollama, cx);
    ask_ollama(&ws, cx);
    choose(&ws, Provider::OpenRouter, cx);
    ask_openrouter(&ws, vec![Event::Error("no key".into()), Event::Done(Spent::default())], cx);
    assert_eq!(said(&ws, cx).as_deref(), Some(OPENROUTER));
    // Nor does Ollama have that question: it's said for it too, also after
    // a restart.
    assert_eq!(persistence::chat_last_ai(id), None);
    chosen_quietly(&ws, Provider::Ollama, cx);
    assert_eq!(said(&ws, cx).as_deref(), Some(OLLAMA));
    opened_again(&ws, id, cx);
    assert_eq!(said(&ws, cx).as_deref(), Some(OLLAMA));
    chosen_quietly(&ws, Provider::OpenRouter, cx);
    let step = Event::ToolCall("list_notes".into(), serde_json::json!({}));
    ask_openrouter(&ws, vec![step, Event::Error("cut off".into()), Event::Done(Spent::default())], cx);
    assert_eq!(said(&ws, cx), None);
    assert_eq!(persistence::chat_last_ai(id).as_deref(), Some("openrouter"));
}

/// After a restart: nothing for a chat that only ever had one AI; one
/// continued with another AI, with no switch in it, is right both ways.
#[gpui::test]
fn a_chat_opened_again_knows_who_had_it(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-again");
    let (ws, cx) = open(cx);
    chosen_quietly(&ws, Provider::Claude, cx);
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx)));
    typed(&ws, "a question", cx);
    tx.send_blocking(crate::chat::RunEvent::Claude(crate::agent_panel::ClaudeEvent::Delta("an answer".into()))).unwrap();
    tx.send_blocking(crate::chat::RunEvent::Done).unwrap();
    cx.run_until_parked();
    let id = chat_id(&ws, cx);
    opened_again(&ws, id, cx);
    assert_eq!(said(&ws, cx), None, "Claude Code alone had it");
    chosen_quietly(&ws, Provider::Ollama, cx);
    assert_eq!(said(&ws, cx).as_deref(), Some(OLLAMA));
    ask_ollama(&ws, cx);
    assert!(!log(&ws, cx).iter().any(hidden), "no switch in it");
    opened_again(&ws, id, cx);
    assert_eq!(said(&ws, cx), None);
    chosen_quietly(&ws, Provider::Claude, cx);
    assert_eq!(said(&ws, cx).as_deref(), Some(CLAUDE));
}

/// Saved by an older Limaci, with nothing kept: it's said, whatever its
/// lines tell (a switch made while another chat was open wrote none).
#[gpui::test]
fn an_old_chat_shows_it_until_its_next_message(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-older");
    let (ws, cx) = open(cx);
    let (q, a) = (Line::User("q".into()), Line::Assistant("a".into()));
    let to = sys(&crate::app::switch_notice("OpenRouter"));
    for (lines, cut, want) in [
        (vec![q.clone(), a.clone()], 0, Some(OPENROUTER)),
        (vec![q.clone(), a.clone(), to, q.clone(), a.clone()], 0, Some(OPENROUTER)),
        (vec![q.clone(), a.clone()], 2, None),
    ] {
        let id = persistence::save_chat(None, "SYNC TEST", &lines).unwrap();
        if cut > 0 {
            persistence::set_chat_cut(id, cut);
        }
        opened_again(&ws, id, cx);
        assert_eq!(said(&ws, cx).as_deref(), want, "{lines:?} cut at {cut}");
        assert_eq!(persistence::chat_last_ai(id), None, "opening keeps nothing");
        ask_openrouter(&ws, answered(), cx);
        assert_eq!((said(&ws, cx), persistence::chat_last_ai(id).as_deref()), (None, Some("openrouter")));
        // Something a later Limaci kept.
        persistence::write_meta(&format!("chat.last_ai.{id}"), "a later one");
        assert_eq!(Place::read(&persistence::chat_last_ai(id).unwrap()), None);
    }
}

/// Only the AI's kind is kept, here alone: no line of the chat changes,
/// nothing waits for a sync, and it goes with the chat.
#[gpui::test]
fn what_is_kept_is_small_and_goes_with_the_chat(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-kept");
    let (ws, cx) = open(cx);
    ask_openrouter(&ws, answered(), cx);
    let id = chat_id(&ws, cx);
    let kept = || {
        let mut rows = Vec::new();
        persistence::with_conn(|c| {
            let mut q = c.prepare("SELECT key, value FROM meta WHERE key LIKE 'chat.last_ai%'").unwrap();
            rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
        });
        rows
    };
    assert_eq!(kept(), [(format!("chat.last_ai.{id}"), "openrouter".to_string())]);
    assert_eq!(persistence::load_chat_with_uids(id).0, [Line::User("a question".into()), Line::Assistant("an answer".into())]);
    let mut waiting = -1;
    persistence::with_conn(|c| waiting = c.query_row("SELECT COUNT(*) FROM pending_changes WHERE payload LIKE '%last_ai%'", [], |r| r.get::<_, i64>(0)).unwrap());
    assert_eq!(waiting, 0);
    let other = persistence::save_chat(None, "SYNC TEST other", &[Line::User("q".into())]).unwrap();
    persistence::set_chat_last_ai(other, "local");
    persistence::delete_chat(id).unwrap();
    assert_eq!(kept(), [(format!("chat.last_ai.{other}"), "local".to_string())], "the other chat's stays");
}

fn ollama(host: &str, model: &str) {
    persistence::write_meta(crate::settings::AI_OLLAMA_HOST_KEY, host);
    persistence::write_meta(crate::settings::AI_OLLAMA_MODEL_KEY, model);
}

/// Ollama on this Mac says of `model` whether it's a cloud one.
fn told(model: &str, cloud: bool) {
    crate::ollama_where::said("http://127.0.0.1:11434/", &[crate::settings::OllamaModel { name: model.into(), cloud }]);
}

/// A chat that stayed on this Mac with Ollama: a cloud model of Ollama's,
/// or an Ollama elsewhere, is news, by the words that fit; back again, or
/// from one elsewhere to one here, isn't.
#[gpui::test]
fn ollama_here_and_elsewhere_arent_the_same(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-ollama");
    let (ws, cx) = open(cx);
    crate::ollama_where::UNTOLD.set(true);
    // (A copy of a cloud model can have any name.)
    told("where-here", false);
    told("where-renamed", true);
    ollama("", "where-here");
    chosen_quietly(&ws, Provider::Ollama, cx);
    ask_ollama(&ws, cx);
    let id = chat_id(&ws, cx);
    assert_eq!((said(&ws, cx), persistence::chat_last_ai(id).as_deref()), (None, Some("ollama here")));
    for (host, model) in [("", "any:120b-cloud"), ("", "Where-Renamed"), ("", "where-renamed"), ("", "never-asked-of"), ("http://10.0.0.2:11434", "where-here"), ("http://127.0.0.1.example.com:11434", "where-here")] {
        // Chosen with another chat open, and after a restart.
        ollama("", "where-here");
        opened_again(&ws, id, cx);
        assert_eq!(said(&ws, cx), None);
        ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| assert!(c.new_chat(cx))));
        ollama(host, model);
        assert_eq!(said(&ws, cx), None, "an empty chat");
        ws.update_in(cx, |ws, window, cx| ws.open_chat(id, window, cx));
        cx.run_until_parked();
        assert_eq!(said(&ws, cx).as_deref(), Some(LEAVES), "{host} {model}");
    }
    // Another kind keeps its own words.
    chosen_quietly(&ws, Provider::OpenRouter, cx);
    assert_eq!(said(&ws, cx).as_deref(), Some(OPENROUTER));
    chosen_quietly(&ws, Provider::Ollama, cx);
    ollama("", "where-renamed");
    ask_ollama(&ws, cx);
    assert_eq!((said(&ws, cx), persistence::chat_last_ai(id).as_deref()), (None, Some("ollama away")));
    ollama("", "where-here");
    assert_eq!(said(&ws, cx), None, "back to this Mac");
    // Nothing comes back from the one here: still none for it, and what was
    // asked of it is new elsewhere.
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_ollama.push_back(rx)));
    typed(&ws, "a question", cx);
    tx.send_blocking(OllamaEvent::Error("no".into())).unwrap();
    tx.send_blocking(OllamaEvent::Done(Vec::new())).unwrap();
    cx.run_until_parked();
    assert_eq!((said(&ws, cx), persistence::chat_last_ai(id).as_deref()), (None, Some("ollama here")));
    ollama("", "where-renamed");
    assert_eq!(said(&ws, cx).as_deref(), Some(LEAVES), "what failed here is new there");
    ollama("", "where-here");
    ask_ollama(&ws, cx);
    ollama("", "where-renamed");
    assert_eq!(said(&ws, cx).as_deref(), Some(LEAVES), "what was said here since");
    // Kept without the word: not known, until its next answer.
    persistence::set_chat_last_ai(id, "ollama");
    ollama("", "where-here");
    opened_again(&ws, id, cx);
    assert_eq!(said(&ws, cx).as_deref(), Some(OLLAMA));
    ask_ollama(&ws, cx);
    assert_eq!(said(&ws, cx), None);
    crate::ollama_where::UNTOLD.set(false);
}

/// Another AI had the chat, and Ollama gets it next: with one of its cloud
/// models the notice says so, as nothing under the field does.
#[gpui::test]
fn ollamas_cloud_is_said_by_name(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-cloud");
    let (ws, cx) = open(cx);
    ask_openrouter(&ws, answered(), cx);
    told("cloud-said-here", false);
    told("cloud-said-renamed", true);
    chosen_quietly(&ws, Provider::Ollama, cx);
    const CLOUD: &str = "Ollama\u{2019}s cloud also gets this chat when you send.";
    for (host, model, want) in [("", "cloud-said-here", OLLAMA), ("", "any:120b-cloud", CLOUD), ("", "cloud-said-renamed", CLOUD), ("http://10.0.0.2:11434", "cloud-said-here", OLLAMA), ("", "cloud-said-here", OLLAMA)] {
        ollama(host, model);
        assert_eq!(said(&ws, cx).as_deref(), Some(want), "{host} {model}");
    }
    chosen_quietly(&ws, Provider::OpenRouter, cx);
    assert_eq!(said(&ws, cx), None, "it has had it");
}

/// Changed to a cloud model while a model here still answers: it's said,
/// though Ollama is asked already. One that couldn't be told when it was
/// asked counts as here.
#[gpui::test]
fn a_model_changed_while_ollama_answers_is_said(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-ollama-midway");
    let (ws, cx) = open(cx);
    crate::ollama_where::UNTOLD.set(true);
    ollama("", "midway-unknown");
    chosen_quietly(&ws, Provider::Ollama, cx);
    let (tx, rx) = async_channel::unbounded();
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.fake_ollama.push_back(rx)));
    typed(&ws, "a question", cx);
    assert_eq!(said(&ws, cx), None, "on its way");
    ollama("", "midway:cloud");
    ws.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(said(&ws, cx).as_deref(), Some(LEAVES));
    tx.send_blocking(OllamaEvent::AssistantText("an answer".into())).unwrap();
    tx.send_blocking(OllamaEvent::Done(Vec::new())).unwrap();
    cx.run_until_parked();
    assert_eq!(said(&ws, cx).as_deref(), Some(LEAVES));
    assert_eq!(persistence::chat_last_ai(chat_id(&ws, cx)), None, "nothing is kept that can't be told");
    crate::ollama_where::UNTOLD.set(false);
}

/// Both windows show the one chat, so both say it, and both stop.
#[gpui::test]
fn two_windows_say_the_same(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-windows");
    let mut second = cx.clone();
    let (ws, cx) = open(cx);
    let (other, ocx) = second.add_window_view(|window, cx| Workspace::new_window_in(None, window, cx));
    other.update(ocx, |ws, cx| {
        ws.agent_open = true;
        cx.notify();
    });
    ask_openrouter(&ws, answered(), cx);
    choose(&ws, Provider::Ollama, cx);
    ocx.run_until_parked();
    assert_eq!((said(&ws, cx).as_deref(), said(&other, ocx).as_deref()), (Some(OLLAMA), Some(OLLAMA)));
    ask_ollama(&other, ocx);
    cx.run_until_parked();
    assert_eq!((said(&ws, cx), said(&other, ocx)), (None, None));
}

// ---- Live's end ----

fn live(ws: &Entity<Workspace>, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.provider = Provider::Ollama);
        ws.live_on = true;
        ws.live_gen += 1;
        ws.live_errors = 0;
    });
}

fn hears(ws: &Entity<Workspace>, text: &str, is_final: bool, cx: &mut VisualTestContext) {
    ws.update(cx, |ws, cx| ws.live_heard(ws.live_gen, Transcript { text: text.into(), is_final }, cx));
    cx.run_until_parked();
}

/// Turned off where it was on: nothing is said. From another window: one
/// line. Because of a lock: one line, whichever window.
#[gpui::test]
fn live_says_once_why_it_ended(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-live");
    let mut second = cx.clone();
    let (ws, cx) = open(cx);
    let (other, ocx) = second.add_window_view(|window, cx| Workspace::new_window_in(None, window, cx));
    live(&ws, cx);
    ws.update_in(cx, |ws, window, cx| ws.toggle_live(window, cx));
    live(&ws, cx);
    ws.update(cx, |ws, cx| ws.stop_ai(cx));
    assert_eq!(log(&ws, cx), []);
    live(&ws, cx);
    other.update(ocx, |ws, cx| ws.stop_ai(cx));
    assert!(!ws.read_with(cx, |ws, _| ws.live_on));
    assert_eq!(log(&ws, cx), [sys("Live is off, because it was turned off in another window.")]);
    live(&ws, cx);
    ws.update(cx, |ws, cx| ws.stop_ai_for_a_lock(cx));
    live(&other, ocx);
    ws.update(cx, |ws, cx| ws.stop_ai_for_a_lock(cx));
    assert_eq!(log(&ws, cx)[1..], [sys(LIVE_LOCKED)], "not twice in a row");
}

const FAILED: &str = "(recognition error: 1101)";
const SILENCE: &str = "(recognition error: No speech detected)";

/// The microphone was asked for since the last look.
fn asked() -> bool {
    crate::mic::LAST_ENGINE.with(|l| l.take()).is_some()
}

fn errors(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> u8 {
    ws.read_with(cx, |ws, _| ws.live_errors)
}

fn waits(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    ws.read_with(cx, |ws, _| ws.live_on && ws.live_again.is_some())
}

/// A recognizer that fails as it starts, three times in a row, ends Live
/// with one line and none of its own.
#[gpui::test]
fn three_quick_errors_end_live(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-deaf");
    let (ws, cx) = open(cx);
    live(&ws, cx);
    for n in 1..DEAF_AFTER {
        hears(&ws, FAILED, true, cx);
        assert_eq!((errors(&ws, cx), waits(&ws, cx)), (n, true));
    }
    hears(&ws, FAILED, true, cx);
    assert_eq!(log(&ws, cx), [sys(LIVE_DEAF)]);
    assert!(!ws.read_with(cx, |ws, _| ws.live_on || ws.live_again.is_some()));
}

const OFF: &str = "(recognition error: Siri en Dicteren zijn uitgeschakeld [kLSRErrorDomain 201])";

/// With Dictation off no recognizer can listen: the first error ends Live,
/// with what to do and the way there. Pressed again, it's not said twice,
/// but it is after something else.
#[gpui::test]
fn dictation_off_ends_live_at_once_and_says_what_to_do(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-dictation-off");
    let (ws, cx) = open(cx);
    for _ in 0..2 {
        live(&ws, cx);
        hears(&ws, OFF, true, cx);
        assert!(!ws.read_with(cx, |ws, _| ws.live_on || ws.live_again.is_some()));
        assert_eq!(log(&ws, cx), [sys(LIVE_DICTATION_OFF)]);
    }
    assert!(cx.debug_bounds("error-details-0").is_none());
    let at = cx.debug_bounds("open-settings-0").expect("Open Settings");
    cx.simulate_click(at.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some(KEYBOARD_SETTINGS_URL));
    ws.update(cx, |ws, cx| {
        ws.chat_line(Line::User("hey".into()), cx);
        ws.set_agent_text("kept", cx);
    });
    live(&ws, cx);
    hears(&ws, OFF, true, cx);
    let last = with_words_left(LIVE_DICTATION_OFF, "kept");
    assert_eq!(log(&ws, cx)[1..], [Line::User("hey".into()), sys(&last)]);
    assert!(dictation_off(&last), "it has the button too");
}

/// Why Live went deaf is behind Copy Details.
#[gpui::test]
fn lives_other_errors_can_be_copied(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-deaf-details");
    let (ws, cx) = open(cx);
    live(&ws, cx);
    let error = "(recognition error: No asset [kLSRErrorDomain 102])";
    for _ in 0..DEAF_AFTER {
        hears(&ws, error, true, cx);
    }
    assert_eq!(log(&ws, cx), [sys(LIVE_DEAF)]);
    let at = cx.debug_bounds("error-details-0").expect("Copy Details");
    cx.simulate_click(at.center(), Modifiers::default());
    cx.run_until_parked();
    let copied = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
    assert!(copied.contains("kLSRErrorDomain 102"), "{copied}");
}

/// The composer's microphone with Dictation off: what to do, once.
#[gpui::test]
fn a_recording_with_dictation_off_says_what_to_do(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-recording-off");
    let (ws, cx) = open(cx);
    for _ in 0..2 {
        let (tx, rx) = async_channel::unbounded();
        ws.update(cx, |ws, cx| ws.dictate(None, rx, cx));
        tx.send_blocking(Transcript { text: OFF.into(), is_final: true }).unwrap();
        cx.run_until_parked();
    }
    assert_eq!(log(&ws, cx), [sys(RECORDING_DICTATION_OFF)]);
    assert!(cx.debug_bounds("open-settings-0").is_some());
}

/// A silence as it starts neither counts nor hides the errors around it.
#[gpui::test]
fn quick_silences_between_errors_dont_keep_live_on(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-silences");
    let (ws, cx) = open(cx);
    for (n, text) in [(1, FAILED), (1, SILENCE), (2, FAILED), (2, SILENCE)] {
        // (No recognizer starts in tests, which ends Live: on again.)
        let before = errors(&ws, cx);
        live(&ws, cx);
        ws.update(cx, |ws, _| ws.live_errors = before);
        hears(&ws, text, true, cx);
        assert_eq!(errors(&ws, cx), n, "{text}");
    }
    live(&ws, cx);
    ws.update(cx, |ws, cx| {
        ws.live_errors = 2;
        ws.chat.update(cx, |c, _| c.agent_log.clear());
    });
    hears(&ws, FAILED, true, cx);
    assert_eq!(log(&ws, cx), [sys(LIVE_DEAF)]);
}

/// One that listened for a while, however it ended, and words heard start
/// the count again: the next error is the first.
#[gpui::test]
fn a_late_error_silence_and_words_start_the_count_again(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-late");
    let (ws, cx) = open(cx);
    let two = |cx: &mut VisualTestContext| {
        live(&ws, cx);
        ws.update(cx, |ws, _| ws.live_errors = DEAF_AFTER - 1);
    };
    let started = |ago: std::time::Duration, cx: &mut VisualTestContext| ws.update(cx, |ws, _| ws.live_heard_from = std::time::Instant::now().checked_sub(ago));
    two(cx);
    started(QUICK_ERROR, cx);
    hears(&ws, FAILED, true, cx);
    assert_eq!((errors(&ws, cx), waits(&ws, cx)), (0, true), "late: Live goes on");
    started(QUICK_ERROR / 2, cx);
    hears(&ws, FAILED, true, cx);
    assert_eq!(errors(&ws, cx), 1);
    two(cx);
    hears(&ws, "words", false, cx);
    assert_eq!(errors(&ws, cx), 0);
    ws.update(cx, |ws, cx| ws.set_agent_text("", cx));
    // However it ended: after a while it had worked.
    for text in [SILENCE, ""] {
        two(cx);
        started(QUICK_ERROR, cx);
        asked();
        hears(&ws, text, true, cx);
        assert_eq!(errors(&ws, cx), 0, "{text}");
        assert!(asked(), "it listens again at once: {text}");
    }
}

/// After an error it listens again, a second later; never once Live is
/// off, however it ended, nor when its window has gone.
#[gpui::test]
fn it_listens_again_after_a_moment_and_never_after_live(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-wait");
    let mut second = cx.clone();
    let (ws, cx) = open(cx);
    let moment = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(AFTER_AN_ERROR);
        cx.run_until_parked();
    };
    live(&ws, cx);
    asked();
    hears(&ws, FAILED, true, cx);
    cx.executor().advance_clock(AFTER_AN_ERROR / 2);
    cx.run_until_parked();
    assert!(!asked() && waits(&ws, cx), "not at once");
    moment(cx);
    assert!(asked(), "after a moment");
    type End = fn(&mut Workspace, &mut Context<Workspace>);
    let ends: [(&str, End); 3] = [
        ("turned off", |ws, cx| ws.stop_live(cx)),
        ("a lock", |ws, cx| {
            ws.stop_ai_for_a_lock(cx);
        }),
        ("another AI", |ws, cx| ws.switch_provider_to(Provider::OpenRouter, cx)),
    ];
    for (how, end) in ends {
        live(&ws, cx);
        hears(&ws, FAILED, true, cx);
        // (Its first error: it's `end` that ends Live, not the third one.)
        assert_eq!((errors(&ws, cx), waits(&ws, cx)), (1, true), "{how}");
        ws.update(cx, end);
        assert!(!ws.read_with(cx, |ws, _| ws.live_on || ws.live_again.is_some()), "{how}");
        moment(cx);
        moment(cx);
        assert!(!asked() && !ws.read_with(cx, |ws, _| ws.live_on), "{how}");
    }
    let log = log(&ws, cx);
    assert_eq!(log.iter().filter(|l| **l == sys(LIVE_LOCKED)).count(), 1, "{log:?}");
    assert!(!log.contains(&sys(LIVE_DEAF)), "{log:?}");
    // What the failed one still says, late, is nobody's.
    live(&ws, cx);
    let old = ws.read_with(cx, |ws, _| ws.live_gen);
    hears(&ws, FAILED, true, cx);
    ws.update(cx, |ws, cx| assert!(!ws.live_heard(old, Transcript { text: "late".into(), is_final: true }, cx)));
    ws.update(cx, |ws, cx| ws.stop_live(cx));
    let (other, ocx) = second.add_window_view(|window, cx| Workspace::new_window_in(None, window, cx));
    live(&other, ocx);
    hears(&other, FAILED, true, ocx);
    assert!(waits(&other, ocx));
    let gone = other.downgrade();
    drop(other);
    ocx.update(|window, _| window.remove_window());
    ocx.run_until_parked();
    assert!(gone.upgrade().is_none(), "the window's gone");
    asked();
    moment(cx);
    assert!(!asked());
}

/// Its recognizer can't start again: said once, with the reason if it's
/// one to do something about.
#[gpui::test]
fn live_that_cant_listen_again_says_why(cx: &mut TestAppContext) {
    use crate::mic::failed;
    use learning_skills_speech::SpeechError as E;
    assert_eq!(cant_listen(&failed(&E::Backend("busy".into()), "en-US")), LIVE_CANT_LISTEN);
    assert_eq!(cant_listen(&failed(&E::NotAuthorized, "en-US")), format!("Live is off. {}", crate::app::MIC_FAILED));
    assert!(cant_listen(&failed(&E::NoModel, "en-US")).starts_with("Live is off. Whisper"));
    let _g = persistence::held_test_dir("chat-lines-again-live");
    let (ws, cx) = open(cx);
    live(&ws, cx);
    hears(&ws, "", true, cx);
    assert_eq!(log(&ws, cx), [sys(LIVE_CANT_LISTEN)]);
}

/// Claude Code goes away by itself while Live only listens: it says so,
/// once, and what's in the field stays.
#[gpui::test]
fn claude_code_that_closes_ends_live(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-closed");
    let (ws, cx) = open(cx);
    let (tx, rx) = async_channel::unbounded();
    let session = crate::live::LiveSession::spawn(std::path::Path::new("/bin/cat"), std::path::Path::new("none.json"), crate::web_pages::Web::Off, tx.clone()).unwrap();
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| c.provider = Provider::Claude);
        ws.live_on = true;
        ws.live_session = Some(session.into());
        ws.set_agent_text("kept", cx);
        ws.spawn_live_claude_pump(rx, cx);
    });
    drop(tx);
    // Its reader lets go once the program has ended.
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while ws.read_with(cx, |ws, _| ws.live_on) && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.executor().advance_clock(Workspace::LIVE_POLL);
        cx.run_until_parked();
    }
    assert_eq!(log(&ws, cx), [sys(&with_words_left(LIVE_CLOSED, "kept"))]);
    assert_eq!(ws.read_with(cx, |ws, cx| ws.agent_text(cx)), "kept");
}

/// Live's greeting is a line of its own: the answer the chat ended with
/// stays as it was. What comes after it is the greeting's.
#[gpui::test]
fn lives_greeting_leaves_the_last_answer_alone(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-greeting");
    let (ws, cx) = open(cx);
    let (tx, rx) = async_channel::unbounded();
    let before = [Line::User("q".into()), Line::Assistant("Use it cold.".into())];
    ws.update(cx, |ws, cx| {
        ws.chat.update(cx, |c, _| {
            c.provider = Provider::Claude;
            c.agent_log = before.to_vec();
        });
        ws.live_on = true;
        ws.spawn_live_claude_pump(rx, cx);
    });
    for t in ["Hi, ", "I'm listening."] {
        tx.send_blocking(crate::live::LiveEvent::AssistantText(t.into())).unwrap();
        cx.executor().advance_clock(Workspace::LIVE_POLL);
        cx.run_until_parked();
    }
    let log = log(&ws, cx);
    assert_eq!((&log[..2], &log[2..]), (&before[..], &[Line::Assistant("Hi, I'm listening.".into())][..]));
}

/// A recording's error is kept as it came and drawn in plain words, with
/// itself behind Copy Details; one that only heard nothing says nothing.
#[gpui::test]
fn a_recordings_error_reads_plainly(cx: &mut TestAppContext) {
    let _g = persistence::held_test_dir("chat-lines-recording");
    let (ws, cx) = open(cx);
    for text in ["(recognition error: No speech detected)", "(recognition error: 1101)"] {
        let (tx, rx) = async_channel::unbounded();
        ws.update(cx, |ws, cx| ws.dictate(None, rx, cx));
        tx.send_blocking(Transcript { text: text.into(), is_final: true }).unwrap();
        cx.run_until_parked();
    }
    assert_eq!(log(&ws, cx), [sys("(recognition error: 1101)")]);
    let at = cx.debug_bounds("error-details-0").expect("Copy Details");
    cx.simulate_click(at.center(), Modifiers::default());
    cx.run_until_parked();
    assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some("(recognition error: 1101)"));
}
