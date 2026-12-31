//! The assistants in the app (local-ai.md §4): a library with none
//! chosen, each way in without one, and the same order everywhere. A
//! temporary library each; nothing reaches a real program.

use super::Found;
use crate::agent_panel::Line;
use crate::app::{Provider, Workspace};
use crate::helper_check::CHOOSE_FIRST;
use gpui::{Entity, TestAppContext, VisualTestContext};

/// A brand-new library: the app's own first run says "none". The look and
/// the turn are taken first and let go last (`held_test_dir`).
pub(crate) fn guard(name: &str) -> impl Sized {
    let (look, turn) = (crate::design::theme_tests::hold_look(), crate::ai_ask::tests::turn());
    (crate::persistence::TestDir::new_library(&format!("assistants-{name}")), turn, look)
}

/// The app on a library whose saved assistant is `saved` (None: nothing saved).
pub(crate) fn open<'a>(cx: &'a mut TestAppContext, saved: Option<&str>) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    crate::persistence::write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    if let Some(s) = saved {
        crate::persistence::write_meta(crate::settings::AI_PROVIDER_KEY, s);
    }
    // Ollama and the AI on this Mac are never found: nothing answers here.
    crate::persistence::write_meta(crate::settings::AI_LOCAL_HOST_KEY, "");
    crate::persistence::write_meta(crate::settings::AI_OLLAMA_HOST_KEY, "http://127.0.0.1:9");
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

pub(crate) fn click(cx: &mut VisualTestContext, s: &str) {
    let s: &'static str = Box::leak(s.to_string().into_boxed_str());
    let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} isn't drawn"));
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    cx.run_until_parked();
}

fn top(cx: &mut VisualTestContext, s: &'static str) -> f32 {
    f32::from(cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} isn't drawn")).top())
}

fn provider(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> Provider {
    ws.read_with(cx, |ws, cx| ws.chat.read(cx).provider)
}

fn saved() -> Option<String> {
    crate::persistence::open().ok().and_then(|c| learning_skills_store::read_meta_in(&c, crate::settings::AI_PROVIDER_KEY))
}

/// A library of today, which never saved an assistant, opens with
/// Claude Code as before, and nothing is written for it.
#[gpui::test]
fn a_library_of_today_keeps_claude_code(cx: &mut TestAppContext) {
    let _g = guard("today");
    // Opened before, with a note of his: the welcome writes nothing.
    crate::persistence::write_meta(crate::welcome::META_KEY, "1");
    let (ws, cx) = open(cx, None);
    assert_eq!(provider(&ws, cx), Provider::Claude);
    assert!(cx.debug_bounds("agent-choose").is_none());
    assert_eq!(saved(), None);
}

/// None chosen: the panel has a row for each, and choosing one chooses
/// it, saved. (`ai_first_tests` has their words and marks.)
#[gpui::test]
fn the_panel_asks_once_and_the_choice_is_saved(cx: &mut TestAppContext) {
    let _g = guard("panel");
    let (ws, cx) = open(cx, None);
    assert_eq!(provider(&ws, cx), Provider::Nobody);
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.is_empty()), "nothing that reads as an error");
    let (ollama, claude, openrouter) = (top(cx, "choose-ollama"), top(cx, "choose-claude"), top(cx, "choose-openrouter"));
    assert!(ollama < claude && claude < openrouter, "{ollama} {claude} {openrouter}");
    click(cx, "choose-ollama");
    assert_eq!(provider(&ws, cx), Provider::Ollama);
    assert_eq!(saved().as_deref(), Some("ollama"));
    assert!(cx.debug_bounds("agent-choose").is_none(), "asked once");
}

