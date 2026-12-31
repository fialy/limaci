//! Settings, AI, "What the AI is told": the instructions that go with a
//! question, to read (the owner, 2026-12-31). Not a copy of them: the same
//! functions write this page and what's sent, so it can't go out of date.
//! What changes with each question (the note, what's on screen, the chat)
//! is an example here, never a real note.

use crate::ai_lock::OpenNote;
use crate::app::{PromptMode, Provider, compose_local_prompt, compose_ollama_prompt, compose_prompt};
use learning_skills_core::DocId;

/// For every AI: the chat doesn't say again what's in the note, and the
/// notes go by their titles.
pub(crate) const CHAT_AND_NOTE: &str = "When you have written or changed something in a note, say in the chat in one short sentence what you changed; don't repeat there what is in the note now. \
    A question that needs no change to a note is answered in the chat, in full. \
    Never mention a note's or a block's id or slug to the user: call a note by its title.\n\n";

/// One part of the page: its heading, and the words.
pub(crate) struct Part {
    pub head: String,
    pub text: String,
}

/// What stands for a note's own things.
fn example() -> OpenNote {
    OpenNote::Shown { id: DocId(0), slug: "example".into(), title: "(the title of the note you have open)".into(), markdown: "(the text of the note you have open; nothing of it if the note is locked)".into() }
}

/// The instructions as `p` gets them now: with the tools and the web as
/// they're switched in Settings.
pub(crate) fn rules(p: Provider) -> Option<String> {
    let note = example();
    Some(match p {
        Provider::Nobody => return None,
        Provider::Claude => {
            let web = crate::web_pages::Web::now().is_on();
            compose_prompt(Some(&note), Some("(which note and which part of it you see)"), "(your question)", PromptMode::Fresh { history: None, web })
        }
        Provider::OpenRouter => compose_ollama_prompt(Some(&note)) + &crate::openrouter::room_rule("(a number that depends on the model)"),
        Provider::Ollama | Provider::Local => compose_local_prompt(Some(&note)),
    })
}

/// The tools it's offered, in the words it gets them in.
fn tools(p: Provider) -> String {
    let specs = match p {
        Provider::Nobody => return String::new(),
        Provider::Claude => crate::mcp::listed(),
        Provider::OpenRouter => crate::mcp::tool_specs_pub(),
        Provider::Ollama | Provider::Local => crate::tool_words::specs(),
    };
    let mut out = String::new();
    for t in &specs {
        out.push_str(&format!("{}\n{}\n", t["name"].as_str().unwrap_or(""), t["description"].as_str().unwrap_or("")));
        for (name, about) in t["inputSchema"]["properties"].as_object().into_iter().flatten() {
            match about["description"].as_str() {
                Some(d) => out.push_str(&format!("- {name}: {d}\n")),
                None => out.push_str(&format!("- {name}\n")),
            }
        }
        out.push('\n');
    }
    out
}

/// The page's parts for `p`; none while no AI is chosen.
pub(crate) fn parts(p: Provider) -> Vec<Part> {
    let Some(rules) = rules(p) else { return Vec::new() };
    vec![Part { head: "The instructions".into(), text: rules }, Part { head: "The tools it can use".into(), text: tools(p) }]
}

#[cfg(test)]
#[path = "ai_instructions_tests.rs"]
mod tests;
