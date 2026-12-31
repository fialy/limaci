//! Ollama provider. One streamed POST to `/api/chat` per round
//! (`ollama_stream`), its text shown as it comes; when the answer has
//! ended, its `tool_calls` go through our MCP tool layer, until the model
//! gives an answer without any.

use crate::mcp;
use serde_json::{Value, json};

pub const DEFAULT_HOST: &str = "http://127.0.0.1:11434";
pub const DEFAULT_MODEL: &str = "qwen3:8b";

/// Events emitted during one Ollama turn. Mirrors the `live::LiveEvent`
/// shape so the caller can reuse the same transcript rendering code.
#[derive(Debug, Clone)]
pub enum OllamaEvent {
    /// What it's doing, before and between its words.
    Phase(Phase),
    /// More of the answer's text.
    AssistantText(String),
    /// A tool call: its name and arguments.
    ToolCall(String, Value),
    Error(String),
    /// A failure in plain words, and the raw error for Copy Details.
    ErrorWithDetails(String, String),
    /// From the app, not the AI, shown under the answer.
    Note(String),
    /// Turn finished; the updated history is handed back so the Workspace
    /// can store it for the next turn.
    Done(Vec<Value>),
}

/// What Ollama is doing while nothing of the answer is there yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The model goes into memory.
    Loading,
    /// It reads what was sent; `note`: with an open note in it.
    Reading { note: bool },
    /// It thinks (what it thinks isn't shown), or goes on after a tool.
    Thinking,
}

/// The answer ended without its end: Ollama stopped in the middle.
pub(crate) const CUT_OFF: &str = "Ollama stopped in the middle of its answer. Send your message again.";

/// The model never stopped asking for tools.
const TOO_MANY_STEPS: &str = "Ollama kept looking things up without answering, so it was stopped. Ask again, perhaps about less at once.";

/// It only thought, or was cut off while it did: nothing to show.
pub(crate) const ONLY_THOUGHT: &str = "The model stopped before it gave an answer. Send your message again, or choose another model in Settings \u{2192} AI.";

/// Convert our MCP tool specs into Ollama's function-calling shape:
/// `{"type":"function","function":{"name","description","parameters"}}`.
pub(crate) fn ollama_tools() -> Vec<Value> {
    crate::tool_words::specs()
        .into_iter()
        .map(|spec| {
            json!({
                "type": "function",
                "function": {
                    "name": spec["name"].clone(),
                    "description": spec["description"].clone(),
                    "parameters": spec["inputSchema"].clone(),
                }
            })
        })
        .collect()
}

/// Nudge for Hermes/Qwen/Gemma etc.: these smaller models need a direct
/// "call a tool" prompt or they answer from imagination.
pub const SYSTEM_NUDGE: &str = "\n\n\
    You MUST use a tool to answer any question about the user's notes. \
    Do not guess, do not describe hypothetical notes. If the user asks what notes they have, call `list_notes`. \
    If they ask about a specific note, call `read_note`. If they ask about a topic, call `search`. \
    Only reply from your own knowledge when the user asks a generic question with no reference to their notes.";

/// `LSKILLS_DEBUG_OLLAMA=1`: print Ollama's whole answers to stderr, to
/// look into tool calls. Off otherwise: they carry your notes' text.
pub const DEBUG_ENV: &str = "LSKILLS_DEBUG_OLLAMA";

/// The line to log for one answer, if `flag` (the env var's value) is "1".
fn raw_log_line(flag: Option<&str>, body: &Value) -> Option<String> {
    (flag == Some("1")).then(|| format!("ollama response: {}", serde_json::to_string(body).unwrap_or_default()))
}

/// What the AI panel says when a request to Ollama fails: plain words
/// for "not running" and "model missing", Ollama's own otherwise; and the
/// raw error, when there's one, for Copy Details only.
pub(crate) fn describe_error(host: &str, model: &str, e: ureq::Error) -> (String, Option<String>) {
    let line = match e {
        ureq::Error::Transport(t) if t.kind() == ureq::ErrorKind::ConnectionFailed || t.kind() == ureq::ErrorKind::Dns => {
            not_running(host)
        }
        ureq::Error::Transport(t) => {
            return (unreached(host), Some(t.to_string()));
        }
        ureq::Error::Status(code, resp) => {
            let said = resp
                .into_json::<Value>()
                .ok()
                .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_default();
            said_words(model, Some(code), &said)
        }
    };
    (line, None)
}