/// Send without a choice: nothing is sent, his text stays, and it says
/// what to do (once, however often he presses it).
#[gpui::test]
fn send_without_a_choice_says_what_to_do(cx: &mut TestAppContext) {
    let _g = guard("send");
    let (ws, cx) = open(cx, None);
    for _ in 0..2 {
        ws.update(cx, |ws, cx| ws.set_agent_text("Hello?", cx));
        ws.update_in(cx, |ws, window, cx| ws.send_agent_message(window, cx));
        cx.run_until_parked();
    }
    // An empty panel lists them, with no error in it.
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.is_empty()));
    assert!(cx.debug_bounds("agent-choose").is_some());
    assert_eq!(ws.read_with(cx, |ws, cx| ws.agent_text(cx)), "Hello?");
    assert!(!ws.read_with(cx, |ws, cx| ws.chat.read(cx).busy()));
    let blocked = ws.read_with(cx, |ws, _| crate::helper_check::shown(&ws.helper, Provider::Nobody).send_blocked());
    assert_eq!(blocked.as_deref(), Some(CHOOSE_FIRST), "Send is dimmed, with why");
    // Asked from elsewhere (a quiz, Ask About, a tool): no turn either.
    let r = ws.update(cx, |ws, cx| ws.chat.update(cx, |c, cx| c.start_about(Vec::new(), "x".into(), None, None, cx)));
    assert!(r.is_err());
}

/// Live without a choice: it doesn't start, and says what to do.
#[gpui::test]
fn live_without_a_choice_says_what_to_do(cx: &mut TestAppContext) {
    let _g = guard("live");
    let (ws, cx) = open(cx, None);
    ws.update_in(cx, |ws, window, cx| ws.toggle_live(window, cx));
    cx.run_until_parked();
    assert!(!ws.read_with(cx, |ws, _| ws.live_on));
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.is_empty()));
    assert!(cx.debug_bounds("agent-choose").is_some());
    // In a chat, it's said there, once.
    for _ in 0..2 {
        ws.update(cx, |ws, cx| {
            ws.chat.update(cx, |c, _| if c.agent_log.is_empty() { c.agent_log.push(Line::User("Hi".into())) });
            ws.set_agent_text("Hello?", cx);
        });
        ws.update_in(cx, |ws, window, cx| ws.send_agent_message(window, cx));
        cx.run_until_parked();
    }
    let log = ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.clone());
    assert!(matches!(log.as_slice(), [Line::User(_), Line::Error(t)] if t == CHOOSE_FIRST), "{log:?}");
}

/// The model menu lists what's set up, each under its own name, and says
/// nothing of the others but "Set up another AI…".
#[gpui::test]
fn the_model_menu_lists_only_what_is_set_up(cx: &mut TestAppContext) {
    let _no_key = crate::openrouter::tests::fresh(None);
    let _g = guard("listed");
    crate::persistence::write_meta(crate::settings::AI_OLLAMA_HOST_KEY, "http://127.0.0.1:9");
    let (ws, cx) = open(cx, None);
    let has = |cx: &mut VisualTestContext, s: &'static str| cx.debug_bounds(s).is_some();
    let all = |cx: &mut VisualTestContext| ["ai-with-claude", "ai-with-ollama", "ai-with-local", "ai-with-openrouter", "ai-connect"].map(|s| has(cx, s));
    // The menu opened anew with `f` found.
    let show = |f: Found, cx: &mut VisualTestContext| {
        ws.update(cx, |ws, cx| {
            ws.assistants_found = f;
            ws.ai_header.models_menu = None;
            cx.notify();
        });
        cx.run_until_parked();
        click(cx, "ai-model-chip");
    };
    show(Found::default(), cx);
    assert_eq!(all(cx), [false, false, false, false, true], "nothing set up");
    show(Found { claude: false, ollama: true, local: false }, cx);
    assert_eq!(all(cx), [false, true, false, false, true], "only Ollama");
    show(Found { claude: true, ollama: false, local: true }, cx);
    assert_eq!(all(cx), [true, false, false, false, true], "LM Studio is there, but has no address yet");
    crate::persistence::write_meta(crate::settings::AI_LOCAL_HOST_KEY, "http://127.0.0.1:9");
    crate::persistence::write_meta(crate::settings::AI_OPENROUTER_MODEL_KEY, "some/model");
    show(Found { claude: true, ollama: true, local: true }, cx);
    assert_eq!(all(cx), [true, true, true, true, false], "all of them: nothing left to connect");
    // Its key removed; then one added, on the model it starts with.
    crate::persistence::write_meta(crate::settings_overlay::openrouter_settings::HAS_KEY, "0");
    show(Found { claude: true, ollama: true, local: true }, cx);
    assert_eq!(all(cx), [true, true, true, false, true]);
    crate::persistence::write_meta(crate::settings::AI_OPENROUTER_MODEL_KEY, "");
    crate::persistence::write_meta(crate::settings_overlay::openrouter_settings::HAS_KEY, "1");
    show(Found { claude: true, ollama: true, local: true }, cx);
    assert_eq!(all(cx), [true, true, true, true, false]);
    crate::persistence::write_meta(crate::settings::AI_LOCAL_HOST_KEY, "");
    show(Found { claude: true, ollama: true, local: true }, cx);
    click(cx, "ai-connect");
    assert!(ws.read_with(cx, |ws, _| ws.ai_header.models_menu.is_none()));
    assert!(has(cx, "setup-local"), "Settings is open, the ones not set up a click away");
}

