//! Which model Claude Code answers with (`claude_model`): on a temporary
//! library, with a made-up `claude`, never the real one.

use super::*;
use crate::agent_panel::{ClaudeEvent, Line};
use crate::app::{Provider, Workspace};
use crate::chat::RunEvent;
use crate::persistence::{TestDir, write_meta};
use crate::settings::{AI_CLAUDE_EFFORT_KEY, AI_CLAUDE_MODEL_KEY, AI_OLLAMA_HOST_KEY, AI_PROVIDER_KEY, Settings};
use gpui::{Entity, TestAppContext, VisualTestContext};
use serde_json::json;

fn saved() -> Settings {
    crate::persistence::open().map(|c| Settings::load_in(&c)).unwrap()
}

fn chosen(model: &str, effort: &str) -> Choice {
    Choice { model: model.into(), effort: effort.into() }
}

#[test]
fn a_typed_name_is_checked() {
    for ok in ["", "haiku", "claude-haiku-5-5", "us.anthropic.claude-haiku-5-5-20261007-v1:0", "claude-sonnet-5-6[1m]", "arn:aws:bedrock:eu-west-1:1:x/y"] {
        assert_eq!(check(&format!(" {ok} ")).as_deref(), Ok(ok));
    }
    // Never an option, a second argument or anything unseen.
    for bad in ["--dangerously-skip-permissions", "-p", "haiku --tools Bash", "ha\u{ef}ku", "a\nb", "a;b", "$(x)", "[1m]"] {
        assert!(check(bad).is_err(), "{bad}");
    }
    assert!(check(&"a".repeat(201)).is_err());
}

#[test]
fn a_full_name_reads_as_its_family_and_version() {
    for (id, want) in [
        ("claude-haiku-5-5", "Haiku 5.5"),
        ("claude-haiku-4-5-20251001", "Haiku 4.5"),
        ("us.anthropic.claude-haiku-5-5-20261007-v1:0", "Haiku 5.5"),
        ("claude-sonnet-5-6[1m]", "Sonnet 5.6"),
        ("claude-sonnet-5", "Sonnet 5"),
        ("claude-3-5-haiku-20241022", "claude-3-5-haiku-20241022"),
        ("my-own-model", "my-own-model"),
        ("claude-", "claude-"),
    ] {
        assert_eq!(answered(id), want);
    }
    assert_eq!((label("haiku"), label("claude-haiku-5-5")), ("Haiku".into(), "Haiku 5.5".into()));
}

/// Another model than the chosen one is named; a full name fits its short
/// one; what can't be told apart isn't claimed.
#[test]
fn another_model_than_the_chosen_one_is_said() {
    for (by, model, want) in [
        ("claude-haiku-5-5", "opus", "You chose Opus, but Haiku 5.5 answered"),
        ("claude-sonnet-5-6", "claude-opus-5-6", "You chose Opus 5.6, but Sonnet 5.6 answered"),
        ("claude-fable-5-2", "opus[1m]", "You chose opus[1m], but Fable 5.2 answered"),
        ("claude-opus-5-6", "opus", ""),
        ("us.anthropic.claude-haiku-5-5-20261007-v1:0", "haiku", ""),
        ("claude-3-5-haiku-20241022", "haiku", ""),
        ("claude-haiku-5-5-20261007", "claude-haiku-5-5", ""),
        ("claude-sonnet-5-6", "claude-sonnet-5-6[1m]", ""),
        ("claude-sonnet-4-20250514", "claude-sonnet-4-0", ""),
        ("claude-sonnet-5-6", "opusplan", ""),
        ("my-own-model", "opus", ""),
        ("claude-haiku-5-5", "", ""),
    ] {
        assert_eq!(under(by, &chosen(model, "")).unwrap_or_default(), want, "{by} for {model}");
    }
}

#[test]
fn the_stream_says_who_answered() {
    let line = |model: &str, parent: serde_json::Value| json!({ "type": "assistant", "parent_tool_use_id": parent, "message": { "model": model } });
    assert_eq!(of_line(&line("claude-haiku-5-5", json!(null))), Some("claude-haiku-5-5"));
    assert_eq!(of_line(&line("<synthetic>", json!(null))), None, "Claude Code's own words");
    assert_eq!(of_line(&line("claude-haiku-5-5", json!("t1"))), None, "a subagent's");
    assert_eq!(of_line(&json!({ "type": "system", "subtype": "init", "model": "claude-opus-5-6" })), None, "asked for, not answered");
}