/// Ollama's own error in words; `code`: its status, unless it came in the
/// middle of an answer.
pub(crate) fn said_words(model: &str, code: Option<u16>, said: &str) -> String {
    match code {
        Some(404) if said.contains("not found") => {
            format!("Ollama doesn't have the model {model}. Run `ollama pull {model}` in a terminal, or choose another model in Settings → AI.")
        }
        // Also what a request gets while Ollama closes.
        Some(code @ 500..) => {
            let said = if said.is_empty() { String::new() } else { format!(" It said: \u{201C}{said}\u{201D}") };
            format!("Ollama stopped with an error ({code}). It may have been closed, or run out of memory. Check that it\u{2019}s open, then send your message again.{said}")
        }
        Some(code) if said.is_empty() => format!("Ollama answered with an error ({code})."),
        _ => format!("Ollama said: \u{201C}{said}\u{201D}"),
    }
}

pub(crate) fn unreached(host: &str) -> String {
    format!("Couldn't reach Ollama at {host}. Check that it's running, then send your message again.")
}

pub(crate) fn not_running(host: &str) -> String {
    format!("Ollama isn't running at {host}. Install it from https://ollama.com, or open it, then send your message again.")
}

/// An answer that couldn't be read: the line, and `why` for Copy Details.
pub(crate) fn unreadable(why: &str) -> (String, String) {
    ("Ollama's answer couldn't be read, so it stopped here. Send your message again.".into(), why.to_string())
}

/// Run one user turn through Ollama, dispatching any tool calls back into
/// the MCP layer until the model stops asking for tools. Appends every
/// message to `history` so the caller keeps conversation continuity.
/// `host` and `model`: `settings::ollama_target`'s (the environment, the
/// settings, or the defaults); `wish`: `settings::ollama_wish`'s.
// Tests fake the turn (`Chat::fake_ollama`): never called there.
#[cfg_attr(test, allow(dead_code))]
pub fn run_turn(
    user_msg: &str,
    host: &str,
    model: &str,
    wish: crate::settings::OllamaWish,
    history: &mut Vec<Value>,
    tx: &async_channel::Sender<OllamaEvent>,
) {
    // The app's calls go to the gate (`mcp::dispatch_pub`): a test checks
    // this line says so.
    let room = crate::ollama_room::for_turn(host, model, wish, &|| tx.is_closed(), &|p| _ = tx.send_blocking(OllamaEvent::Phase(p)));
    run_turn_with(user_msg, host, model, room, history, tx, &mcp::dispatch_pub)
}

/// Nothing was sent: the message alone is more than the `tokens` there are
/// for it.
pub(crate) fn too_long(model: &str, tokens: usize, more: bool) -> String {
    let more = if more { "choose more room for long notes in Settings \u{2192} AI \u{2192} More AI settings" } else { "choose another model" };
    // About two tokens a word, as we count them.
    let words = (tokens / 200 * 100).max(100);
    format!("This message is too long for {model}, which has room for about {words} words from you, so nothing was sent. Shorten it, ask about fewer notes, or {more}.")
}

/// Nothing was sent: our own rules and the tools fill the model already.
pub(crate) fn too_small(model: &str) -> String {
    format!("{model} can\u{2019}t read enough at once to work with your notes, so nothing was sent. Choose another model in Settings \u{2192} AI, or switch off tools you don\u{2019}t use there.")
}

/// Its answer has had so many steps that the next has no room.
pub(crate) const NO_ROOM_LEFT: &str = "This answer got too long for the model to go on, so it stopped here. Ask for less at once.";

/// The calls that put new text in the place of what's there: the whole
/// note, a block, or what's selected in the open one.
fn rewrites(name: &str, args: &Value) -> bool {
    matches!(name, "write_note" | "replace_block") || (name == "run_command" && args["id"].as_str() == Some("edit.replace_selection"))
}

/// What `rewrites` answer in a turn where the AI was sent only part of
/// a text: written from that, a note or a block would lose its end.
pub(crate) const ONLY_PART: &str = "Nothing was changed: you were sent only the first part of a text, so writing a whole note, a block or the selection anew could take out what you haven't seen. Only add to the note (append_to_note, insert_after_block), and tell the user that you didn't see all of it.";

/// The same, when an earlier answer of the chat, where it may have read the
/// note, had to go.
pub(crate) const READ_AGAIN: &str = "Nothing was changed: the start of this chat didn't fit, so you may not have this note's text any more. Read it again first (read_note, with the same id_or_slug), then make this change.";

