//! The AI panel's first screens: the rows and their marks, what an empty
//! chat says once an AI is chosen, and the line under the field. Nothing
//! reaches a real program.

use super::*;
// (`super`'s `gpui::*` has a `test` of its own.)
use core::prelude::v1::test;
use crate::assistants::app_tests::{click, guard, open};
use crate::settings::{AI_OLLAMA_HOST_KEY, AI_OLLAMA_MODEL_KEY, OllamaModel};
use gpui::{Entity, TestAppContext, VisualTestContext};

fn look_is(claude: Helper, ollama: Helper, local: Helper) -> Option<Look> {
    Some(Look { claude, ollama, local })
}

fn nothing() -> Option<Look> {
    look_is(Helper::ClaudeMissing, Helper::OllamaNotRunning, Helper::LocalNoAddress)
}

/// The rows as drawn with `found` and `first`: whose, what's beside the
/// name, the line, a Mac or not.
fn drawn(ws: &Entity<Workspace>, found: Found, first: First, cx: &mut VisualTestContext) -> Vec<DrawnRow> {
    ws.update(cx, |ws, cx| {
        ws.assistants_found = found;
        ws.ai_header.first = first;
        cx.notify();
    });
    DRAWN.with(|d| d.borrow_mut().clear());
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    let mut all = DRAWN.with(|d| d.borrow().clone());
    // (One frame's worth, however often it was drawn.)
    let mut seen = Vec::new();
    all.retain(|r| !seen.contains(&r.0) && { seen.push(r.0); true });
    all
}

/// Nobody claims "Ready" by being installed.
#[test]
fn a_mark_claims_no_more_than_is_known() {
    let first = |look, openrouter| First { look, openrouter, ..First::default() };
    let of = |p, l, goes| mark(p, Found::default(), &first(l, false), goes);
    let claude = |h| look_is(h, Helper::OllamaNotRunning, Helper::LocalNoAddress);
    for (h, want) in [
        (Helper::Ready, Mark::Ready),
        (Helper::ClaudeUnsure, Mark::Installed),
        (Helper::ClaudeSignedOut, Mark::SetUp),
        (Helper::ClaudeOnlyInSettings, Mark::SetUp),
        (Helper::ClaudeMissing, Mark::SetUp),
    ] {
        assert_eq!(of(Provider::Claude, claude(h.clone()), Goes::Here), Some(want), "{h:?}");
    }
    let ollama = |h| look_is(Helper::ClaudeMissing, h, Helper::LocalNoAddress);
    assert_eq!(of(Provider::Ollama, ollama(Helper::Ready), Goes::Here), Some(Mark::Ready));
    assert_eq!(of(Provider::Ollama, ollama(Helper::Ready), Goes::Cloud), Some(Mark::Installed), "its own sign-in isn't known");
    assert_eq!(of(Provider::Ollama, ollama(Helper::OllamaNoModel("m".into())), Goes::Here), Some(Mark::SetUp));
    assert_eq!(of(Provider::Ollama, ollama(Helper::OllamaNotRunning), Goes::Here), Some(Mark::SetUp));
    let there = Found { ollama: true, ..Found::default() };
    assert_eq!(mark(Provider::Ollama, there, &first(ollama(Helper::OllamaNotRunning), false), Goes::Here), Some(Mark::NotRunning), "installed, only closed");
    assert_eq!(of(Provider::Ollama, ollama(Helper::Unknown), Goes::Address), None, "not asked");
    let local = |h| look_is(Helper::ClaudeMissing, Helper::OllamaNotRunning, h);
    assert_eq!(of(Provider::Local, local(Helper::Ready), Goes::Here), Some(Mark::Ready));
    assert_eq!(of(Provider::Local, local(Helper::LocalNotRunning), Goes::Here), Some(Mark::NotRunning), "its address is saved");
    assert_eq!(of(Provider::Local, local(Helper::LocalNoAddress), Goes::Here), Some(Mark::SetUp));
    assert_eq!(of(Provider::Local, local(Helper::LocalNoModel), Goes::Here), Some(Mark::SetUp));
    assert_eq!(mark(Provider::OpenRouter, Found::default(), &first(None, true), Goes::Here), Some(Mark::KeySaved), "a key isn't known to work");
    assert_eq!(mark(Provider::OpenRouter, Found::default(), &first(None, false), Goes::Here), Some(Mark::SetUp));
    for p in [Provider::Claude, Provider::Ollama, Provider::Local] {
        assert_eq!(mark(p, Found::default(), &first(None, false), Goes::Here), None, "nothing said before it's looked");
    }
}