/// What isn't right in the library never reaches the command.
#[test]
fn a_saved_choice_is_checked_as_it_is_read() {
    let _dir = TestDir::new("claude-model-saved");
    assert!(now().is_own());
    write_meta(AI_CLAUDE_MODEL_KEY, "--mcp-config=/tmp/x");
    write_meta(AI_CLAUDE_EFFORT_KEY, "ultracode");
    assert!(now().is_own());
    write_meta(AI_CLAUDE_MODEL_KEY, "haiku");
    write_meta(AI_CLAUDE_EFFORT_KEY, "medium");
    assert_eq!(now(), chosen("haiku", "medium"));
}

/// A `claude` that writes its arguments down and answers as Haiku.
fn fake(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("lsx-claude-model-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("claude");
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}/args'\necho '{{\"type\":\"assistant\",\"message\":{{\"model\":\"claude-haiku-5-5\",\"content\":[]}},\"parent_tool_use_id\":null}}'\necho '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}}'\n",
        dir.display()
    );
    std::fs::write(&f, script).unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    (dir, f)
}

fn after(dir: &std::path::Path, flag: &str) -> Option<String> {
    let args = std::fs::read_to_string(dir.join("args")).unwrap();
    let args: Vec<&str> = args.lines().collect();
    args.iter().position(|a| *a == flag).map(|i| args[i + 1].to_string())
}

/// A typed turn and Live are told the choice; with none, neither flag is
/// there, as before there was a choice.
#[test]
fn a_typed_turn_and_live_are_told_the_choice() {
    let _data = TestDir::new("claude-model-runs");
    let (dir, f) = fake("runs");
    let typed = |c: Choice| {
        let g = f.clone();
        let prompts = crate::chat::Prompts { fresh: "hi".into(), turn: None };
        let rx = crate::chat::run_claude(move || Some(g), dir.clone(), prompts, Default::default(), crate::web_pages::Web::Off, c);
        let mut by = Vec::new();
        while let Ok(ev) = rx.recv_blocking() {
            if let RunEvent::AnsweredBy(m) = ev {
                by.push(m);
            }
        }
        assert_eq!(by, ["claude-haiku-5-5"]);
        (after(&dir, "--model"), after(&dir, "--effort"))
    };
    assert_eq!(typed(Choice::default()), (None, None));
    assert_eq!(typed(chosen("haiku", "")), (Some("haiku".into()), None));
    assert_eq!(typed(chosen("", "high")), (None, Some("high".into())));
    assert_eq!(typed(chosen("claude-haiku-5-5", "medium")), (Some("claude-haiku-5-5".into()), Some("medium".into())));
    let live = || {
        let _ = std::fs::remove_file(dir.join("args"));
        let (tx, rx) = async_channel::unbounded();
        let s = crate::live::LiveSession::spawn(&f, &dir.join("mcp.json"), crate::web_pages::Web::Off, tx).unwrap();
        assert!(rx.recv_blocking().is_ok(), "it ran");
        drop(s);
        (after(&dir, "--model"), after(&dir, "--effort"))
    };
    assert_eq!(live(), (None, None));
    write_meta(AI_CLAUDE_MODEL_KEY, "sonnet");
    write_meta(AI_CLAUDE_EFFORT_KEY, "low");
    assert_eq!(live(), (Some("sonnet".into()), Some("low".into())));
    let _ = std::fs::remove_dir_all(&dir);
}

fn open(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext) {
    write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    write_meta(AI_PROVIDER_KEY, "claude");
    // Nothing answers there.
    write_meta(AI_OLLAMA_HOST_KEY, "http://127.0.0.1:9");
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(|window, cx| Workspace::new_in(window, cx));
    ws.update(cx, |ws, cx| {
        ws.agent_open = true;
        cx.notify();
    });
    cx.run_until_parked();
    (ws, cx)
}

fn bounds(cx: &mut VisualTestContext, s: &str) -> Option<gpui::Bounds<gpui::Pixels>> {
    cx.debug_bounds(Box::leak(s.to_string().into_boxed_str()))
}

fn pick(cx: &mut VisualTestContext, item: &str) {
    // Its AI's row opens the side menu it's in.
    let with = if item.contains("openrouter") { "ai-with-openrouter" } else { "ai-with-claude" };
    for s in ["ai-model-chip", with, item] {
        let b = bounds(cx, s).unwrap_or_else(|| panic!("{s} isn't drawn"));
        cx.simulate_click(b.center(), gpui::Modifiers::none());
        cx.run_until_parked();
    }
}

fn turn(ws: &Entity<Workspace>, cx: &mut VisualTestContext, ask: &str, events: Vec<RunEvent>) {
    let (tx, rx) = async_channel::unbounded();
    ws.update_in(cx, |ws, window, cx| {
        ws.chat.update(cx, |c, _| c.fake_runs.push_back(rx));
        ws.set_agent_text(ask, cx);
        ws.send_agent_message(window, cx);
    });
    for e in events {
        tx.send_blocking(e).unwrap();
    }
    tx.send_blocking(RunEvent::Done).unwrap();
    cx.run_until_parked();
}

fn said(text: &str, by: &str) -> Vec<RunEvent> {
    vec![
        RunEvent::AnsweredBy(by.into()),
        RunEvent::Claude(ClaudeEvent::Delta(text.into())),
        RunEvent::Claude(ClaudeEvent::Result { text: text.into(), is_error: false, session: None, resume_failed: false }),
    ]
}

/// The words under each answer, in the chat's order.
fn under_answers(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<Option<String>> {
    ws.read_with(cx, |ws, cx| {
        let c = ws.chat.read(cx);
        c.agent_log.iter().enumerate().filter(|(_, l)| matches!(l, Line::Assistant(_))).map(|(i, _)| c.line_notes.get(&i).cloned()).collect()
    })
}

/// Picked in the menu in the middle of a chat: saved, named on the button,
/// and the chat goes on with everything said before. No answer has a name
/// under it, nor when the chat is opened again.
#[gpui::test]
fn the_model_changes_in_the_middle_of_a_chat(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("claude-model-menu");
    let (ws, cx) = open(cx);
    turn(&ws, cx, "What is a zebrafish?", said("A striped fish.", "claude-opus-5-6"));
    assert_eq!(under_answers(&ws, cx), [None], "Claude Code's own choice: as before");
    let chat = ws.read_with(cx, |ws, cx| ws.chat.read(cx).current_chat);

    pick(cx, "ai-model-claude-1");
    assert_eq!((saved().provider, saved().claude_model.as_str()), (Provider::Claude, "haiku"));
    assert_eq!(ws.read_with(cx, |ws, _| ws.ai_header.model.clone()), "haiku", "the button names it");
    turn(&ws, cx, "And its colours?", said("Blue and gold.", "claude-haiku-5-5"));
    let (prompt, after) = ws.read_with(cx, |ws, cx| (ws.chat.read(cx).prompts.last().cloned().unwrap(), ws.chat.read(cx).current_chat));
    assert!(prompt.contains("What is a zebrafish?") && prompt.contains("A striped fish."), "{prompt}");
    assert_eq!(after, chat, "the same chat");
    assert_eq!(under_answers(&ws, cx), [None, None], "the button has the name");
    let i = ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.iter().rposition(|l| matches!(l, Line::Assistant(_))).unwrap());
    assert!(bounds(cx, &format!("agent-note-{i}")).is_none(), "and no room is left for it");
    ws.update_in(cx, |ws, window, cx| {
        ws.new_chat(window, cx);
        ws.open_chat(chat.unwrap(), window, cx);
    });
    cx.run_until_parked();
    assert_eq!(under_answers(&ws, cx), [None, None], "an older chat");

    // Back to its own choice.
    pick(cx, "ai-model-claude");
    assert_eq!(saved().claude_model, "");
    assert_eq!(ws.read_with(cx, |ws, _| ws.ai_header.model.clone()), "");
}

/// Opus chosen, Haiku answers: under the answer, in one line.
#[gpui::test]
fn a_typed_answer_by_another_model_says_so(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("claude-model-another");
    write_meta(AI_CLAUDE_MODEL_KEY, "opus");
    let (ws, cx) = open(cx);
    turn(&ws, cx, "Hello?", said("Hi.", "claude-haiku-5-5"));
    assert_eq!(under_answers(&ws, cx), [Some("You chose Opus, but Haiku 5.5 answered".into())]);
    let i = ws.read_with(cx, |ws, cx| *ws.chat.read(cx).line_notes.keys().next().unwrap());
    assert!(bounds(cx, &format!("agent-note-{i}")).is_some(), "it's drawn");
}

#[gpui::test]
fn a_chosen_effort_puts_nothing_under_the_answer(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("claude-model-effort");
    write_meta(AI_CLAUDE_EFFORT_KEY, "medium");
    let (ws, cx) = open(cx);
    turn(&ws, cx, "Hello?", said("Hi.", "claude-opus-5-6"));
    assert_eq!(under_answers(&ws, cx), [None]);
}

/// A model the account can't use: plain words, and no model named.
#[gpui::test]
fn a_model_that_can_t_be_used_is_said_plainly(cx: &mut TestAppContext) {
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("claude-model-missing");
    write_meta(AI_CLAUDE_MODEL_KEY, "nonsense-9");
    let (ws, cx) = open(cx);
    let health = crate::claude_health::health_of(&[
        json!({ "type": "system", "subtype": "init", "mcp_servers": [{ "name": crate::claude_health::OUR_SERVER, "status": "connected" }] }),
        json!({ "type": "assistant", "error": "model_not_found", "message": { "model": "<synthetic>" } }),
        json!({ "type": "result", "is_error": true }),
    ]);
    let raw = "There's an issue with the selected model (nonsense-9). Run --model to pick a different model.";
    let phone = ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.subscribe()));
    turn(&ws, cx, "Hello?", vec![
        RunEvent::Health { state: health.state(), structured: health.structured() },
        RunEvent::Claude(ClaudeEvent::Result { text: raw.into(), is_error: true, session: None, resume_failed: false }),
    ]);
    let log = ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.clone());
    assert!(log.iter().any(|l| matches!(l, Line::Error(t) if t == crate::claude_health::NO_SUCH_MODEL)), "{log:?}");
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).line_notes.is_empty()));
    let told: Vec<String> = std::iter::from_fn(|| phone.try_recv().ok()).filter_map(|e| if let crate::chat::TurnEvent::Error(t) = e { Some(t) } else { None }).collect();
    assert_eq!(told, [crate::claude_health::NO_SUCH_MODEL], "the phone's words too");
}