/// The open note's two lines in the system message, `id` and `slug` (each
/// `-` without one, or when it's locked).
fn open_note(history: &[Value]) -> impl Iterator<Item = &str> {
    let system = history.first().and_then(|m| m["content"].as_str()).unwrap_or_default();
    // Under the heading, before anything a person wrote.
    let open = system.split_once(crate::ollama_room::NOTE).map_or("", |(_, note)| note);
    open.lines().skip(1).take(2).filter_map(|l| l.trim().split_once(": ")).map(|(_, v)| v)
}

/// The streamed pieces of one answer, put together.
#[derive(Default)]
struct Answer {
    content: String,
    thinking: String,
    calls: Vec<Value>,
    /// How much Ollama says it read.
    read: Option<u64>,
    done: bool,
    /// Words were shown (blank lines before them aren't).
    spoke: bool,
    /// The start of the answer, while it may still be what it thinks
    /// (`words_of`).
    held: String,
    /// That it thinks was told.
    thinks: bool,
}

/// Some models write what they think into the answer itself, between
/// these, when Ollama doesn't take it out: at the answer's start.
const THOUGHTS: [&str; 2] = ["<think>", "</think>"];

impl Answer {
    /// One line of the stream, and what to tell of it.
    fn take(&mut self, v: &Value) -> Vec<OllamaEvent> {
        let mut tell = Vec::new();
        let m = &v["message"];
        if let Some(t) = m["thinking"].as_str().filter(|t| !t.is_empty()) {
            self.thought(t, &mut tell);
        }
        let ends = v["done"] == true;
        if let Some(t) = m["content"].as_str().or(ends.then_some("")).filter(|t| ends || !t.is_empty()) {
            let t = if self.spoke { t.to_string() } else { self.words_of(t, ends, &mut tell) };
            if !t.is_empty() {
                self.spoke = true;
                self.content.push_str(&t);
                tell.push(OllamaEvent::AssistantText(t));
            }
        }
        self.calls.extend(m["tool_calls"].as_array().into_iter().flatten().cloned());
        self.read = v["prompt_eval_count"].as_u64().or(self.read);
        self.done |= v["done"] == true;
        tell
    }

    fn thought(&mut self, t: &str, tell: &mut Vec<OllamaEvent>) {
        if !std::mem::replace(&mut self.thinks, true) {
            tell.push(OllamaEvent::Phase(Phase::Thinking));
        }
        self.thinking.push_str(t);
    }

    /// The words to show of the answer so far, `t` being its next piece:
    /// none while it's blank, or may be a thought (`THOUGHTS`), which comes
    /// in pieces cut anywhere. `ends`: no more is coming.
    fn words_of(&mut self, t: &str, ends: bool, tell: &mut Vec<OllamaEvent>) -> String {
        self.held.push_str(t);
        let [open, close] = THOUGHTS;
        loop {
            let so_far = self.held.trim_start();
            let Some(thought) = so_far.strip_prefix(open) else {
                if !ends && open.starts_with(so_far) {
                    return String::new();
                }
                let words = so_far.to_string();
                self.held.clear();
                return words;
            };
            let Some((thought, rest)) = thought.split_once(close) else {
                // Said once it begins; cut off in the middle, never shown.
                let thought = if ends { thought.to_string() } else { String::new() };
                self.thought(&thought, tell);
                return String::new();
            };
            let (thought, rest) = (thought.to_string(), rest.to_string());
            self.held = rest;
            self.thought(&thought, tell);
        }
    }

    /// As it's kept, and sent back with a tool's answer.
    fn message(&self) -> Value {
        let mut m = json!({ "role": "assistant", "content": self.content });
        if !self.thinking.is_empty() {
            m["thinking"] = json!(self.thinking);
        }
        if !self.calls.is_empty() {
            m["tool_calls"] = json!(self.calls);
        }
        m
    }
}

/// Whether the AI has the text of the note `args` name in this turn (its
/// messages start at `turn`): it's the open one, or it was read since.
fn read_here(history: &[Value], turn: usize, args: &Value) -> bool {
    let name = |v: &Value| v["id_or_slug"].as_str().map(|s| s.trim().trim_start_matches("id:").trim_start_matches("slug:").to_string());
    let Some(wanted) = name(args).filter(|n| !n.is_empty()) else { return false };
    if open_note(history).any(|v| v == wanted) {
        return true;
    }
    history[turn..].iter().filter_map(|m| m["tool_calls"].as_array()).flatten().any(|c| c["function"]["name"] == "read_note" && name(&c["function"]["arguments"]).as_deref() == Some(wanted.as_str()))
}