#[test]
fn an_empty_chat_says_ready_only_where_it_s_known() {
    let t = |p, h, goes| title(p, crate::helper_check::provider_name(p), &h, goes);
    assert_eq!(t(Provider::Claude, Helper::Ready, Goes::Here), "Claude Code is ready");
    assert_eq!(t(Provider::Ollama, Helper::Ready, Goes::Here), "Ollama is ready");
    assert_eq!(t(Provider::Local, Helper::Ready, Goes::Here), "Other AI app is ready");
    for (p, h, goes) in [
        (Provider::OpenRouter, Helper::Ready, Goes::Here),
        (Provider::Ollama, Helper::Ready, Goes::Cloud),
        (Provider::Ollama, Helper::Unknown, Goes::Address),
        (Provider::Claude, Helper::ClaudeUnsure, Goes::Here),
        (Provider::Claude, Helper::Checking, Goes::Here),
    ] {
        assert!(!t(p, h.clone(), goes).contains("ready"), "{p:?} {h:?}");
    }
}

/// Every AI, everywhere it's said: the same place.
#[test]
fn where_the_text_goes_is_said_the_same_everywhere() {
    let all = |p, goes| [row_line(p, false, goes).to_string(), sentence(p, goes, "")];
    for (p, goes, word) in [
        (Provider::Claude, Goes::Here, "Anthropic"),
        (Provider::OpenRouter, Goes::Here, "OpenRouter"),
        (Provider::Local, Goes::Here, "on this Mac"),
        (Provider::Ollama, Goes::Here, "on this Mac"),
        (Provider::Ollama, Goes::Cloud, "oes to Ollama"),
        (Provider::Ollama, Goes::Address, "the computer at Ollama\u{2019}s address"),
        (Provider::Ollama, Goes::Untold, "except with"),
    ] {
        for words in all(p, goes) {
            assert!(words.contains(word), "{p:?} {goes:?}: {words}");
            if p == Provider::Ollama && matches!(goes, Goes::Cloud | Goes::Address) {
                assert!(!words.contains("this Mac"), "{words}");
            }
        }
    }
    assert!(row_line(Provider::Claude, true, Goes::Here).contains("Anthropic"));
    let claude = sentence(Provider::Claude, Goes::Here, "");
    assert!(claude.contains("used for training") && claude.contains("turn that off"));
    assert!(sentence(Provider::OpenRouter, Goes::Here, "").contains("company that runs the model"));
    assert_eq!(sentence(Provider::Local, Goes::Here, "http://127.0.0.1:1234"), "Your text goes to LM Studio, which you run on this Mac.");
}

/// The owner, 2026-12-31: under the field it scares people.
#[test]
fn the_line_under_the_field_names_no_company_and_no_place() {
    for p in [Provider::Claude, Provider::OpenRouter, Provider::Ollama, Provider::Local] {
        assert_eq!(under_field(p), "AI answers can be wrong", "{p:?}");
    }
    assert_eq!(under_field(Provider::Nobody), "Nothing is sent until you choose \u{b7} AI answers can be wrong");
}

/// At least one is here: a row for each with its mark, and the other
/// program behind "More ways to connect".
#[gpui::test]
fn who_should_help_you(cx: &mut TestAppContext) {
    let _g = guard("first-who");
    let (ws, cx) = open(cx, None);
    let here = Found { claude: true, ollama: true, local: false };
    let first = First { look: look_is(Helper::Ready, Helper::OllamaNotRunning, Helper::LocalNoAddress), openrouter: true, ..First::default() };
    let rows = drawn(&ws, here, first.clone(), cx);
    assert_eq!(
        rows,
        [
            (Provider::Ollama, Some("Not running"), "Free. Your text stays on this Mac.", true),
            (Provider::Claude, Some("Ready"), "Uses your Claude plan. Goes to Anthropic.", false),
            (Provider::OpenRouter, Some("Key saved"), "Pay per question. Goes to OpenRouter.", false),
        ]
    );
    assert!(cx.debug_bounds("agent-who").is_some() && cx.debug_bounds("agent-add").is_none());
    assert!(cx.debug_bounds("choose-local").is_none());
    click(cx, "choose-more");
    assert!(cx.debug_bounds("choose-local").is_some());
    click(cx, "choose-more");
    assert!(cx.debug_bounds("choose-local").is_none(), "and away again");
    // It's the one that's ready: not hidden.
    let rows = drawn(&ws, here, First { look: look_is(Helper::ClaudeSignedOut, Helper::OllamaNotRunning, Helper::Ready), ..First::default() }, cx);
    assert_eq!(rows.last().map(|r| (r.0, r.1)), Some((Provider::Local, Some("Ready"))));
    // What the "i" says.
    assert!(cx.debug_bounds("ai-about-words").is_none());
    click(cx, "ai-about");
    assert!(cx.debug_bounds("ai-about-words").is_some());
}