/// The menu knows of a key added or removed in Settings without asking the
/// Keychain; one that wasn't read yet stays as it was known.
#[gpui::test]
fn a_key_added_or_removed_is_remembered(cx: &mut TestAppContext) {
    use crate::settings::Change;
    use crate::settings_overlay::SettingsHost;
    use crate::settings_overlay::openrouter_settings::used;
    let _no_key = crate::openrouter::tests::fresh(None);
    let _g = guard("key-remembered");
    let (ws, cx) = open(cx, None);
    // What Settings does after each (`key_changed`).
    let changed = |cx: &mut VisualTestContext| ws.update_in(cx, |ws, window, cx| ws.apply_setting(&Change::OpenRouterModel(String::new()), window, cx));
    assert!(!used());
    crate::openrouter::set_key("sk-or-test-0000").unwrap();
    changed(cx);
    assert!(used());
    crate::openrouter::as_at_start();
    changed(cx);
    assert!(used(), "not read yet");
    crate::openrouter::forget_key();
    changed(cx);
    assert!(!used());
}

/// Settings › AI and the model menu: the same rows, the same order.
#[gpui::test]
fn settings_and_the_model_menu_have_the_same_order(cx: &mut TestAppContext) {
    let _g = guard("order");
    let (ws, cx) = open(cx, None);
    ws.update(cx, |ws, _| ws.assistants_found = Found { claude: true, ollama: true, local: true });
    // Nothing answers there; it's listed by its address.
    crate::persistence::write_meta(crate::settings::AI_LOCAL_HOST_KEY, "http://127.0.0.1:9");
    click(cx, "ai-model-chip");
    let (local, ollama, claude) = (top(cx, "ai-with-local"), top(cx, "ai-with-ollama"), top(cx, "ai-with-claude"));
    assert!(ollama < local && local < claude, "the menu: {local} {ollama} {claude}");
    ws.update(cx, |ws, cx| {
        ws.ai_header.models_menu = None;
        // Settings looks by itself in the app, not in a test.
        ws.settings.assistants_found = ws.assistants_found;
        cx.notify();
    });
    ws.update_in(cx, |ws, window, cx| crate::settings_overlay::open_settings(ws, Some(crate::settings_overlay::Section::Ai), window, cx));
    cx.run_until_parked();
    click(cx, "menu-assistant");
    let (local, ollama, claude) = (top(cx, "provider-local"), top(cx, "provider-ollama"), top(cx, "provider-claude"));
    assert!(ollama < local && local < claude, "Settings' menu: {local} {ollama} {claude}");
    click(cx, "provider-claude");
    assert!(cx.debug_bounds("provider-claude-privacy").is_some(), "Claude Code's line about training");
    crate::settings_overlay::tests::pick(cx, "assistant", "provider-local");
    assert_eq!(provider(&ws, cx), Provider::Local);
    assert_eq!(saved().as_deref(), Some("local"));
}
