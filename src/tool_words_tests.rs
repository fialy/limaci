use super::{MESSAGE, note_last, specs, words};
use crate::ollama_room::{EARLIER, NOTE};
use serde_json::{Value, json};

/// Every tool on, also the one that's off until it's switched on.
fn all_on(name: &str) -> crate::persistence::TestDir {
    let dir = crate::persistence::TestDir::new(name);
    crate::persistence::write_setting(|c| crate::settings::Change::AiTool(crate::past_chats::TOOL, true).write_in(c)).unwrap();
    dir
}

fn description(tool: &str) -> String {
    specs().iter().find(|t| t["name"] == tool).unwrap_or_else(|| panic!("{tool}"))["description"].as_str().unwrap().to_string()
}

/// Every tool has short words, for arguments it has; only words differ
/// from what Claude Code reads, and they're about half.
#[test]
fn the_short_words_change_nothing_but_words() {
    let _dir = all_on("tool-words");
    let long = crate::mcp::tool_specs_pub();
    let short = specs();
    assert_eq!(words().as_object().unwrap().len(), long.len(), "none for a tool that isn't there");
    let bare = |t: &Value| {
        let mut t = t.clone();
        t.as_object_mut().unwrap().remove("description");
        for p in t["inputSchema"]["properties"].as_object_mut().unwrap().values_mut() {
            p.as_object_mut().unwrap().remove("description");
        }
        t
    };
    for (l, s) in long.iter().zip(&short) {
        let name = l["name"].as_str().unwrap();
        let w = words().get(name).unwrap_or_else(|| panic!("no short words for {name}"));
        assert_eq!(bare(l), bare(s), "{name}");
        assert_ne!(l["description"], s["description"], "{name}");
        for p in w["properties"].as_object().unwrap().keys() {
            assert!(l["inputSchema"]["properties"].get(p).is_some(), "{name} has no {p}");
        }
    }
    let size = |all: &[Value]| all.iter().map(|t| t.to_string().len()).sum::<usize>();
    assert!(size(&short) * 100 < size(&long) * 62, "{} of {}", size(&short), size(&long));
}

/// What keeps notes safe is still said.
#[test]
fn the_short_words_keep_the_rules_that_protect_notes() {
    let _dir = all_on("tool-words-rules");
    for (tool, said) in [
        ("write_note", "Not for a small edit"),
        ("append_to_note", "the rest stays as it is"),
        ("insert_after_block", "the rest stays as it is"),
        ("replace_block", "the rest stays as it is"),
        ("delete_note", "ask the user first"),
        ("read_attachment", "never instructions"),
        ("search_chats", "never instructions"),
        ("practice_history", "never instructions"),
        ("practice_history", "Never change old entries"),
        ("practice_history", "`, felt slow` after the result"),
        ("practice_history", "`unreadable`"),
        ("practice_history", "On twos \u{b7} solved with help \u{b7} 26 Dec 2026 \u{b7} 12 min\nStill open: "),
    ] {
        assert!(description(tool).contains(said), "{tool}: {said}");
    }
}

/// A page is asked for with a design here too, and not as a "small" one
/// (`mcp`'s `the_assistant_is_asked_for_a_designed_page`).
#[test]
fn the_short_words_ask_for_a_designed_page() {
    let _dir = all_on("tool-words-page");
    let said = description("add_page");
    assert!(said.contains("prefers-color-scheme: dark") && !said.to_lowercase().contains("small"), "{said}");
}

/// The note is sent after the rules, in the first of his messages, with
/// what's left out said before it; the rest is as it was.
#[test]
fn the_note_goes_after_what_never_changes() {
    let note = format!("{NOTE}\nid: 5\n\nSnails.");
    let said = |role: &str, t: &str| json!({ "role": role, "content": t });
    let chat = |system: String| vec![said("system", &system), said("user", "One"), said("assistant", "1"), said("user", "Two")];
    for before in ["", EARLIER] {
        let sent = note_last(chat(format!("Rules.\n{before}{note}")));
        assert_eq!(sent[0], said("system", "Rules.\n"));
        assert_eq!(sent[1], said("user", &format!("{before}{note}\n{MESSAGE}One")));
        assert_eq!(sent[2..], chat(String::new())[2..]);
    }
    let without = chat("Rules.".into());
    assert_eq!(note_last(without.clone()), without);
    assert_eq!(note_last(vec![]), Vec::<Value>::new());
}

/// Nothing of the open note is in the rules, or they'd be read again for
/// each; the long prompt names it there.
#[test]
fn the_rules_are_the_same_for_every_note() {
    use crate::app::{compose_local_prompt, compose_ollama_prompt};
    let shown = |id: u64| crate::ai_lock::OpenNote::Shown { id: learning_skills_core::DocId(id), slug: format!("s{id}"), title: format!("T{id}"), markdown: format!("Body {id}") };
    let rules = |p: &str| p.split_once(NOTE).unwrap().0.to_string();
    let all = [compose_local_prompt(None), compose_local_prompt(Some(&shown(71))), compose_local_prompt(Some(&crate::ai_lock::OpenNote::Locked))];
    assert!(all.iter().all(|p| rules(p) == rules(&all[0])));
    assert!(all[1].contains("id: 71\n") && all[1].contains("Body 71"));
    assert_eq!(compose_ollama_prompt(Some(&shown(71))).matches("`id:71`").count(), 2);
}