/// None is here: no marks, and "Start here" at the first.
#[gpui::test]
fn add_an_ai_to_help_you(cx: &mut TestAppContext) {
    let _g = guard("first-add");
    let (ws, cx) = open(cx, None);
    let rows = drawn(&ws, Found::default(), First { look: nothing(), ..First::default() }, cx);
    assert_eq!(
        rows,
        [
            (Provider::Ollama, Some("Start here"), "Free. Your text stays on this Mac.", true),
            (Provider::Claude, None, "For Claude plans. Goes to Anthropic.", false),
            (Provider::OpenRouter, None, "Pay per question. Goes to OpenRouter.", false),
        ]
    );
    assert!(cx.debug_bounds("agent-add").is_some() && cx.debug_bounds("agent-who").is_none());
    assert_eq!(UNDER.with(|u| u.borrow().clone()), "Nothing is sent until you choose \u{b7} AI answers can be wrong");
    // Its setup says the size before the download, and nothing was sent.
    click(cx, "choose-ollama");
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).provider), Provider::Ollama);
    let help = crate::helper_check::state_line(Provider::Ollama, &Helper::OllamaNotRunning).help.unwrap();
    assert!(help.contains("https://ollama.com") && help.contains("about 5 GB"), "{help}");
    let pull = |m: &str| crate::helper_check::state_line(Provider::Ollama, &Helper::OllamaNoModel(m.into())).help.unwrap();
    assert!(pull(crate::ollama::DEFAULT_MODEL).contains("about 5 GB") && !pull("other:70b").contains("5 GB"));
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.is_empty() && !ws.chat.read(cx).busy()));
}

/// Any of them there, or a key or an address saved: not the words for
/// someone new.
#[test]
fn none_here_means_none() {
    let first = |look, openrouter| First { look, openrouter, ..First::default() };
    assert!(none_here(Found::default(), &first(None, false), ""));
    assert!(none_here(Found::default(), &first(nothing(), false), ""));
    assert!(!none_here(Found::default(), &first(nothing(), true), ""));
    assert!(!none_here(Found::default(), &first(nothing(), false), "http://127.0.0.1:1234"));
    assert!(!none_here(Found { ollama: true, ..Found::default() }, &first(nothing(), false), ""));
    // Found by the login shell, or answering without being found.
    assert!(!none_here(Found::default(), &first(look_is(Helper::ClaudeSignedOut, Helper::OllamaNotRunning, Helper::LocalNoAddress), false), ""));
    assert!(!none_here(Found::default(), &first(look_is(Helper::ClaudeMissing, Helper::OllamaNoModel("m".into()), Helper::LocalNoAddress), false), ""));
}

/// Tab goes to the rows, the arrows from one to the next, and Return
/// chooses, with the keys in the message field after.
#[gpui::test]
fn the_keys_go_through_the_rows(cx: &mut TestAppContext) {
    let _g = guard("first-keys");
    let (ws, cx) = open(cx, None);
    ws.update_in(cx, |ws, window, cx| ws.focus_agent(window, cx));
    cx.run_until_parked();
    let at = |cx: &mut VisualTestContext| ws.update_in(cx, |ws, window, cx| (0..5).find(|&i| ws.sent.chip_focus(i, cx).is_focused(window)));
    cx.simulate_keystrokes("tab");
    assert_eq!(at(cx), Some(0));
    cx.simulate_keystrokes("up");
    assert_eq!(at(cx), Some(0), "the first");
    cx.simulate_keystrokes("down down down down");
    assert_eq!(at(cx), Some(3), "More ways, the last");
    cx.simulate_keystrokes("up up");
    assert_eq!(at(cx), Some(1));
    let stroke = gpui::Keystroke::parse("enter").unwrap();
    cx.simulate_event(gpui::KeyDownEvent { keystroke: stroke.clone(), is_held: false, prefer_character_input: false });
    cx.simulate_event(gpui::KeyUpEvent { keystroke: stroke });
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).provider), Provider::Claude);
    assert!(ws.update_in(cx, |ws, window, cx| gpui::Focusable::focus_handle(ws.agent_field.read(cx), cx).is_focused(window)));
}