/// Live: our words once, never Claude Code's own beside them. Another
/// error's words stay: they may be all there is.
#[test]
fn live_says_it_once() {
    let line = |error: &str| json!({ "type": "assistant", "error": error, "message": { "model": "<synthetic>", "content": [{ "type": "text", "text": "Run --model" }] } });
    assert!(crate::live::parse_events(&line("model_not_found")).is_empty());
    assert_eq!(crate::live::parse_events(&line("server_error")).len(), 1);
    // The turn's end brings ours, and only once.
    let mut h = crate::claude_health::Health::default();
    let mut said = Vec::new();
    for v in [line("model_not_found"), json!({ "type": "result", "is_error": true, "api_error_status": 404, "result": "Run --model" }), json!({ "type": "result", "is_error": false, "result": "ok" })] {
        said.extend(crate::live::health_events(&mut h, &v).0);
    }
    assert!(matches!(&said[..], [crate::live::LiveEvent::Error(e)] if e == crate::claude_health::NO_SUCH_MODEL), "{} said", said.len());
}

/// By the keys alone: typing finds the AI, → opens its models, Return
/// picks one.
#[gpui::test]
fn the_keys_pick_a_model(cx: &mut TestAppContext) {
    let _no_key = crate::openrouter::tests::fresh(None);
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("claude-model-keys");
    write_meta(crate::settings::AI_OPENROUTER_MODEL_KEY, crate::openrouter::MODELS[0].0);
    let (ws, cx) = open(cx);
    let chip = bounds(cx, "ai-model-chip").unwrap();
    cx.simulate_click(chip.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    cx.simulate_keystrokes("o p e n r");
    assert!(bounds(cx, "ai-with-openrouter-lit").is_some());
    cx.simulate_keystrokes("right");
    assert!(bounds(cx, "ai-model-openrouter-lit").is_some(), "its first model");
    cx.simulate_keystrokes("left");
    assert!(bounds(cx, "ai-model-openrouter").is_none() && bounds(cx, "ai-models-menu").is_some(), "only the side menu closed");
    // Round from the first to the last.
    cx.simulate_keystrokes("right up enter");
    cx.run_until_parked();
    assert_eq!((saved().provider, saved().openrouter_model.as_str()), (Provider::OpenRouter, crate::openrouter::MODELS.last().unwrap().0));
    assert!(ws.read_with(cx, |ws, _| ws.ai_header.models_menu.is_none()));
}

/// The chosen AI is ticked, its model beside its name; the others have
/// neither.
#[gpui::test]
fn the_menu_names_the_chosen_model(cx: &mut TestAppContext) {
    let _no_key = crate::openrouter::tests::fresh(None);
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("claude-model-beside");
    write_meta(crate::settings::AI_OPENROUTER_MODEL_KEY, crate::openrouter::MODELS[0].0);
    let (_ws, cx) = open(cx);
    let show = |cx: &mut VisualTestContext| {
        let chip = bounds(cx, "ai-model-chip").unwrap();
        cx.simulate_click(chip.center(), gpui::Modifiers::none());
        cx.run_until_parked();
        ["ai-with-claude-checked", "ai-with-claude-beside", "ai-with-openrouter-checked", "ai-with-openrouter-beside"].map(|s| bounds(cx, s).is_some())
    };
    assert_eq!(show(cx), [true, true, false, false]);
    assert!(bounds(cx, "ai-model-claude").is_none(), "its models are in the side menu");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    pick(cx, "ai-model-openrouter");
    assert_eq!(show(cx), [false, false, true, true]);
    use crate::ai_panel_header::beside;
    assert_eq!(beside(Provider::Claude, "").as_deref(), Some("Own choice"));
    assert_eq!(beside(Provider::Claude, "haiku").as_deref(), Some("Haiku"));
    assert_eq!(beside(Provider::Ollama, "qwen3:8b").as_deref(), Some("qwen3:8b"));
    assert_eq!(beside(Provider::Local, ""), None);
}

/// OpenRouter's models are in the same menu; one typed in Settings is
/// listed after them.
#[gpui::test]
fn openrouter_s_models_are_in_the_menu(cx: &mut TestAppContext) {
    let _no_key = crate::openrouter::tests::fresh(None);
    let _look = crate::design::theme_tests::hold_look();
    let _dir = TestDir::new("claude-model-openrouter");
    write_meta(crate::settings::AI_OPENROUTER_MODEL_KEY, crate::openrouter::MODELS.last().unwrap().0);
    let (ws, cx) = open(cx);
    // Not chosen: no "Other model", which would have to switch to it.
    let chip = bounds(cx, "ai-model-chip").unwrap();
    cx.simulate_click(chip.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let row = bounds(cx, "ai-with-openrouter").unwrap();
    cx.simulate_click(row.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(bounds(cx, "ai-model-openrouter").is_some() && bounds(cx, "ai-openrouter-other").is_none());
    cx.simulate_keystrokes("escape escape");
    cx.run_until_parked();
    pick(cx, "ai-model-openrouter");
    assert_eq!((saved().provider, saved().openrouter_model.as_str()), (Provider::OpenRouter, "anthropic/claude-haiku-5.5"));
    assert_eq!(saved().claude_model, "", "Claude Code's stays its own");
    assert_eq!(ws.read_with(cx, |ws, _| ws.ai_header.model.clone()), "anthropic/claude-haiku-5.5");
    write_meta(crate::settings::AI_OPENROUTER_MODEL_KEY, "some/other-model");
    pick(cx, &format!("ai-model-openrouter-{}", crate::openrouter::MODELS.len()));
    assert_eq!(saved().openrouter_model, "some/other-model");
    // Any other is typed in Settings.
    pick(cx, "ai-openrouter-other");
    assert!(ws.read_with(cx, |ws, _| ws.ai_header.models_menu.is_none()));
    assert!(bounds(cx, "openrouter-models-link").is_some(), "Settings is open at the exact name, under More");
}