/// `run_turn`, its tool calls sent through `dispatch` (the gate's tests
/// pass the app's `route_call`; the app, `mcp::dispatch_pub`).
pub(crate) fn run_turn_with(
    user_msg: &str,
    host: &str,
    model: &str,
    room: crate::ollama_room::Room,
    history: &mut Vec<Value>,
    tx: &async_channel::Sender<OllamaEvent>,
    dispatch: &dyn Fn(&str, &Value) -> Result<String, String>,
) {
    let before = history.len();
    history.push(json!({ "role": "user", "content": user_msg }));
    let mut left = crate::ollama_room::Left::default();
    let tools = ollama_tools();

    // However it ends, also with an error: what was left out is said.
    let done = |history: Vec<Value>, left: crate::ollama_room::Left| {
        if let Some(w) = left.words(room) {
            crate::ollama_room::look_again(host, model);
            let _ = tx.send_blocking(OllamaEvent::Note(w));
        }
        let _ = tx.send_blocking(OllamaEvent::Done(history));
    };

    // Tool-call loop, capped so a model that keeps calling tools can't
    // spin forever.
    for round in 0..crate::local_ai::stream::MAX_ROUNDS {
        // Stopped (`Chat::stop` dropped the turn): no more rounds, no more
        // tool calls.
        if tx.is_closed() {
            return;
        }
        // The history stays whole: only what's sent is made to fit.
        let (messages, cut) = match crate::ollama_room::fit(history, &tools, room.tokens) {
            Ok(fitted) => fitted,
            Err(his) => {
                let first = history.len() == before + 1;
                crate::ollama_room::look_again(host, model);
                history.truncate(if first { before } else { history.len() });
                let _ = tx.send_blocking(OllamaEvent::Error(match first {
                    true if his < 200 => too_small(model),
                    true => too_long(model, his, room.more),
                    false => NO_ROOM_LEFT.into(),
                }));
                done(std::mem::take(history), left);
                return;
            }
        };
        let mut body = json!({
            "model": model,
            "messages": crate::tool_words::note_last(messages),
            "tools": tools,
            "stream": true,
        });
        if let Some(n) = room.ask {
            body["options"] = json!({ "num_ctx": n });
        }
        if let Some(t) = room.think {
            body["think"] = json!(t);
        }

        let note = open_note(history).next().is_some_and(|id| id != "-");
        let _ = tx.send_blocking(OllamaEvent::Phase(if round == 0 { Phase::Reading { note } } else { Phase::Thinking }));
        let mut answer = Answer::default();
        let got = crate::ollama_stream::post(host, model, &body, &|| tx.is_closed(), Default::default(), &mut |v| {
            for ev in answer.take(v) {
                let _ = tx.send_blocking(ev);
            }
        });
        let failed = match got {
            Err(crate::ollama_stream::Ended::Stopped) => return,
            Err(crate::ollama_stream::Ended::Error(shown, None)) => Some(OllamaEvent::Error(shown)),
            Err(crate::ollama_stream::Ended::Error(shown, Some(raw))) => Some(OllamaEvent::ErrorWithDetails(shown, raw)),
            // Neither kept as said, nor its calls run.
            Ok(()) if !answer.done => Some(OllamaEvent::Error(CUT_OFF.into())),
            Ok(()) => None,
        };
        if let Some(e) = failed {
            let _ = tx.send_blocking(e);
            // What it did say was from a part.
            if answer.spoke {
                left = left.or(cut);
            }
            done(history.clone(), left);
            return;
        }
        let message = answer.message();
        // The raw answer, with note text in it: only when asked for.
        if let Some(line) = raw_log_line(std::env::var(DEBUG_ENV).ok().as_deref(), &message) {
            eprintln!("{line}");
        }

        // Counted once it was read: with Ollama off, the length isn't why.
        left = left.or(cut);
        left.by_ollama |= answer.read.is_some_and(|n| n as usize >= room.tokens);

        // What it had when it wrote this: a note it asks for in the same
        // message isn't read yet.
        let had = history.len();
        history.push(message);

        // Only `tool_calls` are run, never what the text says.
        if !answer.calls.is_empty() {
            for call in answer.calls {
                if tx.is_closed() {
                    return;
                }
                let name = call["function"]["name"].as_str().unwrap_or("").to_string();
                let args = call["function"]["arguments"].clone();
                if rewrites(&name, &args) && left.of_a_text() {
                    history.push(json!({ "role": "tool", "name": name, "content": ONLY_PART }));
                    continue;
                }
                if left.answers && matches!(name.as_str(), "write_note" | "replace_block") && !read_here(&history[..had], before, &args) {
                    history.push(json!({ "role": "tool", "name": name, "content": READ_AGAIN }));
                    continue;
                }
                let _ = tx.send_blocking(OllamaEvent::ToolCall(name.clone(), args.clone()));
                let result = dispatch(&name, &args).unwrap_or_else(|e| e);
                history.push(json!({
                    "role": "tool",
                    "name": name,
                    "content": result,
                }));
            }
            continue;
        }

        if !answer.spoke && answer.thinks {
            let _ = tx.send_blocking(OllamaEvent::Error(ONLY_THOUGHT.into()));
        }
        // No calls: that was the answer, shown as it came.
        done(std::mem::take(history), left);
        return;
    }

    let _ = tx.send_blocking(OllamaEvent::Error(
        TOO_MANY_STEPS.into(),
    ));
    done(std::mem::take(history), left);
}

