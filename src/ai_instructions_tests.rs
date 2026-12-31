//! The instructions on the Settings page are the ones that are sent, and
//! every AI is told what the owner asked for on 2026-12-31.

use super::*;
use crate::persistence::{TestDir, write_meta};
use core::prelude::v1::test;

const ALL: [Provider; 4] = [Provider::Claude, Provider::OpenRouter, Provider::Ollama, Provider::Local];

#[test]
fn every_ai_is_told_not_to_say_it_twice_nor_name_ids() {
    let _dir = TestDir::new("instructions-chat-and-note");
    for p in ALL {
        let said = rules(p).unwrap();
        assert_eq!(said.matches(CHAT_AND_NOTE).count(), 1, "{p:?}");
    }
    assert!(CHAT_AND_NOTE.contains("one short sentence") && CHAT_AND_NOTE.contains("in full") && CHAT_AND_NOTE.contains("by its title"));
}

/// The page's words are what a turn sends, but for the example note.
#[test]
fn the_page_shows_what_is_sent() {
    let _dir = TestDir::new("instructions-same");
    let real = OpenNote::Shown { id: DocId(7), slug: "s-7".into(), title: "SYNC TEST".into(), markdown: "body".into() };
    let start = |s: &str, at: &str| s[..s.find(at).unwrap_or_else(|| panic!("{at} in {s}"))].to_string();
    let sent = compose_prompt(Some(&real), None, "q", PromptMode::Fresh { history: None, web: false });
    assert_eq!(start(&rules(Provider::Claude).unwrap(), "# On screen now"), start(&sent, "# Current note"));
    assert_eq!(start(&rules(Provider::Local).unwrap(), "=== Current note"), start(&compose_local_prompt(Some(&real)), "=== Current note"));
    let long = |s: String| start(&s, "=== Current note").replace("id:7", "id:0");
    assert_eq!(long(rules(Provider::OpenRouter).unwrap()), long(compose_ollama_prompt(Some(&real))));
}

/// The web's rules are there only while the web is on, as they're sent.
#[test]
fn it_follows_the_settings() {
    let _dir = TestDir::new("instructions-web");
    assert!(!rules(Provider::Claude).unwrap().contains("# The web"));
    write_meta(crate::web_pages::KEY, "1");
    assert!(rules(Provider::Claude).unwrap().contains("# The web"));
}

#[test]
fn each_tool_is_there_in_its_own_words() {
    let _dir = TestDir::new("instructions-tools");
    for p in ALL {
        let parts = parts(p);
        assert_eq!(parts.len(), 2);
        assert!(parts[1].text.contains("append_to_note\n") && parts[1].text.contains("search\n"), "{p:?}");
    }
    assert!(parts(Provider::Claude)[1].text.contains("view_image\n"));
    assert!(!parts(Provider::OpenRouter)[1].text.contains("view_image\n"), "it isn't offered to it");
    assert!(parts(Provider::Nobody).is_empty());
}

/// The page, opened: both parts are drawn, and Copy All takes the words
/// that are sent.
#[gpui::test]
fn the_page_has_the_whole_text(cx: &mut gpui::TestAppContext) {
    let _g = crate::persistence::held_test_dir("instructions-page");
    write_meta(crate::update_check::CHECKED_KEY, &crate::persistence::now().to_string());
    write_meta("ai.provider", "claude");
    cx.update(|cx| {
        crate::app::init(cx);
        crate::editor::init(cx);
    });
    let (ws, cx) = cx.add_window_view(crate::app::Workspace::new_in);
    cx.run_until_parked();
    ws.update_in(cx, |ws, window, cx| crate::settings_overlay::open_settings(ws, Some(crate::settings_overlay::Section::AiTold), window, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("ai-told-0").is_some());
    let b = cx.debug_bounds("ai-told-copy").expect("Copy All");
    cx.simulate_click(b.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text())).unwrap();
    assert!(copied.contains(&rules(Provider::Claude).unwrap()) && copied.contains("view_image"));
}