/// An empty chat says where the text goes, for each AI, and with one of
/// Ollama's cloud models; the line under the field never does.
#[gpui::test]
fn the_empty_chat_follows_the_ai_and_its_model(cx: &mut TestAppContext) {
    let _g = guard("first-chosen");
    let (ws, cx) = open(cx, None);
    // The title, and the words that say where.
    let show = |p: Provider, h: Helper, cx: &mut VisualTestContext| {
        SAID.with(|s| *s.borrow_mut() = Default::default());
        UNDER.with(|u| u.borrow_mut().clear());
        ws.update(cx, |ws, cx| {
            ws.chat.update(cx, |c, _| c.provider = p);
            ws.helper = (p, h);
            cx.notify();
        });
        cx.update(|w, _| w.refresh());
        cx.run_until_parked();
        assert_eq!(UNDER.with(|u| u.borrow().clone()), "AI answers can be wrong", "{p:?}");
        SAID.with(|s| s.borrow().clone())
    };
    let (title, words) = show(Provider::Claude, Helper::Ready, cx);
    assert!(title == "Claude Code is ready" && words.starts_with("Your text goes to Anthropic. ") && words.contains("used for training"), "{title}: {words}");
    assert!(cx.debug_bounds("agent-claude-privacy").is_some());
    click(cx, "agent-claude-privacy");
    assert_eq!(cx.opened_url().as_deref(), Some(CLAUDE_PRIVACY_URL));
    let (title, words) = show(Provider::OpenRouter, Helper::Ready, cx);
    assert!(title == "OpenRouter has your key" && words.starts_with("Your text goes to OpenRouter"), "{title}: {words}");
    assert!(cx.debug_bounds("agent-claude-privacy").is_none());
    assert_eq!(show(Provider::Local, Helper::Ready, cx).1, "Your text goes to your program, which you run on this Mac.");
    if std::env::var("OLLAMA_HOST").is_ok() || std::env::var("OLLAMA_MODEL").is_ok() {
        return;
    }
    let host = "http://127.0.0.1:9";
    crate::persistence::write_meta(AI_OLLAMA_HOST_KEY, host);
    crate::persistence::write_meta(AI_OLLAMA_MODEL_KEY, "first-here:8b");
    crate::ollama_where::said(host, &[OllamaModel { name: "first-here:8b".into(), cloud: false }, OllamaModel { name: "first-away:120b".into(), cloud: true }]);
    let (title, words) = show(Provider::Ollama, Helper::Ready, cx);
    assert!(title == "Ollama is ready" && words.starts_with("Your text stays on this Mac."), "{title}: {words}");
    crate::persistence::write_meta(AI_OLLAMA_MODEL_KEY, "first-away:120b");
    let (title, words) = show(Provider::Ollama, Helper::Ready, cx);
    assert!(title == "Ollama is running" && words.ends_with("your text goes to Ollama."), "{title}: {words}");
    // Also in its row, before it's chosen again.
    ws.update(cx, |ws, cx| ws.chat.update(cx, |c, _| c.provider = Provider::Nobody));
    let rows = drawn(&ws, Found { ollama: true, ..Found::default() }, First { look: look_is(Helper::ClaudeMissing, Helper::Ready, Helper::LocalNoAddress), ..First::default() }, cx);
    assert_eq!(rows[0], (Provider::Ollama, Some("Installed"), "Your model runs in Ollama\u{2019}s cloud. Goes to Ollama.", false));
    crate::persistence::write_meta(AI_OLLAMA_HOST_KEY, "http://10.0.0.2:11434");
    assert_eq!(show(Provider::Ollama, Helper::Unknown, cx), ("Ollama".into(), "Your text goes to the computer at Ollama\u{2019}s address.".into()));
    // Not ready: what to do, as before.
    show(Provider::Ollama, Helper::OllamaNotRunning, cx);
    assert!(cx.debug_bounds("agent-chosen").is_none() && cx.debug_bounds("agent-check-again").is_some());
}

