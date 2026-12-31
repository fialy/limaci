//! What Ollama and the other AI app on this Mac are sent, made short: a
//! model on this Mac reads all of it before its first word, and again
//! wherever it differs from the last time (measured 2026-12-30: 17 of 21
//! seconds for the tools' long words). So the tools are described in fewer
//! words, and what never changes, the rules and the tools, comes first.
//! Claude Code and OpenRouter keep the long words (`mcp::tool_specs`).

use crate::ollama_room::{EARLIER, NOTE};
use serde_json::{Value, json};

/// By tool: its `description`, and its `properties`, only the arguments
/// whose names don't say it.
fn words() -> &'static Value {
    static WORDS: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| serde_json::from_str(include_str!("tool_words.json")).unwrap_or_default());
    &WORDS
}

/// `mcp::tool_specs_pub` in the short words. The names, the arguments and
/// which are needed are as there; a tool without short words keeps its own.
pub(crate) fn specs() -> Vec<Value> {
    let mut all = crate::mcp::tool_specs_pub();
    for t in &mut all {
        let Some(w) = t["name"].as_str().and_then(|n| words().get(n)) else { continue };
        t["description"] = w["description"].clone();
        for (name, p) in t["inputSchema"]["properties"].as_object_mut().into_iter().flatten() {
            let Some(p) = p.as_object_mut() else { continue };
            match w["properties"].get(name) {
                Some(about) => _ = p.insert("description".into(), about.clone()),
                None => _ = p.remove("description"),
            }
        }
    }
    all
}

/// `messages` as they're sent: the open note goes from the end of the
/// rules to the front of the person's first message. The tools are put
/// after the rules (Ollama: by the model's template), so with the note in
/// between they'd be read again for each note. Always the first message:
/// what was read stays the same as the chat goes on.
pub(crate) fn note_last(mut messages: Vec<Value>) -> Vec<Value> {
    let Some(system) = messages.first().filter(|m| m["role"] == "system").and_then(|m| m["content"].as_str()) else { return messages };
    let Some(at) = system.find(NOTE) else { return messages };
    // Said right before it when the chat's start is left out.
    let at = system[..at].strip_suffix(EARLIER).map_or(at, str::len);
    let (rules, note) = (system[..at].to_string(), system[at..].to_string());
    let Some(his) = messages.iter().position(|m| m["role"] == "user") else { return messages };
    let Some(said) = messages[his]["content"].as_str().map(str::to_string) else { return messages };
    messages[0]["content"] = json!(rules);
    messages[his]["content"] = json!(format!("{note}\n{MESSAGE}{said}"));
    messages
}

/// Between the note and what the person wrote.
const MESSAGE: &str = "=== User message ===\n";

#[cfg(test)]
#[path = "tool_words_tests.rs"]
mod tests;