#[cfg(test)]
mod tests {
    use super::{describe_error, raw_log_line};
    use learning_skills_requests::Fetch as _;

    #[test]
    fn ollamas_answers_are_logged_only_with_the_debug_flag() {
        let body = serde_json::json!({"message": {"content": "my private note text"}});
        assert_eq!(raw_log_line(None, &body), None, "nothing logged by default");
        assert_eq!(raw_log_line(Some("0"), &body), None);
        assert_eq!(raw_log_line(Some(""), &body), None);
        let line = raw_log_line(Some("1"), &body).expect("logged with LSKILLS_DEBUG_OLLAMA=1");
        assert!(line.starts_with("ollama response: ") && line.contains("my private note text"), "{line}");
    }

    #[test]
    fn ollama_not_running_says_so_with_where_to_get_it() {
        // Nothing listens on port 1.
        let e = ureq::post("http://127.0.0.1:1/api/chat").fetch_json(serde_json::json!({})).unwrap_err();
        let (m, _) = describe_error("http://127.0.0.1:1", "llama3.2", e);
        assert!(m.contains("Ollama isn't running at http://127.0.0.1:1"), "{m}");
        assert!(m.contains("https://ollama.com"), "{m}");
        assert!(!m.contains("os error") && !m.contains("Connection Failed"), "{m}");
    }

    /// A connection that breaks: what happened and what to do, in plain
    /// words; the raw error kept for Copy Details, not shown.
    #[test]
    fn a_broken_connection_says_what_to_do_and_keeps_the_raw_error() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((s, _)) = l.accept() {
                drop(s);
            }
        });
        let host = format!("http://127.0.0.1:{port}");
        let e = ureq::post(&format!("{host}/api/chat")).fetch_json(serde_json::json!({})).unwrap_err();
        let (shown, raw) = describe_error(&host, "llama3.2", e);
        assert_eq!(shown, format!("Couldn't reach Ollama at {host}. Check that it's running, then send your message again."));
        let raw = raw.expect("the raw error, for Copy Details");
        assert!(!raw.is_empty() && !shown.contains(&raw), "{raw}");
    }

    /// An answer that isn't JSON: the same, with the parser's words kept
    /// for Copy Details.
    #[test]
    fn an_unreadable_answer_says_what_to_do() {
        let (shown, raw) = super::unreadable("expected value at line 1 column 1");
        assert_eq!(shown, "Ollama's answer couldn't be read, so it stopped here. Send your message again.");
        assert_eq!(raw, "expected value at line 1 column 1");
    }

    #[test]
    fn a_missing_model_says_how_to_get_it() {
        let resp = ureq::Response::new(404, "Not Found", r#"{"error":"model \"llama3.2\" not found, try pulling it first"}"#).unwrap();
        let (m, _) = describe_error("http://localhost:11434", "llama3.2", ureq::Error::Status(404, resp));
        assert!(m.contains("ollama pull llama3.2"), "{m}");
    }

    #[test]
    fn other_errors_keep_ollamas_own_words() {
        let resp = ureq::Response::new(500, "Internal Server Error", r#"{"error":"out of memory"}"#).unwrap();
        let (m, _) = describe_error("http://localhost:11434", "llama3.2", ureq::Error::Status(500, resp));
        assert!(m.contains("out of memory"), "{m}");
    }
}

#[cfg(test)]
#[path = "ollama_gate_tests.rs"]
mod gate_tests;