/// A row's click, the real way: the model button names what was chosen.
#[gpui::test]
fn the_model_button_names_the_one_chosen(cx: &mut TestAppContext) {
    let _g = guard("first-named");
    let (ws, cx) = open(cx, None);
    if std::env::var("OLLAMA_HOST").is_ok() {
        return;
    }
    for (row, p) in [("choose-ollama", Provider::Ollama), ("choose-claude", Provider::Claude), ("choose-openrouter", Provider::OpenRouter), ("choose-local", Provider::Local)] {
        ws.update_in(cx, |ws, window, cx| {
            ws.set_provider(Provider::Nobody, None, window, cx);
            ws.ai_header.first.more = Some(true);
        });
        cx.run_until_parked();
        click(cx, row);
        let (now, label) = ws.read_with(cx, |ws, cx| (ws.chat.read(cx).provider, crate::ai_panel_header::chip_label(p, &ws.ai_header.model)));
        assert_eq!(now, p);
        let want = match p {
            Provider::Ollama => crate::settings::ollama_target().1,
            Provider::Claude => "Claude Code".into(),
            Provider::OpenRouter => crate::openrouter::shown_name(crate::openrouter::DEFAULT_MODEL).to_string(),
            _ => crate::local_ai::ANY_NAME.to_string(),
        };
        assert!(!want.is_empty());
        assert_eq!(label, want);
    }
}

/// While none is chosen each is looked for, and nothing is asked of them.
#[gpui::test]
fn each_is_looked_for_while_none_is_chosen(cx: &mut TestAppContext) {
    let _g = guard("first-look");
    if std::env::var("OLLAMA_HOST").is_ok() {
        return;
    }
    // Never the real one.
    crate::persistence::write_meta(AI_OLLAMA_HOST_KEY, "http://127.0.0.1:9");
    let (ws, cx) = open(cx, None);
    assert!(ws.read_with(cx, |ws, _| ws.ai_header.first.look.is_none()), "tests look only when they say so");
    LOOKS.with(|l| l.set(true));
    ws.update(cx, |ws, cx| ws.check_helper(cx));
    LOOKS.with(|l| l.set(false));
    let t = std::time::Instant::now();
    while ws.read_with(cx, |ws, _| ws.ai_header.first.look.is_none()) {
        assert!(t.elapsed() < std::time::Duration::from_secs(10), "waited too long");
        std::thread::sleep(std::time::Duration::from_millis(20));
        cx.run_until_parked();
    }
    assert_eq!(ws.read_with(cx, |ws, _| ws.ai_header.first.look.clone()), nothing());
    assert!(ws.read_with(cx, |ws, cx| ws.chat.read(cx).agent_log.is_empty()));
}

/// In the narrowest panel nothing is cut off: every row's inside it.
#[gpui::test]
fn the_rows_fit_the_narrowest_panel(cx: &mut TestAppContext) {
    let _g = guard("first-narrow");
    let (ws, cx) = open(cx, None);
    ws.update(cx, |ws, cx| {
        ws.agent_width = 400.;
        cx.notify();
    });
    drawn(&ws, Found { claude: true, ollama: true, local: true }, First { look: nothing(), openrouter: true, more: Some(true), about: true }, cx);
    let panel = cx.debug_bounds("agent-panel").unwrap();
    for s in ["choose-ollama", "choose-claude", "choose-openrouter", "choose-local", "choose-more", "ai-about", "ai-about-words", "agent-written-by-ai"] {
        let b = cx.debug_bounds(s).unwrap_or_else(|| panic!("{s} isn't drawn"));
        assert!(b.left() >= panel.left() && b.right() <= panel.right(), "{s}: {b:?} in {panel:?}");
    }
}

/// Another Ollama model chosen in Settings: the button follows at once, to
/// a cloud model and back, in the window it's chosen in and in another one
/// beside it.
#[gpui::test]
fn the_button_follows_a_model_chosen_in_settings(cx: &mut TestAppContext) {
    let _g = guard("first-follows");
    if std::env::var("OLLAMA_HOST").is_ok() || std::env::var("OLLAMA_MODEL").is_ok() {
        return;
    }
    let mut second = cx.clone();
    let (a, acx) = open(cx, Some("ollama"));
    let (b, _bcx) = second.add_window_view(|window, cx| Workspace::new_window_in(None, window, cx));
    for (panel, other, which) in [(&a, &b, "its own window"), (&b, &a, "the other window")] {
        for (ws, on) in [(other, false), (panel, true)] {
            ws.update(acx, |ws, cx| {
                ws.agent_open = on;
                cx.notify();
            });
        }
        acx.run_until_parked();
        for model in ["first-away:120b-cloud", "first-near:8b", "first-away:120b-cloud"] {
            a.update_in(acx, |ws, window, cx| assert!(ws.store_setting(&crate::settings::Change::OllamaModel(model.into()), window, cx)));
            acx.run_until_parked();
            assert_eq!(panel.read_with(acx, |ws, cx| crate::ai_panel_header::chip_label(ws.chat.read(cx).provider, &ws.ai_header.model)), model, "{which}");
        }
    }
}
